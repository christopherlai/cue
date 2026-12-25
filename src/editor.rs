//! Writing prompts in the user's own editor.

use std::{env, fs, io::Write, process::Command};

use anyhow::{Result, bail};

use crate::{prompt::Prompt, store::Store};

/// Opens a new prompt in the editor and saves it.
pub fn add(store: &Store, prompt: &Prompt) -> Result<()> {
    // Checked before the editor opens, so nobody writes a prompt that can't be saved.
    store.new_path(&prompt.name)?;
    if !edit(prompt, |new| store.create(new))? {
        bail!("nothing was written, so nothing was saved");
    }
    Ok(())
}

/// Opens an existing prompt in the editor and saves it. Returns false if
/// nothing was changed.
pub fn change(store: &Store, old: &Prompt) -> Result<bool> {
    edit(old, |new| {
        if store.get(&old.name)? != *old {
            bail!("{} changed elsewhere while you were editing", old.name);
        }
        store.update(new)
    })
}

/// Opens a copy of `prompt` in `$VISUAL`, `$EDITOR` or vi and passes the
/// result to `save`. If that fails, the copy is kept in a file named in the
/// error, so no work is lost.
fn edit(prompt: &Prompt, save: impl FnOnce(&Prompt) -> Result<()>) -> Result<bool> {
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
    let saved = fs::read_to_string(&path)
        .map_err(Into::into)
        .and_then(|document| Prompt::parse(&prompt.name, &document))
        .and_then(|edited| {
            if edited == *prompt {
                return Ok(false);
            }
            save(&edited).map(|()| true)
        });
    match saved {
        Ok(saved) => Ok(saved),
        Err(error) => {
            let kept = path.keep()?;
            Err(error.context(format!("not saved; your edit is in {}", kept.display())))
        }
    }
}
