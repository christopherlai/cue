//! Prompts as `<name>.md` files in one flat directory, so they can be edited
//! by hand and kept in git.

use std::{
    env, fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};
use tempfile::NamedTempFile;

use crate::prompt::{Prompt, validate_name};

pub struct Store {
    dir: PathBuf,
}

/// A file that cannot be read as a prompt is reported here instead of hiding
/// all the others.
#[derive(Default)]
pub struct Listing {
    pub prompts: Vec<Prompt>,
    pub problems: Vec<String>,
}

impl Store {
    /// `$CUE_DIR`, else `$XDG_DATA_HOME/cue`, else `~/.local/share/cue`.
    pub fn from_env() -> Result<Self> {
        let var = |name| env::var_os(name).filter(|value| !value.is_empty());
        let dir = if let Some(dir) = var("CUE_DIR") {
            dir.into()
        } else if let Some(data) = var("XDG_DATA_HOME") {
            Path::new(&data).join("cue")
        } else {
            let home = var("HOME").context("set CUE_DIR or HOME to locate the prompts")?;
            Path::new(&home).join(".local/share/cue")
        };
        Ok(Self { dir })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// All prompts, sorted by name.
    pub fn list(&self) -> Result<Listing> {
        let mut listing = Listing::default();
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(listing),
            Err(error) => {
                return Err(error).with_context(|| format!("cannot read {}", self.dir.display()));
            }
        };
        for entry in entries {
            let file_name = entry?.file_name();
            let file_name = file_name.to_string_lossy();
            let Some(name) = file_name.strip_suffix(".md") else {
                continue;
            };
            match self.get(name) {
                Ok(prompt) => listing.prompts.push(prompt),
                Err(error) => listing.problems.push(format!("{error:#}")),
            }
        }
        listing.prompts.sort_by(|a, b| a.name.cmp(&b.name));
        listing.problems.sort();
        Ok(listing)
    }

    pub fn get(&self, name: &str) -> Result<Prompt> {
        let path = self.path(name)?;
        let document =
            fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
        Prompt::parse(name, &document).with_context(|| format!("cannot parse {}", path.display()))
    }

    /// Saves a new prompt; an existing one is never overwritten.
    pub fn create(&self, prompt: &Prompt) -> Result<()> {
        let path = self.new_path(&prompt.name)?;
        fs::create_dir_all(&self.dir)
            .with_context(|| format!("cannot create {}", self.dir.display()))?;
        write_temp(&self.dir, prompt)?.persist_noclobber(path)?;
        Ok(())
    }

    /// Replaces the contents of an existing prompt.
    pub fn update(&self, prompt: &Prompt) -> Result<()> {
        // Write through a symlink rather than replacing it with a file.
        let path = fs::canonicalize(self.path(&prompt.name)?)?;
        write_temp(path.parent().unwrap_or(&self.dir), prompt)?.persist(&path)?;
        Ok(())
    }

    pub fn rename(&self, from: &str, to: &str) -> Result<()> {
        let source = self.path(from)?;
        fs::rename(&source, self.new_path(to)?)
            .with_context(|| format!("cannot rename {}", source.display()))
    }

    pub fn delete(&self, name: &str) -> Result<()> {
        let path = self.path(name)?;
        fs::remove_file(&path).with_context(|| format!("cannot delete {}", path.display()))
    }

    /// Where a prompt called `name` would go, or an error if the name is taken.
    pub fn new_path(&self, name: &str) -> Result<PathBuf> {
        let path = self.path(name)?;
        // Not exists(), which is false for a dangling symlink.
        if path.symlink_metadata().is_ok() {
            bail!("a prompt named {name:?} already exists");
        }
        Ok(path)
    }

    fn path(&self, name: &str) -> Result<PathBuf> {
        validate_name(name)?;
        Ok(self.dir.join(format!("{name}.md")))
    }
}

/// Writes next to the destination so the final rename is atomic.
fn write_temp(dir: &Path, prompt: &Prompt) -> Result<NamedTempFile> {
    if prompt.body.trim().is_empty() {
        bail!("the prompt text is empty; nothing was saved");
    }
    let mut file = NamedTempFile::new_in(dir)?;
    file.write_all(prompt.to_document()?.as_bytes())?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn update_writes_through_symlinks() {
        let (dir, elsewhere) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let real = elsewhere.path().join("real.md");
        fs::write(&real, "old").unwrap();
        let link = dir.path().join("linked.md");
        std::os::unix::fs::symlink(&real, &link).unwrap();

        let store = Store {
            dir: dir.path().into(),
        };
        store
            .update(&Prompt::parse("linked", "new").unwrap())
            .unwrap();
        assert!(link.is_symlink());
        assert!(fs::read_to_string(&real).unwrap().contains("new"));
    }

    #[test]
    fn one_bad_file_does_not_hide_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        for (file, text) in [
            ("b.md", "b"),
            ("a.md", "a"),
            ("broken.md", "+++\nnope"),
            ("Bad Name.md", "x"),
            ("notes.txt", "x"),
        ] {
            fs::write(dir.path().join(file), text).unwrap();
        }
        let store = Store {
            dir: dir.path().into(),
        };
        let listing = store.list().unwrap();
        let names: Vec<_> = listing.prompts.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["a", "b"]);
        assert_eq!(listing.problems.len(), 2);
    }
}
