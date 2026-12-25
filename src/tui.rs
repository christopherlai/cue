//! The full-screen prompt browser. It draws on stderr, so the output of
//! `$(cue pick)` is only the chosen prompt.

use std::{
    io::{self, IsTerminal},
    ops::ControlFlow,
};

use anyhow::{Result, bail};
use ratatui::{
    Frame, Terminal,
    backend::CrosstermBackend,
    crossterm::{
        event::{self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyModifiers},
        execute,
        terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
    },
    layout::{Constraint, Layout},
    style::{Style, Stylize},
    text::Line,
    widgets::{Block, List, ListState, Paragraph, Wrap},
};

use crate::{
    clipboard,
    prompt::Prompt,
    store::{Listing, Store},
};

/// Runs until the user leaves. Enter returns the prompt when `picking` and
/// copies it otherwise.
pub fn browse(store: &Store, query: String, picking: bool) -> Result<Option<Prompt>> {
    // Not stdout, which `$(cue pick)` captures.
    if !io::stdin().is_terminal() || !io::stderr().is_terminal() {
        bail!("browsing prompts needs a terminal for stdin and stderr");
    }
    let mut browser = Browser::new(store.list()?, query, picking);
    let _restore = RestoreTerminal;
    enable_raw_mode()?;
    execute!(io::stderr(), EnterAlternateScreen, EnableBracketedPaste)?;
    let mut terminal = Terminal::new(CrosstermBackend::new(io::stderr()))?;
    loop {
        terminal.draw(|frame| browser.draw(frame))?;
        let ControlFlow::Break(chosen) = browser.handle(event::read()?) else {
            continue;
        };
        let Some(Prompt { name, .. }) = chosen else {
            return Ok(None);
        };
        // Read again, as the file may have changed since the browser opened.
        let result = match store.get(&name) {
            Ok(prompt) if picking => return Ok(Some(prompt)),
            Ok(prompt) => clipboard::copy(&prompt.body),
            Err(error) => Err(error),
        };
        browser.status = match result {
            Ok(()) => format!("Copied {name}"),
            Err(error) => format!("{error:#}"),
        };
    }
}

/// Runs on every way out, including errors and panics.
struct RestoreTerminal;

impl Drop for RestoreTerminal {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(io::stderr(), DisableBracketedPaste, LeaveAlternateScreen);
    }
}

struct Browser {
    prompts: Vec<Prompt>,
    query: String,
    picking: bool,
    list: ListState,
    scroll: u16,
    status: String,
}

impl Browser {
    fn new(listing: Listing, query: String, picking: bool) -> Self {
        let status = match listing.problems.len() {
            0 => String::new(),
            n => format!("Skipped {n} unreadable file(s), see `cue list`"),
        };
        Self {
            prompts: listing.prompts,
            query,
            picking,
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

    /// Breaks with the prompt chosen by Enter, or `None` to leave.
    fn handle(&mut self, event: Event) -> ControlFlow<Option<Prompt>> {
        let key = match event {
            Event::Key(key) => key,
            // As typed keys, a line break would pick a prompt and leave the
            // rest of the paste to the shell.
            Event::Paste(text) => {
                self.query.push_str(&text);
                self.select_first();
                return ControlFlow::Continue(());
            }
            _ => return ControlFlow::Continue(()),
        };
        self.status.clear();
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc => return ControlFlow::Break(None),
            KeyCode::Char('c') if ctrl => return ControlFlow::Break(None),
            KeyCode::Enter => {
                if let Some(prompt) = self.selected().cloned() {
                    return ControlFlow::Break(Some(prompt));
                }
            }
            KeyCode::Up => {
                self.list.select_previous();
                self.scroll = 0;
            }
            KeyCode::Down => {
                self.list.select_next();
                self.scroll = 0;
            }
            KeyCode::PageUp => self.scroll = self.scroll.saturating_sub(10),
            KeyCode::PageDown => self.scroll = self.scroll.saturating_add(10),
            KeyCode::Char('u') if ctrl => {
                self.query.clear();
                self.select_first();
            }
            KeyCode::Backspace => {
                self.query.pop();
                self.select_first();
            }
            KeyCode::Char(c) if !ctrl => {
                self.query.push(c);
                self.select_first();
            }
            _ => {}
        }
        ControlFlow::Continue(())
    }

    fn select_first(&mut self) {
        self.list.select_first();
        self.scroll = 0;
    }

    fn draw(&mut self, frame: &mut Frame) {
        let [search, main, footer] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Fill(1),
            Constraint::Length(1),
        ])
        .areas(frame.area());
        let [names, preview] = if main.width >= 80 {
            Layout::horizontal([Constraint::Percentage(35), Constraint::Fill(1)]).areas(main)
        } else {
            Layout::vertical([Constraint::Percentage(40), Constraint::Fill(1)]).areas(main)
        };

        let search_line = Line::from(vec!["Search: ".bold(), self.query.as_str().into()]);
        frame.set_cursor_position((search.x + search_line.width() as u16, search.y));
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

        let action = if self.picking { "pick" } else { "copy" };
        let hints = format!("Enter {action}  Up/Down move  PgUp/PgDn scroll  Esc quit");
        frame.render_widget(
            if self.status.is_empty() {
                Line::from(hints).dim()
            } else {
                Line::from(self.status.as_str()).yellow()
            },
            footer,
        );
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
    fn press(browser: &mut Browser, keys: &[KeyCode]) -> (Option<Prompt>, String) {
        let mut terminal = Terminal::new(TestBackend::new(80, 12)).unwrap();
        let mut picked = None;
        for key in keys {
            if let ControlFlow::Break(prompt) = browser.handle(Event::Key(KeyEvent::from(*key))) {
                picked = prompt;
            }
            terminal.draw(|frame| browser.draw(frame)).unwrap();
        }
        (picked, terminal.backend().to_string())
    }

    #[test]
    fn typing_filters_and_enter_picks() {
        let mut browser = browser();
        let (picked, _) = press(&mut browser, &[KeyCode::Down, KeyCode::Enter]);
        assert_eq!(picked.unwrap().name, "b");
        let (picked, screen) = press(&mut browser, &[KeyCode::Char('l'), KeyCode::Enter]);
        assert_eq!(picked.unwrap().name, "long");
        assert!(screen.contains("Prompts 1/3"), "{screen}");
        let (picked, _) = press(&mut browser, &[KeyCode::Char('x'), KeyCode::Enter]);
        assert!(picked.is_none());
    }

    #[test]
    fn pasting_a_line_break_searches_without_picking() {
        let mut browser = browser();
        let flow = browser.handle(Event::Paste("long\n".into()));
        assert!(flow.is_continue());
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
        let (picked, _) = press(&mut browser, &[KeyCode::Up, KeyCode::Enter]);
        assert_eq!(picked.unwrap().name, "b");
    }
}
