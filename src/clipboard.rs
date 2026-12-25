//! Copying through the platform's clipboard command.

use std::{
    env,
    io::Write,
    process::{Command, Stdio},
};

use anyhow::{Context, Result, bail};

pub fn copy(text: &str) -> Result<()> {
    let (program, args): (_, &[&str]) = if cfg!(target_os = "macos") {
        ("pbcopy", &[])
    } else if env::var_os("WAYLAND_DISPLAY").is_some() {
        ("wl-copy", &[])
    } else {
        ("xclip", &["-selection", "clipboard"])
    };
    let mut child = Command::new(program)
        .args(args)
        // pbcopy garbles non-ASCII text outside a UTF-8 locale.
        .env_remove("LC_ALL")
        .env("LC_CTYPE", "UTF-8")
        .stdin(Stdio::piped())
        // xclip and wl-copy stay running and would hold these open.
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("cannot run {program}"))?;
    let written = child
        .stdin
        .take()
        .expect("stdin is piped")
        .write_all(text.as_bytes());
    let status = child.wait()?;
    if !status.success() {
        bail!("{program} failed ({status})");
    }
    if let Err(error) = written {
        // As text, because main takes a BrokenPipe io::Error for success.
        bail!("cannot write to {program}: {error}");
    }
    Ok(())
}
