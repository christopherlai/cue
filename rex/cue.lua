-- Command palette actions for cue. Written by `cue rex install`.

local cue = "@CUE@"
local cue_dir = "@CUE_DIR@"

local function run(argv, opts)
  local result, err = rex.exec(argv, opts)
  if result == nil then error(err, 0) end
  if not result.ok then error(result.stderr:gsub("^error: ", ""):gsub("\n$", ""), 0) end
  return result.stdout
end

-- Closing the prompt is fine. Any other missing answer is an error.
local function answer(value, why, detail)
  if value == nil and why ~= "cancelled" then error(detail or why, 0) end
  return value
end

rex.action{
  name        = "cue_select",
  title       = "Cue: Select Prompt…",
  description = "Choose a prompt and paste it into the focused pane, without pressing Enter",
  category    = "Cue",
  keywords    = "prompts paste insert agent",
  run         = function(ctx)
    local prompts = rex.json.decode(run({ cue, "list", "--json" }, { env = { CUE_DIR = cue_dir } }))
    if #prompts == 0 then error("no prompts saved in " .. cue_dir, 0) end

    local items = {}
    for i, prompt in ipairs(prompts) do
      items[i] = {
        id       = prompt.name,
        subtitle = prompt.description,
        detail   = table.concat(prompt.tags, ", "),
      }
    end

    local name = answer(rex.ui.pick{
      title       = "Select prompt",
      placeholder = "Filter prompts",
      items       = items,
    })
    if name == nil then return end

    -- Read it again, in case it was edited while the list was open.
    local prompt = rex.json.decode(run({ cue, "show", name, "--json" }, { env = { CUE_DIR = cue_dir } }))
    local _, err = rex.call("block.event", {
      session_id = ctx.session_id,
      block_id   = ctx.block_id,
      event      = { type = "paste", payload = { text = prompt.body } },
    })
    if err ~= nil then error(err, 0) end
  end,
}

rex.action{
  name        = "cue_save_clipboard",
  title       = "Cue: Save Clipboard as Prompt…",
  description = "Save the text on the clipboard as a new prompt",
  category    = "Cue",
  keywords    = "prompts add new copy",
  run         = function()
    -- Without a UTF-8 locale, pbpaste loses accents.
    local text = run({ "/usr/bin/pbpaste" }, { env = { LC_CTYPE = "UTF-8" } })

    local name = answer(rex.ui.input{
      title       = "Save clipboard as prompt",
      placeholder = "Name: lowercase letters, digits, - and _",
    })
    if name == nil then return end

    run({ cue, "add", "--", name, "-" }, { env = { CUE_DIR = cue_dir }, stdin = text })
  end,
}

rex.action{
  name        = "cue_browse",
  title       = "Cue: Browse Prompts",
  description = "Open cue in a split to the right",
  category    = "Cue",
  keywords    = "prompts edit add rename delete",
  run         = function(ctx)
    local _, err = rex.session.new_split{
      anchor_id = ctx.block_id,
      direction = "horizontal",
      side      = "after",
      focus     = true,
      layout    = rex.layout.block{
        flavor  = "com.superlogical.terminal.shell",
        options = {
          command     = { "/usr/bin/env", "CUE_DIR=" .. cue_dir, cue },
          -- Also reads files like ~/.zshrc, where EDITOR is often set.
          interactive = true,
        },
      },
    }
    if err ~= nil then error(err, 0) end
  end,
}
