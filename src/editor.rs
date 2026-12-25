//! Editing a prompt's document in the user's own editor.

use std::{env, fs, io::Write, process::Command};

use anyhow::{Result, bail};

use crate::prompt::Prompt;

/// Opens a copy of `prompt` in `$VISUAL`, `$EDITOR` or vi and returns the
/// result. An edit that cannot be read is kept in a file named in the error,
/// so no work is lost.
pub fn edit(prompt: &Prompt) -> Result<Prompt> {
    let mut file = tempfile::Builder::new().suffix(".md").tempfile()?;
    file.write_all(prompt.to_document()?.as_bytes())?;
    // Editors may replace the file, so hold on to the path, not the handle.
    let path = file.into_temp_path();

    let editor = ["VISUAL", "EDITOR"]
        .into_iter()
        .filter_map(|name| env::var(name).ok())
        .find(|value| !value.is_empty())
        .unwrap_or_else(|| "vi".to_owned());
    // Through a shell, because these variables may hold arguments ("code -w").
    let status = Command::new("sh")
        .args(["-c", &format!("{editor} \"$1\""), "sh"])
        .arg(&path)
        .status()?;
    if !status.success() {
        bail!("the editor failed ({status}); nothing was saved");
    }
    let edited = fs::read_to_string(&path)
        .map_err(Into::into)
        .and_then(|document| Prompt::parse(&prompt.name, &document));
    match edited {
        Ok(edited) => Ok(edited),
        Err(error) => {
            let kept = path.keep()?;
            Err(error.context(format!("not saved; your edit is in {}", kept.display())))
        }
    }
}
