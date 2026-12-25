use std::io::{self, IsTerminal, Write};

use anyhow::{Result, bail};
use clap::{Args, Parser, Subcommand};

use crate::{prompt::Prompt, store::Store};

/// Save, find and reuse your frequently used prompts.
#[derive(Parser)]
#[command(version)]
pub struct Cli {
    #[command(subcommand)]
    command: Command,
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
}

#[derive(Args)]
struct AddArgs {
    /// Lowercase letters, digits, '-' and '_'
    name: String,
    /// Prompt text, read from stdin when omitted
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
    /// Words to look for in names, descriptions and tags
    query: Vec<String>,
    /// Only prompts with this tag (repeatable; all must match)
    #[arg(short, long = "tag", value_name = "TAG")]
    tags: Vec<String>,
    /// Print JSON, including each prompt's text
    #[arg(long)]
    json: bool,
}

impl Cli {
    pub fn run(self) -> Result<()> {
        let store = Store::from_env()?;
        match self.command {
            Command::Add(args) => add(&store, args)?,
            Command::List(args) => list(&store, args)?,
            Command::Show { name, json } => {
                let prompt = store.get(&name)?;
                let text = if json {
                    serde_json::to_string_pretty(&prompt)?
                } else {
                    prompt.body
                };
                writeln!(io::stdout(), "{text}")?;
            }
        }
        Ok(())
    }
}

fn add(store: &Store, args: AddArgs) -> Result<()> {
    let body = match args.body {
        Some(body) => read_body(body)?,
        None if io::stdin().is_terminal() => {
            bail!("no prompt text: pass it as an argument or pipe it in")
        }
        None => read_body("-".into())?,
    };
    let prompt = Prompt {
        name: args.name,
        description: args.description,
        tags: non_empty(args.tags),
        body,
    };
    store.create(&prompt)?;
    println!("Added {}", prompt.name);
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
    let query = args.query.join(" ");
    let prompts: Vec<_> = listing
        .prompts
        .into_iter()
        .filter(|p| p.matches(&query) && args.tags.iter().all(|tag| p.tags.contains(tag)))
        .collect();

    let mut out = io::stdout().lock();
    if args.json {
        writeln!(out, "{}", serde_json::to_string_pretty(&prompts)?)?;
        return Ok(());
    }
    if prompts.is_empty() {
        eprintln!("No matching prompts in {}", store.dir().display());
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
