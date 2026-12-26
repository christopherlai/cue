use std::{
    collections::HashSet,
    fs,
    io::{self, IsTerminal, Write},
    path::PathBuf,
};

use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand};

use crate::{
    clipboard,
    form::{self, Form},
    prompt::{Prompt, validate_name},
    rex,
    store::Store,
    tui,
};

/// Save, find and reuse your frequently used prompts.
///
/// Run without a command to browse them.
#[derive(Parser)]
#[command(version)]
pub struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Save a new prompt
    Add(AddArgs),
    /// List prompts, optionally only those matching QUERY
    #[command(visible_alias = "ls")]
    List(ListArgs),
    /// Print a prompt's text
    Show {
        name: String,
        /// Print JSON, including the description and tags
        #[arg(long)]
        json: bool,
    },
    /// Choose a prompt on screen and print its text
    Select {
        /// Words to start searching for
        query: Vec<String>,
    },
    /// Copy a prompt's text to the clipboard
    #[command(visible_alias = "cp")]
    Copy { name: String },
    /// Change a prompt, in a form unless given what to change
    Edit(EditArgs),
    /// Rename a prompt
    #[command(visible_alias = "mv")]
    Rename { from: String, to: String },
    /// Delete prompts
    #[command(visible_alias = "delete")]
    Rm {
        #[arg(required = true)]
        names: Vec<String>,
        /// Do not ask for confirmation
        #[arg(short, long)]
        yes: bool,
    },
    /// Print prompts as JSON, to import on another computer
    Export(Filter),
    /// Add the prompts from an export
    Import {
        /// File made with `cue export`, or '-' for stdin
        file: String,
        /// Replace your prompts that have the same name, instead of keeping both
        #[arg(long)]
        replace: bool,
    },
    /// Use your prompts in the Rex terminal
    #[command(subcommand)]
    Rex(RexCommand),
}

#[derive(Subcommand)]
enum RexCommand {
    /// Install the agent skill and the command palette actions, or update them
    Install {
        /// Skills folder of your agent [default: ~/.claude/skills]
        #[arg(long)]
        skills_dir: Option<PathBuf>,
    },
}

#[derive(Args)]
struct AddArgs {
    /// Lowercase letters, digits, '-' and '_'
    name: String,
    /// Prompt text, or '-' for stdin; when omitted, piped input or a form
    body: Option<String>,
    /// One line on what the prompt is for
    #[arg(short, long, default_value = "")]
    description: String,
    /// Tag to file it under (repeatable)
    #[arg(short, long = "tag", value_name = "TAG")]
    tags: Vec<String>,
}

#[derive(Args)]
struct ListArgs {
    #[command(flatten)]
    filter: Filter,
    /// Print JSON, including each prompt's text
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct Filter {
    /// Words to look for in names, descriptions and tags
    query: Vec<String>,
    /// Only prompts with this tag (repeatable; all must match)
    #[arg(short, long = "tag", value_name = "TAG")]
    tags: Vec<String>,
}

#[derive(Args)]
struct EditArgs {
    name: String,
    /// New prompt text, or '-' for stdin
    body: Option<String>,
    /// New description
    #[arg(short, long)]
    description: Option<String>,
    /// New tags, replacing the old ones (repeatable; pass "" to clear)
    #[arg(short, long = "tag", value_name = "TAG")]
    tags: Vec<String>,
}

impl Cli {
    pub fn run(self) -> Result<()> {
        let store = Store::from_env()?;
        let Some(command) = self.command else {
            tui::with_screen(|screen| tui::browse(screen, &store, String::new(), false))?;
            return Ok(());
        };
        match command {
            Command::Add(args) => add(&store, args)?,
            Command::List(args) => list(&store, args)?,
            Command::Export(filter) => list(&store, ListArgs { filter, json: true })?,
            Command::Import { file, replace } => import(&store, &file, replace)?,
            Command::Show { name, json } => {
                let prompt = store.get(&name)?;
                let text = if json {
                    serde_json::to_string_pretty(&prompt)?
                } else {
                    prompt.body
                };
                writeln!(io::stdout(), "{text}")?;
            }
            Command::Select { query } => {
                let query = query.join(" ");
                let chosen = tui::with_screen(|screen| tui::browse(screen, &store, query, true))?;
                let Some(prompt) = chosen else {
                    bail!("nothing was selected");
                };
                writeln!(io::stdout(), "{}", prompt.body)?;
            }
            Command::Copy { name } => {
                clipboard::copy(&store.get(&name)?.body)?;
                println!("Copied {name}");
            }
            Command::Edit(args) => edit(&store, args)?,
            Command::Rename { from, to } => {
                store.rename(&from, &to)?;
                println!("Renamed {from} to {to}");
            }
            Command::Rm { names, yes } => rm(&store, &names, yes)?,
            Command::Rex(RexCommand::Install { skills_dir }) => {
                println!("Installed {}", rex::install_skill(skills_dir)?.display());
                println!("Installed {}", rex::install_palette(&store.dir)?.display());
                println!("Next, to add cue to the command palette:");
                println!("  1. Add require(\"cue\") to init.lua in the same folder");
                println!("  2. Run: rex config reload");
            }
        }
        Ok(())
    }
}

fn add(store: &Store, args: AddArgs) -> Result<()> {
    let mut prompt = Prompt {
        name: args.name,
        description: args.description,
        tags: non_empty(args.tags),
        body: String::new(),
    };
    if args.body.is_none() && io::stdin().is_terminal() {
        return show_form(store, Form::add(prompt));
    }
    prompt.body = read_body(args.body.unwrap_or("-".into()))?;
    store.create(&prompt)?;
    println!("Added {}", prompt.name);
    Ok(())
}

fn edit(store: &Store, args: EditArgs) -> Result<()> {
    let old = store.get(&args.name)?;
    if args.body.is_none() && args.description.is_none() && args.tags.is_empty() {
        if !io::stdin().is_terminal() {
            bail!("nothing to change: pass new text, --description or --tag");
        }
        return show_form(store, Form::edit(old));
    }
    let mut new = old.clone();
    if let Some(body) = args.body {
        new.body = read_body(body)?;
    }
    if let Some(description) = args.description {
        new.description = description;
    }
    if !args.tags.is_empty() {
        new.tags = non_empty(args.tags);
    }
    if new != old {
        store.update(&new)?;
        println!("Updated {}", old.name);
    } else {
        println!("No changes to {}", old.name);
    }
    Ok(())
}

fn show_form(store: &Store, form: Form) -> Result<()> {
    let saved = tui::with_screen(|screen| form::run(screen, store, form))?;
    let Some((_, message)) = saved else {
        bail!("closed without saving");
    };
    println!("{message}");
    Ok(())
}

fn rm(store: &Store, names: &[String], yes: bool) -> Result<()> {
    if !yes {
        eprint!("Delete {}? [y/N] ", names.join(", "));
        let mut answer = String::new();
        io::stdin().read_line(&mut answer)?;
        if !matches!(answer.trim(), "y" | "Y" | "yes") {
            bail!("nothing was deleted");
        }
    }
    for name in names {
        store.delete(name)?;
        // Not println!, which panics on a closed pipe and would skip the rest.
        let _ = writeln!(io::stdout(), "Deleted {name}");
    }
    Ok(())
}

fn non_empty(tags: Vec<String>) -> Vec<String> {
    tags.into_iter().filter(|t| !t.trim().is_empty()).collect()
}

fn read_body(body: String) -> Result<String> {
    if body == "-" {
        return Ok(io::read_to_string(io::stdin())?);
    }
    Ok(body)
}

fn list(store: &Store, args: ListArgs) -> Result<()> {
    let listing = store.list()?;
    for problem in &listing.problems {
        eprintln!("warning: {problem}");
    }
    let query = args.filter.query.join(" ");
    let prompts: Vec<_> = listing
        .prompts
        .into_iter()
        .filter(|p| p.matches(&query) && args.filter.tags.iter().all(|tag| p.tags.contains(tag)))
        .collect();

    if prompts.is_empty() {
        eprintln!("No matching prompts in {}", store.dir.display());
    }
    let mut out = io::stdout().lock();
    if args.json {
        writeln!(out, "{}", serde_json::to_string_pretty(&prompts)?)?;
        return Ok(());
    }
    let width = prompts.iter().map(|p| p.name.len()).max().unwrap_or(0);
    for prompt in &prompts {
        // A hand-written description may span lines; the listing is one line per prompt.
        let description: Vec<_> = prompt.description.split_whitespace().collect();
        let mut line = format!("{:width$}  {}", prompt.name, description.join(" "));
        if !prompt.tags.is_empty() {
            line.push_str(&format!("  [{}]", prompt.tags.join(", ")));
        }
        writeln!(out, "{}", line.trim_end())?;
    }
    Ok(())
}

fn import(store: &Store, file: &str, replace: bool) -> Result<()> {
    let text = if file == "-" {
        io::read_to_string(io::stdin())?
    } else {
        fs::read_to_string(file).with_context(|| format!("cannot read {file}"))?
    };
    let prompts: Vec<Prompt> =
        serde_json::from_str(&text).with_context(|| format!("{file} is not a cue export"))?;

    // The same prompt under another name counts as known too, or importing back
    // and forth would add copies each time. When replacing, the name matters.
    let key = |p: &Prompt| anyhow::Ok((replace.then(|| p.name.clone()), p.to_document()?));
    let known: HashSet<_> = store
        .list()?
        .prompts
        .iter()
        .map(key)
        .collect::<Result<_>>()?;
    let mut skipped = 0;
    for mut prompt in prompts {
        validate_name(&prompt.name)?;
        if known.contains(&key(&prompt)?) {
            skipped += 1;
            continue;
        }
        let name = prompt.name.clone();
        let (saved, message) = if store.new_path(&name).is_ok() {
            (store.create(&prompt), format!("Added {name}"))
        } else if replace {
            (store.update(&prompt), format!("Replaced {name}"))
        } else {
            let mut names = (2..).map(|number| format!("{name}-{number}"));
            prompt.name = names.find(|name| store.new_path(name).is_ok()).unwrap();
            let message = format!("Added {}, because you have a different {name}", prompt.name);
            (store.create(&prompt), message)
        };
        saved.with_context(|| format!("cannot import {name}"))?;
        // Not println!, which panics on a closed pipe and would skip the rest.
        let _ = writeln!(io::stdout(), "{message}");
    }
    if skipped > 0 {
        let _ = writeln!(io::stdout(), "Skipped {skipped} you already have");
    }
    Ok(())
}
