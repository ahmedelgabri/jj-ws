use std::io::{self, IsTerminal};
use std::path::Path;
use std::time::Duration;

use anyhow::{Result, ensure};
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
    if color_enabled() {
        text.with(color.into_crossterm()).to_string()
    } else {
        text.to_owned()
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
        .max(8);
    let columns = ratatui::crossterm::terminal::size().map_or(80, |(cols, _)| usize::from(cols));
    let show_paths = workspaces.iter().all(|ws| {
        width + state_width + 18 + Line::from(ws.path().to_string_lossy()).width() <= columns
    });
    let path_header = if show_paths { "  Path" } else { "" };
    let header = format!(
        "{:width$}  {:12}  {:state_width$}{path_header}",
        "  Workspace", "Change", "Recorded"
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

pub fn browse(project: Project) -> Result<()> {
    ensure!(
        interactive_output() && io::stdin().is_terminal(),
        "--tui requires an interactive terminal; use jw list or jw list --json"
    );
    let result = ratatui::try_init().and_then(|mut terminal| browse_loop(&mut terminal, project));
    ratatui::try_restore()?;
    Ok(result?)
}

fn browse_loop(terminal: &mut DefaultTerminal, project: Project) -> io::Result<()> {
    let index = project
        .workspaces
        .iter()
        .position(|ws| ws.current)
        .unwrap_or_default();
    let mut selection = TableState::default().with_selected(index);
    loop {
        terminal.draw(|frame| draw(frame, &project, &mut selection))?;
        let Some(key) = event::read()?.as_key_press_event() else {
            continue;
        };
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => break,
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => break,
            KeyCode::Up | KeyCode::Char('k') => selection.select_previous(),
            KeyCode::Down | KeyCode::Char('j') => selection.select_next(),
            KeyCode::Home | KeyCode::Char('g') => selection.select_first(),
            KeyCode::End | KeyCode::Char('G') => selection.select_last(),
            _ => (),
        }
    }
    Ok(())
}

fn draw(frame: &mut Frame, project: &Project, selection: &mut TableState) {
    use Constraint::{Length, Min};
    let area = frame.area();
    if area.height < 9 || area.width < 40 {
        frame.render_widget("q  quit  ·  resize to 40×9", area);
        return;
    }
    let tint = |color| {
        if color_enabled() {
            Style::new().fg(color)
        } else {
            Style::new()
        }
    };
    let accent = tint(Color::LightCyan);
    let [table, details, keys] = Layout::vertical([Min(4), Length(4), Length(1)]).areas(area);
    let rows = project.workspaces.iter().map(|ws| {
        Row::new([
            Cell::from(name(ws)),
            Cell::from(format!("{:.12}", ws.change)).style(tint(Color::Magenta)),
            Cell::from(ws.state()).style(tint(state_color(ws))),
        ])
    });
    let title = format!(" jw  /  Workspaces ({}) ", project.workspaces.len());
    let list = Table::new(rows, [Min(8), Length(12), Length(16)])
        .block(Block::bordered().title(title.bold()).border_style(accent))
        .header(Row::new(["  Workspace", "Change", "Recorded"]).bold())
        .highlight_symbol("› ")
        .row_highlight_style(Style::new().reversed());
    frame.render_stateful_widget(list, table, selection);
    let ws = &project.workspaces[selection.selected().unwrap_or_default()];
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
