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
