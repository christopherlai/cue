use std::{
    io::Write,
    process::{Command, Stdio},
};

use tempfile::TempDir;

struct Cue {
    dir: TempDir,
}

impl Cue {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
        }
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_cue"));
        command
            .args(args)
            .env("CUE_DIR", self.dir.path().join("prompts"))
            .stdin(Stdio::null());
        command
    }

    fn ok(&self, args: &[&str]) -> String {
        let output = self.command(args).output().unwrap();
        assert!(output.status.success(), "{args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap()
    }

    fn fails(&self, args: &[&str]) -> String {
        let output = self.command(args).output().unwrap();
        assert!(!output.status.success(), "{args:?}: {output:?}");
        String::from_utf8(output.stderr).unwrap()
    }
}

#[test]
fn add_then_show_and_list() {
    let cue = Cue::new();
    assert_eq!(cue.ok(&["list"]), "");
    cue.ok(&[
        "add",
        "review",
        "Review this diff",
        "-d",
        "Find bugs",
        "-t",
        "git",
    ]);
    cue.ok(&["add", "plan", "Plan it"]);

    assert_eq!(cue.ok(&["show", "review"]), "Review this diff\n");
    assert_eq!(cue.ok(&["list"]), "plan\nreview  Find bugs  [git]\n");
    assert_eq!(
        cue.ok(&["list", "GIT", "find"]),
        "review  Find bugs  [git]\n"
    );
    assert_eq!(
        cue.ok(&["ls", "--tag", "git"]),
        "review  Find bugs  [git]\n"
    );

    let json: serde_json::Value =
        serde_json::from_str(&cue.ok(&["show", "review", "--json"])).unwrap();
    assert_eq!(json["body"], "Review this diff");
    assert_eq!(json["tags"][0], "git");
}

#[test]
fn add_reads_multiline_stdin() {
    let cue = Cue::new();
    let mut child = cue
        .command(&["add", "long"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"one\n\ntwo\n")
        .unwrap();
    assert!(child.wait().unwrap().success());
    assert_eq!(cue.ok(&["show", "long"]), "one\n\ntwo\n");
}

#[test]
fn add_rejects_duplicates_bad_names_and_empty_text() {
    let cue = Cue::new();
    cue.ok(&["add", "a", "first"]);
    assert!(
        cue.fails(&["add", "a", "second"])
            .contains("already exists")
    );
    assert!(
        cue.fails(&["add", "../a", "x"])
            .contains("invalid prompt name")
    );
    assert!(cue.fails(&["add", "b"]).contains("empty"));
    assert!(cue.fails(&["show", "b"]).contains("No such file"));
    assert_eq!(cue.ok(&["show", "a"]), "first\n");
}

#[test]
fn edit_changes_only_what_is_given() {
    let cue = Cue::new();
    cue.ok(&["add", "a", "text", "-d", "old", "-t", "x"]);
    cue.ok(&["edit", "a", "-d", "new"]);
    assert_eq!(cue.ok(&["list"]), "a  new  [x]\n");
    cue.ok(&["edit", "a", "changed", "-t", ""]);
    assert_eq!(cue.ok(&["list"]), "a  new\n");
    assert_eq!(cue.ok(&["show", "a"]), "changed\n");
    assert!(cue.fails(&["edit", "a"]).contains("nothing to change"));
}

#[test]
fn rename_and_rm() {
    let cue = Cue::new();
    cue.ok(&["add", "a", "text"]);
    cue.ok(&["add", "b", "text"]);
    cue.fails(&["mv", "a", "b"]);
    cue.ok(&["mv", "a", "c"]);
    assert!(cue.fails(&["rm", "b"]).contains("nothing was deleted"));
    assert_eq!(cue.ok(&["list"]), "b\nc\n");
    cue.ok(&["rm", "--yes", "b", "c"]);
    assert_eq!(cue.ok(&["list"]), "");
}

/// Runs `cue copy a` with `script` standing in for both clipboard commands, so
/// tests leave the real one alone.
#[cfg(unix)]
fn copy_with(cue: &Cue, script: &str) -> std::process::ExitStatus {
    use std::{fs, os::unix::fs::PermissionsExt};

    for name in ["pbcopy", "wl-copy"] {
        let path = cue.dir.path().join(name);
        fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    cue.command(&["copy", "a"])
        .env("PATH", cue.dir.path())
        .env("WAYLAND_DISPLAY", "test")
        .status()
        .unwrap()
}

#[cfg(unix)]
#[test]
fn copy_pipes_the_text_to_the_clipboard_command() {
    let cue = Cue::new();
    cue.ok(&["add", "a", "héllo\nworld"]);
    let copied = cue.dir.path().join("copied");
    assert!(copy_with(&cue, &format!("/bin/cat > '{}'", copied.display())).success());
    assert_eq!(std::fs::read_to_string(copied).unwrap(), "héllo\nworld");
}

#[cfg(unix)]
#[test]
fn copy_fails_when_the_clipboard_command_does() {
    let cue = Cue::new();
    cue.ok(&["add", "a", &"x".repeat(300_000)]);
    assert!(!copy_with(&cue, "exit 1").success());
}
