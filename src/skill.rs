//! Guides that teach agents to use cue in a particular terminal.

use std::{env, fs, path::PathBuf};

use anyhow::{Context, Result};
use clap::ValueEnum;

#[derive(Clone, ValueEnum)]
pub enum Skill {
    Rex,
}

impl Skill {
    pub fn guide(&self) -> &'static str {
        match self {
            Self::Rex => include_str!("../skills/cue-rex/SKILL.md"),
        }
    }

    /// Writes the guide where agents look for skills, replacing an older copy.
    pub fn install(&self, skills: Option<PathBuf>) -> Result<PathBuf> {
        let skills = match skills {
            Some(dir) => dir,
            None => match env::var_os("CLAUDE_CONFIG_DIR") {
                Some(dir) => PathBuf::from(dir).join("skills"),
                None => PathBuf::from(env::var_os("HOME").context("set HOME or pass --dir")?)
                    .join(".claude/skills"),
            },
        };
        let dir = skills.join(match self {
            Self::Rex => "cue-rex",
        });
        let path = dir.join("SKILL.md");
        fs::create_dir_all(&dir)
            .and_then(|()| fs::write(&path, self.guide()))
            .with_context(|| format!("cannot write {}", path.display()))?;
        Ok(path)
    }
}
