# cue

Save, find and reuse your frequently used prompts from the terminal.

```sh
cargo install --path .
```

## Usage

```sh
cue add review "Review this diff for bugs." -d "Find bugs" -t git
pbpaste | cue add plan          # text from stdin
cue list                        # or: cue list bugs, cue list --tag git
cue show review                 # prints only the prompt text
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
