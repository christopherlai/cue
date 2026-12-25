# cue

Save, find and reuse your frequently used prompts from the terminal.

```sh
cargo install --path .
```

## Browse

Run `cue` to browse your prompts. Type to search, use the arrow keys to move,
and press Enter to copy.

| Key | What it does |
|---|---|
| Ctrl+N | Add a prompt in your editor |
| Ctrl+E | Edit the selected prompt in your editor |
| Ctrl+R | Rename it |
| Ctrl+D | Delete it, after asking |
| Ctrl+U | Clear the search |
| Page Up / Page Down | Scroll the preview |
| Esc | Cancel or quit |

`cue pick` opens the same screen, without the keys that change prompts, and prints the prompt you choose, so you can
use it inside other commands:

```sh
prompt=$(cue pick) && claude "$prompt"
```

The `&&` means claude only starts if you picked something, not if you cancelled.

## Commands

```sh
cue add review "Review this diff for bugs." -d "Find bugs" -t git
cue add plan                    # write it in $VISUAL or $EDITOR
pbpaste | cue add notes         # text from stdin
cue list                        # or: cue list bugs, cue list --tag git
cue show review                 # prints only the prompt text
cue copy review                 # to the clipboard
cue edit review                 # in your editor
cue edit review -t git -t code  # or change just the given parts
cue rename review code-review
cue rm code-review
```

`list` and `show` take `--json`.

## Agent skills

Teach your coding agent to use your prompts in Rex. It can then send a saved
prompt to another pane, open the picker for you or save a new prompt:

```sh
cue skill install rex
```

Install cue itself first, as shown at the top, so that new panes can find it.
Sending prompts to other panes also needs `jq`.

The skill goes in Claude's skills folder, `~/.claude/skills` unless you set
`CLAUDE_CONFIG_DIR`. Use `--dir` for an agent that keeps its skills somewhere
else, and run it again after updating cue.

## Storage

Each prompt is a Markdown file, `<name>.md`, in `$CUE_DIR`, else
`$XDG_DATA_HOME/cue`, else `~/.local/share/cue`. Edit the files by hand or keep
the directory in git. The frontmatter is optional:

```markdown
+++
description = "Find bugs"
tags = ["git"]
+++

Review this diff for bugs.
```
