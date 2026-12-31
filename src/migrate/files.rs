use std::collections::BTreeMap;
use std::fs::{self, File};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};

use crate::safety::blob_id;

#[derive(PartialEq)]
struct FileState {
    mode: u32,
    id: String,
}

#[derive(PartialEq)]
pub(super) struct Tree(BTreeMap<PathBuf, FileState>);

impl Tree {
    pub fn read(root: &Path, revision: &str) -> Result<Self> {
        let mut tree = Self(BTreeMap::new());
        tree.visit(root, Path::new(""), revision)?;
        Ok(tree)
    }

    fn visit(&mut self, root: &Path, dir: &Path, revision: &str) -> Result<()> {
        for entry in fs::read_dir(root.join(dir))? {
            let entry = entry?;
            let name = dir.join(entry.file_name());
            if is_metadata(&entry.file_name()) {
                ensure!(
                    dir.as_os_str().is_empty(),
                    "nested repository: {}",
                    name.display()
                );
                continue;
            }
            let path = entry.path();
            let meta = fs::symlink_metadata(&path)?;
            let id = if meta.is_dir() {
                self.visit(root, &name, revision)?;
                String::new()
            } else if meta.is_symlink() {
                let target = fs::read_link(&path)?;
                let bytes = target.as_os_str().as_encoded_bytes();
                blob_id(bytes, bytes.len() as u64, revision)?
            } else if meta.is_file() {
                blob_id(File::open(&path)?, meta.len(), revision)?
            } else {
                bail!("unsupported file: {}", path.display());
            };
            self.0.insert(
                name,
                FileState {
                    mode: meta.mode(),
                    id,
                },
            );
        }
        Ok(())
    }

    // Git's tree omits empty directories and records only the executable bit.
    pub fn recorded(store: &Path, revision: &str) -> Result<Self> {
        let store = store.to_str().context("Git store path is not UTF-8")?;
        let entries = super::git(
            Path::new("."),
            &["--git-dir", store, "ls-tree", "-rtz", revision],
        )?;
        let mut tree = BTreeMap::new();
        for record in entries.split_terminator('\0') {
            let (header, name) = record.split_once('\t').context("invalid Git tree entry")?;
            let (kind, id) = header.rsplit_once(' ').context("missing object ID")?;
            let (mode, id) = match kind {
                "040000 tree" => (0o40755, ""),
                "100644 blob" => (0o100644, id),
                "100755 blob" => (0o100755, id),
                "120000 blob" => (0o120777, id),
                _ => bail!("unsupported Git entry: {name}"),
            };
            tree.insert(
                PathBuf::from(name),
                FileState {
                    mode,
                    id: id.into(),
                },
            );
        }
        Ok(Self(tree))
    }

    pub fn has_extra_files(&self, recorded: &Self) -> bool {
        self.0.iter().any(|(path, file)| {
            !file.id.is_empty() && recorded.0.get(path).is_none_or(|old| old.id.is_empty())
        })
    }

    // Git does not store directory permissions, so jj recreates them under the caller's umask.
    pub fn restore_directory_modes(&self, root: &Path) -> Result<()> {
        for (name, state) in &self.0 {
            if !state.id.is_empty() {
                continue;
            }
            let path = root.join(name);
            let meta = fs::symlink_metadata(&path)?;
            ensure!(meta.is_dir(), "expected directory: {}", path.display());
            if meta.mode() != state.mode {
                let dir = File::open(&path)?;
                let opened = dir.metadata()?;
                ensure!(
                    (opened.dev(), opened.ino()) == (meta.dev(), meta.ino()),
                    "directory changed: {}",
                    path.display()
                );
                dir.set_permissions(fs::Permissions::from_mode(state.mode & 0o7777))?;
            }
        }
        Ok(())
    }

    pub fn verify(&self, root: &Path, revision: &str) -> Result<()> {
        ensure!(
            Self::read(root, revision)? == *self,
            "checkout files changed: {}",
            root.display()
        );
        Ok(())
    }
}

fn is_metadata(name: &std::ffi::OsStr) -> bool {
    name == ".jj" || name == ".git"
}

// Move only the top-level entries so symlinks, permissions and empty directories
// survive. The generated checkout, never the originals, is cleared by jj.
pub(super) fn exchange(root: &Path, current: &Path, backup: &Path) -> Result<()> {
    let generated = tempfile::tempdir_in(backup)?;
    move_files(current, generated.path())?;
    move_files(root, current)?;
    move_files(generated.path(), root)
}

fn move_files(from: &Path, to: &Path) -> Result<()> {
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        if is_metadata(&entry.file_name()) || entry.path() == to {
            continue;
        }
        let dest = to.join(entry.file_name());
        ensure!(
            !dest.is_symlink() && !dest.try_exists()?,
            "refusing to overwrite {}",
            dest.display()
        );
        fs::rename(entry.path(), dest)?;
    }
    Ok(())
}
