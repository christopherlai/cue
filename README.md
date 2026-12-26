# cue

Save, find and reuse your frequently used prompts from the terminal.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/cue-dark.png">
  <img src="docs/cue-light.png" alt="cue in a terminal, with a list of prompts on the left and the text of the selected one on the right">
</picture>

```sh
curl -fsSL https://raw.githubusercontent.com/christopherlai/cue/main/install.sh | sh
```

This installs the latest version on macOS or Linux, on arm64 or x86_64. It
checks the download and puts `cue` in `~/.local/bin`, without `sudo`. Run it
again to update.

To choose the version or the folder, set them before `sh`:

```sh
curl -fsSL https://raw.githubusercontent.com/christopherlai/cue/main/install.sh | CUE_VERSION=0.1.0 CUE_INSTALL_DIR=~/bin sh
```

To remove cue, run `rm ~/.local/bin/cue`. Your prompts stay where they are, see
[Storage](#storage).

If you ran `cue rex install`, first take `require("cue")` and any cue shortcuts
out of Rex's `init.lua`, because Rex's config fails if the file it loads is gone.
Then delete `~/.config/rex/cue.lua` and `~/.claude/skills/cue-rex`, and run
`rex config reload`.

To build it from source instead, run this in a copy of this repository:

```sh
cargo install --path .
```

The [CUE language](https://cuelang.org) also has a command named `cue`. If you
have both, the one that comes first on your `PATH` runs.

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
cue export > prompts.json       # or: cue export bugs, cue export --tag git
cue import prompts.json
```

`list` and `show` take `--json`.

## Use your prompts on another computer

Export them to a file, take it to the other computer in any way you like, and
import it there:

```sh
cue export > prompts.json
cue import prompts.json
```

If you already have a different prompt with the same name, both are kept and the
new one is added as `review-2`. To replace yours instead, use
`cue import --replace prompts.json`. Prompts you already have are skipped, so you
can import again later to get the new ones.

If you can reach the other computer with SSH, one line does both:

```sh
cue export | ssh work '~/.local/bin/cue import -'
```

This is a copy, so deleting or renaming a prompt on one computer does not change
the other.

The file is plain text. Look through it before you share it, in case some prompts
are private, and before you import one from someone else, because your agent may
follow what it says.

## Rex

Use your prompts in the Rex terminal. Install cue itself first, as shown at the
top, then run:

```sh
cue rex install
```

This installs two things: a skill for your coding agent and actions for the Rex
command palette. Run it again after updating cue, or after moving cue or your
prompt folder.

![The Rex command palette with the three cue actions, over a terminal](docs/rex-palette.png)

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

## Making a release

Change the version in `Cargo.toml` and run `cargo build`, which updates
`Cargo.lock` too. Commit and push both, then push a tag with the same version:

```sh
git tag v0.2.0 && git push origin v0.2.0
```

GitHub runs the tests first, and publishes nothing if anything fails.

## License

cue is available under the [MIT license](LICENSE).
