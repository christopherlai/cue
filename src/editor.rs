//! Opening text in the user's own editor.

use std::{env, fs, io::Write, process::Command};

use anyhow::{Result, anyhow};

/// Opens `text` in `$VISUAL`, `$EDITOR` or vi and returns the result. If that
/// fails after the file was changed, the file is kept and named in the error.
pub fn edit(text: &str) -> Result<String> {
    let document = format!("{text}\n");
    let mut file = tempfile::Builder::new().suffix(".md").tempfile()?;
    file.write_all(document.as_bytes())?;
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
    let edited = if status.success() {
        fs::read_to_string(&path).map_err(|error| anyhow!("cannot use the edited text: {error}"))
    } else {
        Err(anyhow!("the editor failed ({status})"))
    };
    match edited {
        Ok(edited) => Ok(edited.strip_suffix('\n').unwrap_or(&edited).to_owned()),
        Err(error) if fs::read(&path).is_ok_and(|now| now != document.as_bytes()) => {
            let kept = path.keep()?;
            Err(anyhow!("{error}. Your edit is in {}", kept.display()))
        }
        Err(error) => Err(error),
    }
}
