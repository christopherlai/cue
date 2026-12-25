# cue

Save, find and reuse your frequently used prompts from the terminal.

```sh
cargo install --path .
```

## Browse

Run `cue` to browse your prompts. Type to search, use the arrow keys to move,
and press Enter to copy.

`cue pick` opens the same screen but prints the prompt you choose, so you can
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
