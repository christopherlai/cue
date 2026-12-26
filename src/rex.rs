//! Teaches agents in Rex to use cue, and adds cue to Rex's command palette.

use std::{
    env, fs,
    path::{self, Path, PathBuf},
};

use anyhow::{Context, Result};

/// Writes the skill where agents look for it, replacing an older copy.
pub fn install_skill(skills: Option<PathBuf>) -> Result<PathBuf> {
    let skills = match skills {
        Some(dir) => dir,
        None => match var("CLAUDE_CONFIG_DIR") {
            Some(dir) => PathBuf::from(dir).join("skills"),
            None => PathBuf::from(var("HOME").context("set HOME or pass --skills-dir")?)
                .join(".claude/skills"),
        },
    };
    write(
        skills.join("cue-rex/SKILL.md"),
        include_str!("../skills/cue-rex/SKILL.md"),
    )
}

/// Writes `cue.lua` next to Rex's `init.lua`, replacing an older copy.
pub fn install_palette(prompts: &Path) -> Result<PathBuf> {
    let config = match var("XDG_CONFIG_HOME") {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from(var("HOME").context("set HOME or XDG_CONFIG_HOME")?).join(".config"),
    };
    // Rex runs without the user's shell settings, so it needs both full paths.
    let lua = include_str!("../rex/cue.lua")
        .replace("@CUE@", &lua_escape(&env::current_exe()?)?)
        .replace("@CUE_DIR@", &lua_escape(prompts)?);
    write(config.join("rex/cue.lua"), &lua)
}

/// An empty variable counts as unset.
fn var(name: &str) -> Option<std::ffi::OsString> {
    env::var_os(name).filter(|value| !value.is_empty())
}

fn write(path: PathBuf, text: &str) -> Result<PathBuf> {
    fs::create_dir_all(path.parent().unwrap())
        .and_then(|()| fs::write(&path, text))
        .with_context(|| format!("cannot write {}", path.display()))?;
    Ok(path)
}

/// The full path, ready to go between quotes in Lua.
fn lua_escape(path: &Path) -> Result<String> {
    Ok(path::absolute(path)?
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\""))
}
