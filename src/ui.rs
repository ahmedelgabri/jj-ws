use std::io::{self, IsTerminal};
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use indicatif::{ProgressBar, ProgressStyle};
use ratatui::crossterm::event::{self, KeyCode, KeyModifiers};
use ratatui::layout::{Constraint, Layout};
use ratatui::prelude::{Color, IntoCrossterm, Line, Style, Stylize};
use ratatui::style::Styled;
use ratatui::widgets::{Block, Cell, Paragraph, Row, Table, TableState, Wrap};
use ratatui::{DefaultTerminal, Frame};

use crate::project::{Project, Workspace};

pub fn interactive_output() -> bool {
    io::stdout().is_terminal() && std::env::var_os("TERM").as_deref() != Some("dumb".as_ref())
}

fn color_enabled() -> bool {
    std::env::var_os("NO_COLOR").is_none()
}

pub fn progress<T>(message: &'static str, task: impl FnOnce() -> Result<T>) -> Result<T> {
    if !interactive_output() || !io::stderr().is_terminal() || !color_enabled() {
        return task();
    }
    let bar = ProgressBar::new_spinner()
        .with_style(ProgressStyle::with_template("{spinner:.cyan} {msg}")?)
        .with_message(message);
    bar.enable_steady_tick(Duration::from_millis(90));
    let result = task();
    bar.finish_and_clear();
    result
}

fn paint(text: &str, color: Color) -> String {
    use ratatui::crossterm::style::Stylize;
    if interactive_output() && color_enabled() {
        text.with(color.into_crossterm()).to_string()
    } else {
        text.to_owned()
    }
}

const STATE_HEADER: &str = "State";

fn tint(color: Color) -> Style {
    if color_enabled() {
        Style::new().fg(color)
    } else {
        Style::new()
    }
}

fn state_color(ws: &Workspace) -> Color {
    if ws.problem.is_some() || ws.conflict {
        Color::LightRed
    } else if ws.empty {
        Color::Green
    } else {
        Color::Yellow
    }
}

pub fn healthy(root: &Path) {
    if interactive_output() {
        println!(
            "{}  {}",
            paint("✓ Healthy project", Color::Green),
            root.display()
        );
    } else {
        println!("Healthy project: {}", root.display());
    }
}

fn name(ws: &Workspace) -> Line<'static> {
    let marker = if ws.current { "● " } else { "  " };
    Line::from(format!("{marker}{}", ws.name.escape_debug()))
}

pub fn summary(workspaces: &[Workspace]) {
    let width = workspaces
        .iter()
        .map(|ws| name(ws).width())
        .max()
        .unwrap_or_default()
        .max(11);
    let state_width = workspaces
        .iter()
        .map(|ws| ws.state().len())
        .max()
        .unwrap_or_default()
        .max(STATE_HEADER.len());
    let columns = ratatui::crossterm::terminal::size().map_or(80, |(cols, _)| usize::from(cols));
    let show_paths = workspaces.iter().all(|ws| {
        width + state_width + 18 + Line::from(ws.path().to_string_lossy()).width() <= columns
    });
    let path_header = if show_paths { "  Path" } else { "" };
    let header = format!(
        "{:width$}  {:12}  {:state_width$}{path_header}",
        "  Workspace", "Change", STATE_HEADER
    );
    println!("{}", paint(&header, Color::DarkGray));
    for ws in workspaces {
        let label = name(ws);
        let name = format!("{label}{}", " ".repeat(width - label.width()));
        let name = if ws.current {
            paint(&name, Color::LightCyan)
        } else {
            name
        };
        let path = if show_paths {
            format!("  {}", ws.path().to_string_lossy().escape_debug())
        } else {
            String::new()
        };
        println!(
            "{name}  {}  {}{path}",
            paint(&format!("{:.12}", ws.change), Color::Magenta),
            paint(&format!("{:<state_width$}", ws.state()), state_color(ws)),
        );
    }
}

pub fn require_tui() -> Result<()> {
    ensure!(
        interactive_output() && io::stdin().is_terminal(),
        "--tui requires an interactive terminal; use jw list or jw list --json"
    );
    Ok(())
}

pub fn browse(project: Project, reports: &[(String, String)]) -> Result<()> {
    let result =
        ratatui::try_init().and_then(|mut terminal| browse_loop(&mut terminal, project, reports));
    ratatui::try_restore()?;
    Ok(result?)
}

fn browse_loop(
    terminal: &mut DefaultTerminal,
    project: Project,
    reports: &[(String, String)],
) -> io::Result<()> {
    let index = project
        .workspaces
        .iter()
        .position(|ws| ws.current)
        .unwrap_or_default();
    let mut selection = TableState::default().with_selected(index);
    let mut offset = 0u16;
    loop {
        terminal.draw(|frame| draw(frame, &project, &mut selection, reports, &mut offset))?;
        let Some(key) = event::read()?.as_key_press_event() else {
            continue;
        };
        let previous = selection.selected();
        match key.code {
            KeyCode::PageDown => offset = offset.saturating_add(3),
            KeyCode::PageUp => offset = offset.saturating_sub(3),
            KeyCode::Esc | KeyCode::Char('q') => break,
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => break,
            code => move_selection(&mut selection, code),
        }
        if previous != selection.selected() {
            offset = 0;
        }
    }
    Ok(())
}

fn move_selection(selection: &mut TableState, code: KeyCode) {
    match code {
        KeyCode::Up | KeyCode::Char('k') => selection.select_previous(),
        KeyCode::Down | KeyCode::Char('j') => selection.select_next(),
        KeyCode::Home | KeyCode::Char('g') => selection.select_first(),
        KeyCode::End | KeyCode::Char('G') => selection.select_last(),
        _ => (),
    }
}

fn draw(
    frame: &mut Frame,
    project: &Project,
    selection: &mut TableState,
    reports: &[(String, String)],
    offset: &mut u16,
) {
    use Constraint::{Length, Min};
    let area = frame.area();
    if area.height < 9 || area.width < 40 {
        frame.render_widget("q  quit  ·  resize to 40×9", area);
        return;
    }
    let accent = tint(Color::LightCyan);
    let height = if reports.is_empty() {
        4
    } else {
        area.height / 2
    };
    let [table, details, keys] = Layout::vertical([Min(4), Length(height), Length(1)]).areas(area);
    let rows = project.workspaces.iter().map(|ws| {
        Row::new([
            Cell::from(name(ws)),
            Cell::from(format!("{:.12}", ws.change)).style(tint(Color::Magenta)),
            Cell::from(ws.state()).style(tint(state_color(ws))),
        ])
    });
    let heading = if reports.is_empty() {
        "Workspaces"
    } else {
        "Status"
    };
    let title = format!(" jw  /  {heading} ({}) ", project.workspaces.len());
    let list = Table::new(rows, [Min(8), Length(12), Length(16)])
        .block(Block::bordered().title(title.bold()).border_style(accent))
        .header(Row::new(["  Workspace", "Change", STATE_HEADER]).bold())
        .highlight_symbol("› ")
        .row_highlight_style(Style::new().reversed());
    frame.render_stateful_widget(list, table, selection);
    let ws = &project.workspaces[selection.selected().unwrap_or_default()];
    if let Some((_, report)) = reports.iter().find(|(name, _)| name == &ws.name) {
        let lines = report
            .lines()
            .map(|line| Line::from(line.escape_debug().to_string()))
            .collect::<Vec<_>>();
        let info = Paragraph::new(lines).wrap(Wrap { trim: false });
        let count = u16::try_from(info.line_count(details.width)).unwrap_or(u16::MAX);
        *offset = (*offset).min(count.saturating_sub(details.height));
        frame.render_widget(info.scroll((*offset, 0)), details);
        frame.render_widget(
            Line::from(" ↑↓ / jk  move   PgUp/Dn  scroll  q quit").style(accent),
            keys,
        );
        return;
    }
    let info = Paragraph::new(vec![
        Line::from(vec![
            " Path    ".set_style(accent),
            ws.path()
                .to_string_lossy()
                .escape_debug()
                .to_string()
                .into(),
        ]),
        Line::from(vec![
            " Commit  ".set_style(accent),
            ws.commit.as_str().into(),
        ]),
    ])
    .wrap(Wrap { trim: false });
    frame.render_widget(info, details);
    frame.render_widget(
        Line::from(" ↑↓ / jk  move    g/G  ends    q  quit").style(accent),
        keys,
    );
}

pub fn prompt(label: &str) -> Result<String> {
    use std::io::Write;
    ensure!(
        io::stdin().is_terminal()
            && io::stderr().is_terminal()
            && std::env::var_os("TERM").as_deref() != Some("dumb".as_ref()),
        "interactive terminal required"
    );
    eprint!("{label}: ");
    io::stderr().flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Ok(line.trim_end_matches(['\n', '\r']).to_owned())
}

pub fn choice(ws: &Workspace) -> (String, String) {
    (
        ws.name.clone(),
        format!(
            "{:<24}  {:12.12}  {}  {}",
            ws.name.escape_debug().to_string(),
            ws.change,
            ws.state(),
            ws.path().to_string_lossy().escape_debug()
        ),
    )
}

pub fn pick_one(label: &str, choices: Vec<(String, String)>) -> Result<String> {
    pick(label, choices, false)?
        .pop()
        .context("nothing selected")
}

pub fn pick(label: &str, choices: Vec<(String, String)>, multi: bool) -> Result<Vec<String>> {
    use skim::prelude::{Skim, SkimOptionsBuilder};
    ensure!(
        io::stdin().is_terminal()
            && io::stderr().is_terminal()
            && std::env::var_os("TERM").as_deref() != Some("dumb".as_ref()),
        "interactive terminal required; specify a name"
    );
    ensure!(!choices.is_empty(), "no eligible choices");
    let header = if multi {
        "Tab  select   Enter  review   Esc  cancel"
    } else {
        "Enter  choose   Esc  cancel"
    };
    let mut builder = SkimOptionsBuilder::default();
    builder
        .multi(multi)
        .reverse(true)
        .no_mouse(true)
        .header(header)
        .prompt(format!("{label} › "));
    if !color_enabled() {
        builder.color("bw");
    }
    let mut opts = builder.build()?;
    if multi {
        use skim::tui::event::{Action, ActionCallback, Event};
        // Skim otherwise accepts the cursor row even when no items are marked.
        let review = ActionCallback::new_sync(|app| {
            let marked = app
                .input
                .status_info
                .as_ref()
                .is_some_and(|s| s.selected > 0);
            Ok(vec![Event::Action(if marked {
                Action::Accept(None)
            } else {
                Action::Abort
            })])
        });
        opts.keymap.insert(
            event::KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
            vec![Action::Custom(review)],
        );
    }
    let output = Skim::run_items(opts, choices.iter().map(|(_, label)| label.clone()))
        .map_err(|err| anyhow::anyhow!("picker failed: {err}"))?;
    ensure!(!output.is_abort, "cancelled");
    output
        .selected_items
        .iter()
        .map(|item| {
            let selected = item.output();
            choices
                .iter()
                .find(|(_, label)| *label == selected)
                .map(|(value, _)| value.clone())
                .context("unknown selection")
        })
        .collect()
}

pub struct Plan<'a> {
    pub title: &'a str,
    pub paths: &'a [(&'a str, &'a Path)],
    pub steps: &'a [String],
    pub warning: Option<&'a str>,
    pub preview_note: &'a str,
}

impl<'a> Plan<'a> {
    pub fn new(title: &'a str, steps: &'a [String]) -> Self {
        Self {
            title,
            steps,
            paths: &[],
            warning: None,
            preview_note: "No changes made.",
        }
    }

    fn lines(&self) -> Vec<Line<'_>> {
        let mut lines = Vec::new();
        for (label, path) in self.paths {
            lines.push(Line::from(vec![
                format!("  {label:<11}").set_style(tint(Color::DarkGray)),
                path.to_string_lossy()
                    .escape_debug()
                    .to_string()
                    .set_style(tint(Color::LightCyan)),
            ]));
        }
        if !self.paths.is_empty() {
            lines.push(Line::default());
        }
        for (i, step) in self.steps.iter().enumerate() {
            lines.push(Line::from(vec![
                format!("  {}. ", i + 1).set_style(tint(Color::LightCyan)),
                step.escape_debug().to_string().into(),
            ]));
        }
        if let Some(warning) = self.warning {
            lines.push(Line::default());
            lines.push(Line::from(format!("  ⚠ {warning}")).style(tint(Color::Yellow)));
        }
        lines
    }

    pub fn preview(&self) {
        println!(
            "{}  ·  {}\n",
            paint(self.title, Color::LightCyan),
            paint("DRY RUN", Color::Yellow)
        );
        for line in self.lines() {
            for span in line.spans {
                if let Some(color) = span.style.fg.or(line.style.fg) {
                    print!("{}", paint(&span.content, color));
                } else {
                    print!("{}", span.content);
                }
            }
            println!();
        }
        println!("  {}", paint(self.preview_note, Color::Green));
    }
}

pub fn confirm(plan: &Plan) -> Result<()> {
    ensure!(
        interactive_output() && io::stdin().is_terminal() && io::stderr().is_terminal(),
        "confirmation requires an interactive terminal; preview with --dry-run or use --force with explicit targets"
    );
    let accent = tint(Color::LightCyan);
    let border = Block::bordered()
        .border_style(accent)
        .title(format!(" {} ", plan.title).set_style(accent));
    let panel = Paragraph::new(plan.lines())
        .wrap(Wrap { trim: false })
        .block(border);
    let result = ratatui::try_init().and_then(|mut terminal| {
        let mut offset = 0u16;
        loop {
            let mut last = 0;
            let mut can_confirm = false;
            terminal.draw(|frame| {
                use Constraint::{Length, Min};
                let area = frame.area();
                if area.width < 40 || area.height < 5 {
                    frame.render_widget("Resize to review; Esc cancels", area);
                    return;
                }
                let Ok(height) = u16::try_from(panel.line_count(area.width)) else {
                    frame.render_widget("Too many targets to review; Esc cancels", area);
                    return;
                };
                let [body, footer, _] =
                    Layout::vertical([Length(height.min(area.height - 1)), Length(1), Min(0)])
                        .areas(area);
                last = height.saturating_sub(body.height);
                offset = offset.min(last);
                frame.render_widget(panel.clone().scroll((offset, 0)), body);
                can_confirm = offset == last;
                let keys = if can_confirm {
                    " y confirm   Enter / Esc cancel"
                } else {
                    " ↓ review all   Esc cancel"
                };
                frame.render_widget(Line::from(keys).style(accent), footer);
            })?;
            let Some(key) = event::read()?.as_key_press_event() else {
                continue;
            };
            match key.code {
                KeyCode::Down | KeyCode::Char('j') => offset = offset.saturating_add(1),
                KeyCode::Up | KeyCode::Char('k') => offset = offset.saturating_sub(1),
                KeyCode::Char('y') if can_confirm && key.modifiers.is_empty() => return Ok(true),
                _ => return Ok(false),
            }
        }
    });
    ratatui::try_restore()?;
    ensure!(result?, "cancelled");
    Ok(())
}
