---
name: cue-rex
description: Find, send and save the user's own reusable prompts with the cue CLI in a Rex terminal. Use when the user mentions cue or a saved prompt, wants one sent to an agent in another pane, wants to choose one on screen, or asks to keep a prompt for later.
---

# Saved prompts in Rex

`cue` stores the user's reusable prompts. This guide covers using them in Rex.
Run `cue --help` for every command, and see the `rex` skill for more on panes.

`$REX_BLOCK` is your own pane. If your session context says Rex can't tell which
pane you are in, don't rely on it. Ask the user which pane to use.

## Find a prompt

```sh
cue list                # every prompt, one per line
cue list review git     # those matching all of these words
cue show NAME           # only the text
```

If the user asks you to use a prompt yourself, read it with `cue show` and
follow it. If several could match, ask which one they mean.

## Send a prompt to another pane

Find the pane, and look at it to confirm that it is the right agent and that it
is waiting for input:

```sh
rex block ls --json
rex capture -b "$target" --trim | tail -n 30
```

Never send while the pane is asking for approval, because Enter could accept it.

Use the pane's full ID as `target`. Paste the prompt, then press Enter. This
needs `jq`:

```sh
cue show NAME --json |
  jq --arg id "$target" '{block_id: $id, event: {type: "paste", payload: {text: .body}}}' |
  rex api call -s "$target" block.event - &&
  rex send-key -s "$target" -b "$target" enter
```

- Don't use `rex send` for this. It types the text, which can break up a prompt
  that has several lines.
- Only paste into an agent or editor, not a shell, which may run the text.
- Leave out the `send-key` line if the user wants to edit the prompt first.
- Never send to your own pane.

Capture the pane again to check that the prompt arrived.

## Let the user choose

Open the selection screen in a pane below yours. The command waits until they
are done:

```sh
choice=$(mktemp)
rex split -b "$REX_BLOCK" --split=below --label "Select a prompt" --interactive --wait -- \
  sh -c 'cue select > "$1"' sh "$choice" && cat "$choice"
```

Exit code 1 usually means they cancelled, so ask what they want instead. For any
other error, leave the pane open and tell the user what it says. The user may
take a while, so allow the command several minutes.

`--interactive` makes the new pane read the user's shell settings, such as
`CUE_DIR` and `EDITOR`.

To let them browse and edit their prompts, leave a pane open instead:

```sh
rex split -b "$REX_BLOCK" --split=right --label cue --interactive -- cue
```

## Save a prompt

```sh
cue add NAME -d "What it is for" -t TAG - <<'PROMPT'
The text of the prompt.
PROMPT
```

- Names use lowercase letters, digits, `-` and `_`.
- `cue add` never replaces a prompt. To change one, use `cue edit NAME` with new
  text, `-d` or `-t`. Tags given with `-t` replace the old ones.
- Always pass text or flags to `cue edit`. On its own it opens an editor.
- Only change or delete a prompt when the user asks. Deleting takes
  `cue rm --yes NAME` and can't be undone.
