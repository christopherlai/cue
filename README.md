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
| Ctrl+N | Add a prompt |
| Ctrl+E | Edit or rename the selected prompt |
| Ctrl+D | Delete it, after asking |
| Ctrl+U | Clear the search |
| Page Up / Page Down | Scroll the preview |
| Esc | Cancel or quit |

Adding and editing open a form for the name, description, tags and text. Put
commas between tags.

| Key | What it does |
|---|---|
| Tab / Shift+Tab | Go to the next or previous field |
| Ctrl+S | Save |
| Ctrl+O | Open the text in `$VISUAL`, `$EDITOR` or vi, then return to the form |
| Esc | Cancel, after asking if you changed something |

`cue select` opens the same screen, without the keys that change prompts, and
prints the prompt you choose. You can use it inside other commands:

```sh
prompt=$(cue select) && claude "$prompt"
```

The `&&` means claude only starts if you selected something, not if you cancelled.

## Commands

```sh
cue add review "Review this diff for bugs." -d "Find bugs" -t git
cue add plan                    # write it in the form
pbpaste | cue add notes         # text from stdin
cue list                        # or: cue list bugs, cue list --tag git
cue show review                 # prints only the prompt text
cue copy review                 # to the clipboard
cue edit review                 # in the form
cue edit review -t git -t code  # or change just the given parts
cue rename review code-review
cue rm code-review
```

`list` and `show` take `--json`.

## Rex

Use your prompts in the Rex terminal. Install cue itself first, as shown at the
top, then run:

```sh
cue rex install
```

This installs two things: a skill for your coding agent and actions for the Rex
command palette. Run it again after updating cue, or after moving cue or your
prompt folder.

The skill teaches your agent to send a saved prompt to another pane, open the
selection screen for you or save a new prompt. Sending prompts to other panes
needs `jq`. The skill goes in Claude's skills folder, `~/.claude/skills` unless
you set `CLAUDE_CONFIG_DIR`. Use `--skills-dir` for an agent that keeps its
skills somewhere else.

The palette actions go in `cue.lua` in your Rex config folder,
`$XDG_CONFIG_HOME/rex`, else `~/.config/rex`. To turn them on, add this line to
`init.lua` in the same folder, then run `rex config reload`:

```lua
require("cue")
```

| Action | What it does |
|---|---|
| Cue: Select Prompt… | Pastes the prompt you choose into the focused pane, without pressing Enter |
| Cue: Save Clipboard as Prompt… | Asks for a name and saves the clipboard text under it (Mac only) |
| Cue: Browse Prompts | Opens `cue` in a split to the right |

To open one with a shortcut, add a line like this to `init.lua`:

```lua
rex.bind("alt+cmd+p", "cue_select")
```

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
