use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use sha1::{Digest, Sha1};
use sha2::Sha256;

use crate::{Approval, jj, query, ui};

impl Approval {
    pub fn authorize(self, action: &str, targets: &[String]) -> Result<bool> {
        self.authorize_plan(ui::Plan::new(action, targets))
    }

    pub fn authorize_plan(self, plan: ui::Plan) -> Result<bool> {
        ensure!(!plan.steps.is_empty(), "nothing selected");
        if self.dry_run {
            plan.preview();
            return Ok(false);
        }
        if !self.force {
            ui::confirm(&plan)?;
        }
        Ok(true)
    }
}

#[derive(Deserialize, PartialEq)]
pub struct Checkout {
    pub commit: String,
    pub parents: Vec<String>,
    unused: bool,
    #[serde(skip)]
    identity: (u64, u64),
}

pub fn pristine(path: &Path) -> Result<Checkout> {
    let template = r#"json({"commit" => commit_id, "parents" => parents.map(|p| p.commit_id()),
        "unused" => empty && !conflict && description == "" && bookmarks.len() == 0 && !divergent
            && working_copies.len() <= 1 && !self.contained_in("parents(@+) | tags() | immutable()")})"#;
    let state = query(path, &["log", "--no-graph", "-r", "@", "-T", template])?;
    let mut checkout: Checkout = serde_json::from_str(&state)?;
    let meta = fs::symlink_metadata(path)?;
    ensure!(
        meta.is_dir(),
        "not a workspace directory: {}",
        path.display()
    );
    checkout.identity = (meta.dev(), meta.ino());
    ensure!(
        checkout.unused && checkout.parents.len() == 1,
        "{} has work, references or dependent changes",
        path.display()
    );
    ensure!(
        query(path, &["sparse", "list"])? == ".",
        "cannot verify a sparse checkout: {}",
        path.display()
    );
    let entries = query(
        path,
        &[
            "file",
            "list",
            "-r",
            &checkout.commit,
            "-T",
            r#"json({"path" => path, "id" => normal_value.object_id(), "kind" => normal_value.file_type(), "exec" => normal_value.executable()}) ++ "\n""#,
        ],
    )?;
    let mut files = HashMap::new();
    for line in entries.lines() {
        let entry: Entry = serde_json::from_str(line)?;
        files.insert(entry.path.clone(), entry);
    }
    verify_tree(path, Path::new(""), &mut files)?;
    if let Some(missing) = files.keys().next() {
        bail!("missing tracked file: {}", missing.display());
    }
    Ok(checkout)
}

pub fn recheck(path: &Path, expected: &Checkout) -> Result<()> {
    ensure!(
        &pristine(path)? == expected,
        "checkout changed: {}",
        path.display()
    );
    // A recorded revision can be newer than the checkout.
    let status = jj(path)
        .args(["--config", "snapshot.auto-update-stale=false", "status"])
        .stdout(std::process::Stdio::null())
        .status()?;
    ensure!(
        status.success(),
        "cannot verify live checkout: {}",
        path.display()
    );
    ensure!(
        query(path, &["log", "--no-graph", "-r", "@", "-T", "commit_id"])? == expected.commit,
        "working copy changed during verification"
    );
    Ok(())
}

#[derive(Deserialize)]
struct Entry {
    path: PathBuf,
    id: String,
    kind: String,
    exec: bool,
}

impl Entry {
    fn verify(&self, path: &Path, meta: &fs::Metadata) -> Result<()> {
        let hash = if meta.is_symlink() && self.kind == "symlink" {
            let dest = fs::read_link(path)?;
            let bytes = dest.as_os_str().as_encoded_bytes();
            blob_id(bytes, bytes.len() as u64, &self.id)?
        } else if meta.is_file() && self.kind == "file" && self.exec == (meta.mode() & 0o100 != 0) {
            blob_id(File::open(path)?, meta.len(), &self.id)?
        } else {
            bail!("unsupported or modified file: {}", path.display())
        };
        ensure!(hash == self.id, "modified file: {}", path.display());
        Ok(())
    }
}

fn verify_tree(root: &Path, relative: &Path, files: &mut HashMap<PathBuf, Entry>) -> Result<()> {
    for entry in fs::read_dir(root.join(relative))? {
        let entry = entry?;
        let file = relative.join(entry.file_name());
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)?;
        if file == Path::new(".jj") && meta.is_dir() {
            continue;
        }
        if file == Path::new(".git") {
            ensure!(
                meta.is_dir()
                    || (meta.is_file() && fs::read_to_string(&path)?.starts_with("gitdir: ")),
                "invalid Git metadata"
            );
            continue;
        }
        if meta.is_dir() {
            verify_tree(root, &file, files)?;
            continue;
        }
        let expected = files
            .remove(&file)
            .with_context(|| format!("untracked or ignored file: {}", path.display()))?;
        expected.verify(&path, &meta)?;
    }
    Ok(())
}

// `jj status` snapshots edits and omits ignored files.
pub(crate) fn blob_id(mut input: impl Read, len: u64, expected: &str) -> Result<String> {
    let prefix = format!("blob {len}\0");
    match expected.len() {
        40 => {
            let mut digest = Sha1::new_with_prefix(prefix);
            io::copy(&mut input, &mut digest)?;
            Ok(format!("{:x}", digest.finalize()))
        }
        64 => {
            let mut digest = Sha256::new_with_prefix(prefix);
            io::copy(&mut input, &mut digest)?;
            Ok(format!("{:x}", digest.finalize()))
        }
        _ => bail!("unsupported Git object format"),
    }
}
