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

#[test]
fn import_keeps_both_unless_told_to_replace() {
    let (home, work) = (Cue::new(), Cue::new());
    let copy = |from: &Cue, to: &Cue, flag: &[&str]| {
        let file = from.dir.path().join("prompts.json");
        std::fs::write(&file, from.ok(&["export"])).unwrap();
        to.ok(&[&["import", file.to_str().unwrap()], flag].concat())
    };
    home.ok(&[
        "add",
        "plan",
        "Plan it\n\n\"well\"",
        "-d",
        "Split up",
        "-t",
        "a,b",
    ]);
    home.ok(&["add", "review", "from home"]);
    work.ok(&["add", "review", "from work"]);

    assert_eq!(
        copy(&home, &work, &[]),
        "Added plan\nAdded review-2, because you have a different review\n"
    );
    assert_eq!(
        work.ok(&["show", "plan", "--json"]),
        home.ok(&["show", "plan", "--json"])
    );
    assert_eq!(work.ok(&["show", "review"]), "from work\n");
    assert_eq!(work.ok(&["show", "review-2"]), "from home\n");

    // Both have everything after one trip each way.
    copy(&work, &home, &[]);
    assert_eq!(copy(&home, &work, &[]), "Skipped 3 you already have\n");
    assert_eq!(copy(&work, &home, &[]), "Skipped 3 you already have\n");

    home.ok(&["edit", "review", "newer"]);
    let replaced = copy(&home, &work, &["--replace"]);
    assert!(replaced.contains("Replaced review\n"), "{replaced}");
    assert_eq!(work.ok(&["export"]), home.ok(&["export"]));
}

#[test]
fn rex_install_writes_the_skill_and_the_palette_actions() {
    let cue = Cue::new();
    let config = cue.dir.path().join("config");
    let skills = cue.dir.path().join("skills");
    let output = cue
        .command(&["rex", "install", "--skills-dir", skills.to_str().unwrap()])
        .env("CUE_DIR", cue.dir.path().join("my \"prompts\""))
        .env("XDG_CONFIG_HOME", &config)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");

    let skill = std::fs::read_to_string(skills.join("cue-rex/SKILL.md")).unwrap();
    assert_eq!(skill, include_str!("../skills/cue-rex/SKILL.md"));

    let lua = std::fs::read_to_string(config.join("rex/cue.lua")).unwrap();
    let prompts = format!("{}/my \\\"prompts\\\"", cue.dir.path().display());
    assert!(lua.contains(concat!("local cue = \"", env!("CARGO_BIN_EXE_cue"), "\"\n")));
    assert!(lua.contains(&format!("local cue_dir = \"{prompts}\"\n")));
}

/// Runs `cue copy a` with `script` standing in for both clipboard commands, so
/// tests leave the real one alone.
#[cfg(unix)]
fn copy_with(cue: &Cue, script: &str) -> std::process::ExitStatus {
    // Written by another process, because commands started by other tests could
    // inherit the open file, and Linux does not run a file open for writing.
    let written = Command::new("sh")
        .arg("-c")
        .arg(r#"echo "$1" | tee pbcopy > wl-copy && chmod +x pbcopy wl-copy"#)
        .arg("sh")
        .arg(format!("#!/bin/sh\n{script}"))
        .current_dir(cue.dir.path())
        .status()
        .unwrap();
    assert!(written.success());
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
    // More than a pipe holds, but less than Linux allows in one argument.
    cue.ok(&["add", "a", &"x".repeat(100_000)]);
    assert!(!copy_with(&cue, "exit 1").success());
}

/// Drives the browser in a terminal that, unlike most, never answers questions
/// such as where the cursor is.
#[cfg(unix)]
#[test]
fn writing_in_the_form_never_loses_work() {
    use rustix::{pty, termios};
    use std::{
        fs::{self, File},
        io::Read,
        sync::mpsc,
        time::Duration,
    };

    let cue = Cue::new();
    let dir = cue.dir.path();
    let prompt = dir.join("prompts/new.md");
    fs::write(dir.join("editor"), "echo three >> \"$1\"").unwrap();

    let control = pty::openpt(pty::OpenptFlags::RDWR | pty::OpenptFlags::NOCTTY).unwrap();
    pty::grantpt(&control).unwrap();
    pty::unlockpt(&control).unwrap();
    let name = pty::ptsname(&control, vec![])
        .unwrap()
        .into_string()
        .unwrap();
    let terminal = File::options().read(true).write(true).open(name).unwrap();
    let size = termios::Winsize {
        ws_row: 24,
        ws_col: 80,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    termios::tcsetwinsize(&terminal, size).unwrap();
    let mut browser = cue
        .command(&[])
        .env("EDITOR", format!("sh '{}'", dir.join("editor").display()))
        .env_remove("VISUAL")
        .stdin(terminal.try_clone().unwrap())
        .stdout(terminal.try_clone().unwrap())
        .stderr(terminal)
        .spawn()
        .unwrap();

    let mut keys = File::from(control);
    let mut screen = keys.try_clone().unwrap();
    let (sender, output) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buffer = [0; 4096];
        while let Ok(length @ 1..) = screen.read(&mut buffer) {
            let _ = sender.send(String::from_utf8_lossy(&buffer[..length]).into_owned());
        }
    });
    // Waits for one word, as spaces that were already there are not drawn again.
    let mut press = |text: &str, expected: &str| {
        keys.write_all(text.as_bytes()).unwrap();
        let mut seen = String::new();
        while !seen.contains(expected) {
            match output.recv_timeout(Duration::from_secs(10)) {
                Ok(text) => seen.push_str(&text),
                Err(_) => panic!("no {expected:?} in {seen:?}"),
            }
        }
    };
    press("", "0/0");
    press("\x0e", "New");
    press("new\t\tgit, code\tone\rtwo\x0f", "three");
    press("\x13", "Added");
    assert_eq!(cue.ok(&["show", "new"]), "one\ntwo\nthree\n");
    assert_eq!(cue.ok(&["list"]), "new    [git, code]\n");

    press("\x05", "Edit");
    press("zero\r\x13", "Updated");
    assert_eq!(cue.ok(&["show", "new"]), "zero\none\ntwo\nthree\n");

    press("\x05", "Edit");
    fs::write(prompt, "theirs").unwrap();
    press("mine\r\x13", "elsewhere");
    // Back to the name, where the cursor is at the end.
    press("\x1b[Z\x1b[Z\x1b[Z2\x13", "Added");
    press("\x1b", "");
    assert!(browser.wait().unwrap().success());
    assert_eq!(cue.ok(&["show", "new"]), "theirs\n");
    assert_eq!(cue.ok(&["show", "new2"]), "mine\nzero\none\ntwo\nthree\n");
}
