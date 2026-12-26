//! The full-screen prompt browser. It draws on stderr, so the output of
//! `$(cue select)` is only the chosen prompt.

use std::io::{self, IsTerminal, Stderr};

use anyhow::{Result, bail};
use ratatui::{
    Frame, Terminal,
    backend::CrosstermBackend,
    crossterm::{
        event::{
            self, DisableBracketedPaste, DisableFocusChange, EnableBracketedPaste,
            EnableFocusChange, Event, KeyCode, KeyModifiers,
        },
        execute,
        terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
    },
    layout::{Constraint, Layout},
    style::{Style, Stylize},
    text::{Line, Text},
    widgets::{Block, List, ListState, Paragraph, Wrap},
};

use crate::{
    clipboard, editor,
    prompt::Prompt,
    store::{Listing, Store},
};

/// Runs until the user leaves. Enter returns the prompt when `selecting` and
/// copies it otherwise.
pub fn browse(store: &Store, query: String, selecting: bool) -> Result<Option<Prompt>> {
    // Not stdout, which `$(cue select)` captures.
    if !io::stdin().is_terminal() || !io::stderr().is_terminal() {
        bail!("browsing prompts needs a terminal for stdin and stderr");
    }
    let mut browser = Browser::new(store.list()?, query, selecting);
    let _restore = RestoreTerminal;
    enter_screen()?;
    let mut terminal = Terminal::new(CrosstermBackend::new(io::stderr()))?;
    loop {
        terminal.draw(|frame| browser.draw(frame))?;
        let Some(action) = browser.handle(event::read()?) else {
            continue;
        };
        let mut select = browser.selected().map(|prompt| prompt.name.clone());
        let result = match action {
            Action::Quit => return Ok(None),
            Action::Refresh => Ok(std::mem::take(&mut browser.status)),
            // Read again, as the file may have changed since it was listed.
            Action::Choose(name) => match store.get(&name) {
                Ok(prompt) if selecting => return Ok(Some(prompt)),
                Ok(prompt) => clipboard::copy(&prompt.body).map(|()| format!("Copied {name}")),
                Err(error) => Err(error),
            },
            Action::Add(name) => with_editor(&mut terminal, || {
                editor::add(store, &Prompt::parse(&name, "")?)
            })
            .map(|()| {
                browser.query.clear();
                select = Some(name.clone());
                format!("Added {name}")
            }),
            Action::Edit(name) => {
                with_editor(&mut terminal, || editor::change(store, &store.get(&name)?)).map(
                    |changed| match changed {
                        true => format!("Updated {name}"),
                        false => format!("No changes to {name}"),
                    },
                )
            }
            Action::Rename(from, to) => store.rename(&from, &to).map(|()| {
                browser.query.clear();
                select = Some(to.clone());
                format!("Renamed {from} to {to}")
            }),
            Action::Delete(name) => store.delete(&name).map(|()| format!("Deleted {name}")),
        };
        browser.status = result.unwrap_or_else(|error| format!("{error:#}"));
        browser.prompts = store.list()?.prompts;
        browser.select(select);
    }
}

/// Gives the terminal to the editor and takes it back afterwards.
fn with_editor<T>(terminal: &mut Screen, edit: impl FnOnce() -> Result<T>) -> Result<T> {
    drop(RestoreTerminal);
    let result = edit();
    enter_screen()?;
    // Not clear(), which fails if the terminal is slow to report its cursor.
    *terminal = Terminal::new(CrosstermBackend::new(io::stderr()))?;
    result
}

type Screen = Terminal<CrosstermBackend<Stderr>>;

fn enter_screen() -> io::Result<()> {
    enable_raw_mode()?;
    execute!(
        io::stderr(),
        EnterAlternateScreen,
        EnableBracketedPaste,
        EnableFocusChange
    )
}

/// Runs on every way out, including errors and panics.
struct RestoreTerminal;

impl Drop for RestoreTerminal {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(
            io::stderr(),
            DisableFocusChange,
            DisableBracketedPaste,
            LeaveAlternateScreen
        );
    }
}

/// What the browser asks its loop to do, by prompt name.
#[derive(Debug, PartialEq)]
enum Action {
    Quit,
    Refresh,
    Choose(String),
    Add(String),
    Edit(String),
    Rename(String, String),
    Delete(String),
}

/// A question on the bottom line that takes typed text until Enter or Esc.
enum Question {
    Add,
    Rename(String),
    Delete(String),
}

struct Browser {
    prompts: Vec<Prompt>,
    query: String,
    question: Option<(Question, String)>,
    selecting: bool,
    list: ListState,
    scroll: u16,
    status: String,
}

impl Browser {
    fn new(listing: Listing, query: String, selecting: bool) -> Self {
        let status = match listing.problems.len() {
            0 => String::new(),
            n => format!("Skipped {n} unreadable file(s), see `cue list`"),
        };
        Self {
            prompts: listing.prompts,
            query,
            question: None,
            selecting,
            list: ListState::default().with_selected(Some(0)),
            scroll: 0,
            status,
        }
    }

    fn selected(&self) -> Option<&Prompt> {
        self.prompts
            .iter()
            .filter(|prompt| prompt.matches(&self.query))
            .nth(self.list.selected()?)
    }

    fn select(&mut self, name: Option<String>) {
        let index = self
            .prompts
            .iter()
            .filter(|prompt| prompt.matches(&self.query))
            .position(|prompt| Some(&prompt.name) == name.as_ref());
        if index.is_some() {
            self.list.select(index);
        }
    }

    fn handle(&mut self, event: Event) -> Option<Action> {
        let key = match event {
            Event::Key(key) => key,
            // As typed keys, a line break would choose a prompt and leave the
            // rest of the paste to the shell.
            Event::Paste(text) => {
                self.edit_text(|input| input.push_str(&text));
                return None;
            }
            // Prompts may have changed while the user was in another pane.
            Event::FocusGained => return Some(Action::Refresh),
            _ => return None,
        };
        self.status.clear();
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let idle = self.question.is_none();
        let manage = ctrl && idle && !self.selecting;
        let selected = self.selected().map(|prompt| prompt.name.clone());
        match key.code {
            KeyCode::Char('c') if ctrl => return Some(Action::Quit),
            KeyCode::Esc if idle => return Some(Action::Quit),
            KeyCode::Esc => self.question = None,
            KeyCode::Enter => {
                return match self.question.take() {
                    None => selected.map(Action::Choose),
                    Some((Question::Add, name)) => Some(Action::Add(name)),
                    Some((Question::Rename(from), to)) => Some(Action::Rename(from, to)),
                    Some((Question::Delete(name), answer)) => {
                        matches!(answer.as_str(), "y" | "Y" | "yes").then_some(Action::Delete(name))
                    }
                };
            }
            KeyCode::Char('n') if manage => self.question = Some((Question::Add, String::new())),
            KeyCode::Char('e') if manage => return selected.map(Action::Edit),
            KeyCode::Char('r') if manage => {
                self.question = selected.map(|name| (Question::Rename(name.clone()), name));
            }
            KeyCode::Char('d') if manage => {
                self.question = selected.map(|name| (Question::Delete(name), String::new()));
            }
            KeyCode::Up if idle => {
                self.list.select_previous();
                self.scroll = 0;
            }
            KeyCode::Down if idle => {
                self.list.select_next();
                self.scroll = 0;
            }
            KeyCode::PageUp => self.scroll = self.scroll.saturating_sub(10),
            KeyCode::PageDown => self.scroll = self.scroll.saturating_add(10),
            KeyCode::Char('u') if ctrl => self.edit_text(String::clear),
            KeyCode::Backspace => self.edit_text(|input| {
                input.pop();
            }),
            KeyCode::Char(c) if !ctrl => self.edit_text(|input| input.push(c)),
            _ => {}
        }
        None
    }

    /// Changes the answer to an open question, or else the search.
    fn edit_text(&mut self, change: impl FnOnce(&mut String)) {
        if let Some((_, answer)) = &mut self.question {
            change(answer);
        } else {
            change(&mut self.query);
            self.list.select_first();
            self.scroll = 0;
        }
    }

    fn draw(&mut self, frame: &mut Frame) {
        let bottom = match &self.question {
            Some((question, answer)) => {
                let label = match question {
                    Question::Add => "Name of the new prompt: ".to_owned(),
                    Question::Rename(from) => format!("Rename {from} to: "),
                    Question::Delete(name) => format!("Delete {name}? Type y and press Enter: "),
                };
                Line::from(vec![label.bold(), answer.as_str().into()]).into()
            }
            None if !self.status.is_empty() => Text::from(self.status.as_str()).yellow(),
            None if self.selecting => {
                Text::from("Enter select  Up/Down move  PgUp/PgDn scroll  Esc quit").dim()
            }
            None => Text::from("Enter copy  ^N new  ^E edit  ^R rename  ^D delete  Esc quit").dim(),
        };
        let asking = self.question.as_ref().map(|_| bottom.width() as u16);
        // Wrapped, because an error can hold the path to an unsaved edit.
        let bottom = Paragraph::new(bottom).wrap(Wrap { trim: false });
        let [search, main, footer] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Fill(1),
            Constraint::Length(bottom.line_count(frame.area().width) as u16),
        ])
        .areas(frame.area());
        let [names, preview] = if main.width >= 80 {
            Layout::horizontal([Constraint::Percentage(35), Constraint::Fill(1)]).areas(main)
        } else {
            Layout::vertical([Constraint::Percentage(40), Constraint::Fill(1)]).areas(main)
        };

        let search_line = Line::from(vec!["Search: ".bold(), self.query.as_str().into()]);
        frame.set_cursor_position(match asking {
            Some(width) => (width, footer.y),
            None => (search_line.width() as u16, search.y),
        });
        frame.render_widget(search_line, search);

        let items: Vec<_> = self
            .prompts
            .iter()
            .filter(|prompt| prompt.matches(&self.query))
            .map(|prompt| {
                let description = prompt.description.as_str().dim();
                Line::from(vec![prompt.name.as_str().into(), "  ".into(), description])
            })
            .collect();
        let title = format!(" Prompts {}/{} ", items.len(), self.prompts.len());
        let list = List::new(items)
            .block(Block::bordered().title(title))
            .highlight_style(Style::new().reversed());
        // Rendering also moves a selection that ran off the end back in range.
        frame.render_stateful_widget(list, names, &mut self.list);

        if let Some(prompt) = self.selected() {
            let mut lines = vec![];
            if !prompt.description.is_empty() {
                lines.push(prompt.description.clone().bold().into());
            }
            if !prompt.tags.is_empty() {
                lines.push(prompt.tags.join(", ").cyan().into());
            }
            if !lines.is_empty() {
                lines.push(Line::default());
            }
            // Ratatui drops tab characters.
            let body = prompt.body.replace('\t', "    ");
            lines.extend(body.lines().map(|line| Line::from(line.to_owned())));

            let block = Block::bordered().title(format!(" {} ", prompt.name));
            let inner = block.inner(preview);
            let text = Paragraph::new(lines).wrap(Wrap { trim: false });
            let hidden = (text.line_count(inner.width) as u16).saturating_sub(inner.height);
            let scroll = self.scroll.min(hidden);
            frame.render_widget(block, preview);
            frame.render_widget(text.scroll((scroll, 0)), inner);
            self.scroll = scroll;
        } else if self.prompts.is_empty() {
            let hint = "No prompts to show. Save one with `cue add <name>`.";
            frame.render_widget(Paragraph::new(hint).wrap(Wrap { trim: true }), preview);
        }

        frame.render_widget(bottom, footer);
    }
}

#[cfg(test)]
mod tests {
    use ratatui::{backend::TestBackend, crossterm::event::KeyEvent};

    use super::*;

    fn browser() -> Browser {
        let long = (1..=50).map(|n| format!("line {n}\n")).collect::<String>();
        let prompts = [("a", "first"), ("b", "second"), ("long", &long)]
            .map(|(name, text)| Prompt::parse(name, text).unwrap());
        let listing = Listing {
            prompts: prompts.into(),
            problems: vec![],
        };
        Browser::new(listing, String::new(), true)
    }

    /// Presses each key and draws after it, as the real loop does.
    fn press(browser: &mut Browser, keys: &[KeyCode]) -> (Option<Action>, String) {
        let mut terminal = Terminal::new(TestBackend::new(80, 12)).unwrap();
        let mut action = None;
        for key in keys {
            action = browser.handle(Event::Key(KeyEvent::from(*key)));
            terminal.draw(|frame| browser.draw(frame)).unwrap();
        }
        (action, terminal.backend().to_string())
    }

    fn ctrl(browser: &mut Browser, key: char) -> Option<Action> {
        let key = KeyEvent::new(KeyCode::Char(key), KeyModifiers::CONTROL);
        browser.handle(Event::Key(key))
    }

    #[test]
    fn typing_filters_and_enter_selects() {
        let mut browser = browser();
        let (chosen, _) = press(&mut browser, &[KeyCode::Down, KeyCode::Enter]);
        assert_eq!(chosen, Some(Action::Choose("b".into())));
        let (chosen, screen) = press(&mut browser, &[KeyCode::Char('l'), KeyCode::Enter]);
        assert_eq!(chosen, Some(Action::Choose("long".into())));
        assert!(screen.contains("Prompts 1/3"), "{screen}");
        let (chosen, _) = press(&mut browser, &[KeyCode::Char('x'), KeyCode::Enter]);
        assert!(chosen.is_none());
    }

    #[test]
    fn pasting_a_line_break_searches_without_selecting() {
        let mut browser = browser();
        assert_eq!(browser.handle(Event::Paste("long\n".into())), None);
        assert_eq!(browser.selected().unwrap().name, "long");
    }

    #[test]
    fn moving_and_scrolling_stop_at_the_end() {
        let mut browser = browser();
        press(&mut browser, &[KeyCode::Down; 9]);
        let (_, screen) = press(&mut browser, &[KeyCode::PageDown; 9]);
        assert!(screen.contains("line 50"), "{screen}");
        let (_, screen) = press(&mut browser, &[KeyCode::PageUp]);
        assert!(!screen.contains("line 50"), "{screen}");
        let (chosen, _) = press(&mut browser, &[KeyCode::Up, KeyCode::Enter]);
        assert_eq!(chosen, Some(Action::Choose("b".into())));
    }

    #[test]
    fn deleting_and_renaming_ask_first() {
        let mut browser = browser();
        browser.selecting = false;
        for (answer, expected) in [('n', None), ('y', Some(Action::Delete("a".into())))] {
            assert_eq!(ctrl(&mut browser, 'd'), None);
            let (action, _) = press(&mut browser, &[KeyCode::Char(answer), KeyCode::Enter]);
            assert_eq!(action, expected);
        }
        ctrl(&mut browser, 'r');
        let (action, _) = press(&mut browser, &[KeyCode::Char('2'), KeyCode::Enter]);
        assert_eq!(action, Some(Action::Rename("a".into(), "a2".into())));
    }

    #[test]
    fn selecting_changes_nothing() {
        let mut browser = browser();
        for key in ['n', 'e', 'r', 'd'] {
            assert_eq!(ctrl(&mut browser, key), None);
            assert!(browser.question.is_none());
        }
    }
}
