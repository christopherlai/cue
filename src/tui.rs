//! The full-screen prompt browser. It draws on stderr, so the output of
//! `$(cue select)` is only the chosen prompt.

use std::io::{self, IsTerminal, Stderr};

use anyhow::{Result, anyhow, bail};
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
    layout::{
        Constraint::{Fill, Length, Percentage},
        Layout,
    },
    style::{Style, Stylize},
    text::{Line, Span},
    widgets::{
        Block, BorderType, Borders, Clear, List, ListItem, ListState, Padding, Paragraph,
        Scrollbar, ScrollbarOrientation, ScrollbarState, Wrap,
    },
};

use crate::{
    clipboard,
    form::{self, Form},
    prompt::Prompt,
    store::{Listing, Store},
    style,
};

/// Runs until the user leaves. Enter returns the prompt when `selecting` and
/// copies it otherwise.
pub fn browse(
    screen: &mut Screen,
    store: &Store,
    query: String,
    selecting: bool,
) -> Result<Option<Prompt>> {
    let mut browser = Browser::new(store.list()?, query, selecting);
    loop {
        screen.draw(|frame| browser.draw(frame))?;
        let Some(action) = browser.handle(event::read()?) else {
            continue;
        };
        let mut select = browser.selected().map(|prompt| prompt.name.clone());
        let result = match action {
            Action::Quit => return Ok(None),
            Action::Refresh => std::mem::replace(&mut browser.status, Ok(String::new())),
            // Read again, as the file may have changed since it was listed.
            Action::Choose(name) => match store.get(&name) {
                Ok(prompt) if selecting => return Ok(Some(prompt)),
                Ok(prompt) => clipboard::copy(&prompt.body).map(|()| format!("Copied {name}")),
                Err(error) => Err(error),
            },
            Action::Write(name) => {
                let form = match &name {
                    Some(name) => store.get(name).map(Form::edit),
                    None => Prompt::parse("", "").map(Form::add),
                };
                form.and_then(|form| form::run(screen, store, form))
                    .map(|saved| {
                        let Some((prompt, message)) = saved else {
                            return String::new();
                        };
                        if name.as_ref() != Some(&prompt.name) || !prompt.matches(&browser.query) {
                            browser.query.clear();
                        }
                        select = Some(prompt.name);
                        message
                    })
            }
            Action::Delete(name) => store.delete(&name).map(|()| format!("Deleted {name}")),
        };
        browser.status = result;
        browser.prompts = store.list()?.prompts;
        browser.select(select);
    }
}

/// Runs `show` on a full screen.
pub fn with_screen<T>(show: impl FnOnce(&mut Screen) -> Result<T>) -> Result<T> {
    // Not stdout, which `$(cue select)` captures.
    if !io::stdin().is_terminal() || !io::stderr().is_terminal() {
        bail!("this needs a terminal for stdin and stderr");
    }
    let _restore = RestoreTerminal;
    enter_screen()?;
    show(&mut Terminal::new(CrosstermBackend::new(io::stderr()))?)
}

/// Gives the terminal to another program and takes it back afterwards.
pub fn suspend<T>(screen: &mut Screen, program: impl FnOnce() -> Result<T>) -> Result<T> {
    screen.show_cursor()?;
    drop(RestoreTerminal);
    let result = program();
    enter_screen()?;
    // Not clear(), which fails if the terminal is slow to report its cursor.
    *screen = Terminal::new(CrosstermBackend::new(io::stderr()))?;
    result
}

pub type Screen = Terminal<CrosstermBackend<Stderr>>;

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
    /// Opens the form, for a new prompt if there is no name.
    Write(Option<String>),
    Delete(String),
}

struct Browser {
    prompts: Vec<Prompt>,
    query: String,
    /// The prompt to delete and the answer typed so far.
    deleting: Option<(String, String)>,
    selecting: bool,
    list: ListState,
    scroll: u16,
    /// Says how the last action went. Empty when there is nothing to say.
    status: Result<String>,
}

impl Browser {
    fn new(listing: Listing, query: String, selecting: bool) -> Self {
        let status = match listing.problems.len() {
            0 => Ok(String::new()),
            n => Err(anyhow!("Skipped {n} unreadable file(s), see `cue list`")),
        };
        Self {
            prompts: listing.prompts,
            query,
            deleting: None,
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
        self.status = Ok(String::new());
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let idle = self.deleting.is_none();
        let manage = ctrl && idle && !self.selecting;
        let selected = self.selected().map(|prompt| prompt.name.clone());
        match key.code {
            KeyCode::Char('c') if ctrl => return Some(Action::Quit),
            KeyCode::Esc if idle => return Some(Action::Quit),
            KeyCode::Esc => self.deleting = None,
            KeyCode::Enter => {
                return match self.deleting.take() {
                    None => selected.map(Action::Choose),
                    Some((name, answer)) => {
                        matches!(answer.as_str(), "y" | "Y" | "yes").then_some(Action::Delete(name))
                    }
                };
            }
            KeyCode::Char('n') if manage => return Some(Action::Write(None)),
            KeyCode::Char('e') if manage => return selected.map(|name| Action::Write(Some(name))),
            KeyCode::Char('d') if manage => {
                self.deleting = selected.map(|name| (name, String::new()));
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
        if let Some((_, answer)) = &mut self.deleting {
            change(answer);
        } else {
            change(&mut self.query);
            self.list.select_first();
            self.scroll = 0;
        }
    }

    fn draw(&mut self, frame: &mut Frame) {
        let area = frame.area();
        let page = style::page(area);
        // Small windows do without the empty lines, and very short ones also
        // without the title and the line above the keys.
        let gap = u16::from(page != area);
        let tall = u16::from(page.height >= 10);
        let wide = area.width >= 80;
        let line = Style::new().dim();

        let prompts = self.prompts.iter();
        let found: Vec<_> = prompts.filter(|p| p.matches(&self.query)).collect();
        // A selection that ran off the end goes back to the last prompt.
        let selected = self.list.selected().unwrap_or(0);
        let selected = found.len().checked_sub(1).map(|last| selected.min(last));
        self.list.select(selected);

        let position = format!("{}/{}", selected.map_or(0, |index| index + 1), found.len());
        let bottom_width = page.width.saturating_sub(position.len() as u16 + 2);
        let bottom = match &self.status {
            Ok(message) if !message.is_empty() => style::message(message, true),
            Err(error) => style::message(&format!("{error:#}"), false),
            _ if self.selecting => style::keys(&[
                ("↵", "select"),
                ("↑↓", "move"),
                ("pgup/pgdn", "scroll"),
                ("esc", "quit"),
            ])
            .into(),
            _ => style::keys(&[
                ("↵", "copy"),
                ("^N", "new"),
                ("^E", "edit"),
                ("^D", "delete"),
                ("esc", "quit"),
            ])
            .into(),
        };
        // Wrapped, because errors can be long.
        let bottom = Paragraph::new(bottom).wrap(Wrap { trim: false });
        let mut rows = bottom.line_count(bottom_width) as u16;
        // Only an error may push the list away.
        if self.status.is_ok() {
            rows = rows.min(1 + tall);
        }
        let [title, _, search, _, main, rule, mut footer] = Layout::vertical([
            Length(tall),
            Length(gap),
            Length(1),
            Length(if wide { gap * 2 } else { gap }),
            Fill(1),
            Length(tall),
            Length(rows),
        ])
        .areas(page);

        let mut total = match self.prompts.len() {
            1 => "1 prompt".to_owned(),
            n => format!("{n} prompts"),
        };
        if !self.query.is_empty() {
            total = format!("{} of {total}", found.len());
        }
        frame.render_widget("cue".bold().fg(style::ACCENT), title);
        frame.render_widget(Line::from(total.dim()).right_aligned(), title);

        let mut search_line = Line::from(vec!["❯ ".bold().fg(style::ACCENT), (&self.query).into()]);
        frame.set_cursor_position((search.x + search_line.width() as u16, search.y));
        if self.query.is_empty() {
            search_line.push_span("Search names, descriptions and tags".dim());
        }
        frame.render_widget(search_line, search);

        frame.render_widget(Block::new().borders(Borders::TOP).border_style(line), rule);
        frame.render_widget(Line::from(position.dim()).right_aligned(), footer);
        footer.width = bottom_width;
        frame.render_widget(bottom, footer);

        if let Some(selected) = selected {
            let split = [Percentage(40), Fill(1)];
            let [mut names, preview] = if wide {
                Layout::horizontal(split).spacing(2).areas(main)
            } else {
                Layout::vertical(split).areas(main)
            };
            // The bar goes in the outer space, so that names line up with the title.
            names.x = 0;
            names.width += page.x;
            let width = usize::from(names.width).saturating_sub(2);
            let height = if gap == 1 && wide { 3 } else { 2 }.min(names.height.into());
            let query = self.query.to_lowercase();
            let items = found.iter().enumerate().map(|(index, prompt)| {
                // Too far from the selection to be on the screen.
                if index.abs_diff(selected) > names.height.into() {
                    return ListItem::new(vec![Line::default(); height]);
                }
                let mut bar = Span::raw("  ");
                let mut name_style = Style::new().bold();
                if index == selected {
                    bar = "▌ ".fg(style::ACCENT);
                    name_style = name_style.fg(style::ACCENT);
                }
                let name = highlight(&prompt.name, width, &query, name_style);
                let room = width - name.width();
                let tags = highlight(&hashtags(prompt), room.saturating_sub(2), &query, line);
                let space = " ".repeat(room - tags.width());
                let mut first = Line::from(bar.clone());
                first.extend(name);
                first.push_span(space);
                first.extend(tags);
                let mut second = Line::from(bar);
                second.extend(highlight(&prompt.description, width, &query, line));
                // An invisible character at the end needs a space after it.
                second.push_span(" ");
                let mut lines = vec![first, second, Line::default()];
                lines.truncate(height);
                ListItem::new(lines)
            });
            frame.render_stateful_widget(List::new(items), names, &mut self.list);

            let prompt = found[selected];
            let mut lines = vec![Line::from(prompt.name.as_str()).bold()];
            if !prompt.description.is_empty() {
                lines.push(prompt.description.as_str().dim().into());
            }
            if !prompt.tags.is_empty() {
                lines.push(hashtags(prompt).fg(style::ACCENT).into());
            }
            lines.push(Line::default());
            // Ratatui drops tab characters.
            let body = prompt.body.replace('\t', "    ");
            lines.extend(markdown(&body));

            let block = if wide {
                Block::new()
                    .borders(Borders::LEFT)
                    .padding(Padding::left(2))
            } else {
                Block::new().borders(Borders::TOP)
            };
            let inner = block.inner(preview);
            frame.render_widget(block.border_style(line), preview);
            // Leaves room for the scroll bar.
            let [text_area, _] = Layout::horizontal([Fill(1), Length(2)]).areas(inner);
            let text = Paragraph::new(lines).wrap(Wrap { trim: false });
            // Ratatui can't scroll further than a u16.
            let rows = text.line_count(text_area.width).min(u16::MAX.into()) as u16;
            let hidden = rows.saturating_sub(text_area.height);
            self.scroll = self.scroll.min(hidden);
            frame.render_widget(text.scroll((self.scroll, 0)), text_area);
            if hidden > 0 {
                let bar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
                    .begin_symbol(None)
                    .end_symbol(None)
                    .track_symbol(None)
                    .thumb_symbol("┃")
                    .style(line);
                let mut state = ScrollbarState::new(usize::from(hidden) + 1)
                    .position(self.scroll.into())
                    .viewport_content_length(inner.height.into());
                frame.render_stateful_widget(bar, inner, &mut state);
            }
        } else {
            let (problem, hint) = if !self.prompts.is_empty() {
                ("No matches", "Press Ctrl+U to clear the search.")
            } else if self.selecting {
                ("No prompts yet", "Add one with `cue add <name>`.")
            } else {
                ("No prompts yet", "Press Ctrl+N to add one.")
            };
            let text = vec![Line::from(problem.bold()), hint.dim().into()];
            frame.render_widget(Paragraph::new(text).wrap(Wrap { trim: true }), main);
        }

        if let Some((name, answer)) = &self.deleting {
            let question = Line::from(format!("Delete {name}?")).bold();
            let ask = Line::from(format!("Type y and press Enter: {answer}"));
            let ask_width = ask.width() as u16;
            let width = (question.width() as u16 + 6).max(46).min(area.width);
            let text = Paragraph::new(vec![
                question,
                "This can't be undone.".dim().into(),
                Line::default(),
                ask,
            ])
            .wrap(Wrap { trim: false });
            let height = text.line_count(width.saturating_sub(6)) as u16 + 2;
            let popup = area.centered(Length(width), Length(height));
            let block = Block::bordered()
                .border_type(BorderType::Rounded)
                .padding(Padding::horizontal(2));
            let inner = block.inner(popup);
            frame.render_widget(Clear, popup);
            frame.render_widget(text.block(block), popup);
            frame.set_cursor_position((inner.x + ask_width, inner.bottom() - 1));
        }

        style::respect_no_color(frame);
    }
}

fn hashtags(prompt: &Prompt) -> String {
    let tags: Vec<_> = prompt.tags.iter().map(|tag| format!("#{tag}")).collect();
    tags.join(" ")
}

/// Shortens text that is wider than `width`, ending it with `…`, and marks
/// where a word of `query` matches. The query must be in lower case.
fn highlight(text: &str, width: usize, query: &str, style: Style) -> Line<'static> {
    // Ratatui drops control characters, which would shift the marks.
    let text = Span::raw(text.replace(char::is_control, " "));
    // Positions are counted here, as some letters change length in lower case.
    let lower = text.content.to_lowercase();
    let (mut at, mut end) = (0, 0);
    let mut line = Line::default();
    // Whole graphemes, as an accent or emoji must not be split.
    for letter in text.styled_graphemes(style) {
        for word in query.split_whitespace() {
            if lower[at..].starts_with(word) {
                end = end.max(at + word.len());
            }
        }
        // Ratatui draws these marks one column wide, but counts them as none.
        let extra = " ".repeat(letter.symbol.matches(['ﾞ', 'ﾟ']).count());
        let mut span = Span::styled(letter.symbol.to_owned() + &extra, style);
        if at < end {
            span = span.fg(style::ACCENT).underlined().not_dim();
        }
        line.push_span(span);
        at += letter.symbol.to_lowercase().len();
        if line.width() > width {
            while line.width() >= width.max(1) {
                line.spans.pop();
            }
            if width > 0 {
                line.push_span(Span::styled("…", style));
            }
            break;
        }
    }
    line
}

/// Colors headings, code, list marks and quotes. The text itself stays as it is.
fn markdown(body: &str) -> impl Iterator<Item = Line<'_>> {
    // How many backticks opened the current code block, 0 outside of one.
    let mut fence = 0;
    body.lines().map(move |line| {
        let text = line.trim_start();
        let number = text.trim_start_matches(|c: char| c.is_ascii_digit());
        let after = text
            .strip_prefix(['-', '*', '+'])
            .or(number.strip_prefix('.'));
        let mut rest = after.filter(|rest| rest.starts_with(' ')).unwrap_or(line);
        // A code block can start on the line of a list item.
        let code = rest.trim_start();
        let after = code.trim_start_matches('`');
        let ticks = code.len() - after.len();
        if ticks >= fence.max(3) && !after.contains('`') {
            fence = if fence > 0 { 0 } else { ticks };
            return line.dim().into();
        }
        if fence > 0 {
            return line.fg(style::ACCENT).into();
        }
        if text.starts_with('>') {
            return line.dim().into();
        }
        let after = line.trim_start_matches('#');
        if (1..=6).contains(&(line.len() - after.len())) && after.starts_with(' ') {
            return line.bold().into();
        }
        let mut spans = vec![line[..line.len() - rest.len()].dim()];
        while let Some(start) = rest.find('`')
            && let Some(len) = rest[start + 1..].find('`')
        {
            let (code, after) = rest.split_at(start + len + 2);
            spans.extend([code[..start].into(), code[start..].fg(style::ACCENT)]);
            rest = after;
        }
        spans.push(rest.into());
        spans.into()
    })
}

#[cfg(test)]
mod tests {
    use ratatui::{backend::TestBackend, crossterm::event::KeyEvent, style::Modifier};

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
        assert!(screen.contains("1 of 3 prompts"), "{screen}");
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

        // More rows than fit in a u16.
        browser.prompts[1].body = "x\n".repeat(66_000);
        browser.scroll = 60_000;
        press(&mut browser, &[KeyCode::PageDown]);
        assert_eq!(browser.scroll, 60_010);
    }

    #[test]
    fn deleting_asks_first() {
        let mut browser = browser();
        browser.selecting = false;
        for (answer, expected) in [('n', None), ('y', Some(Action::Delete("a".into())))] {
            assert_eq!(ctrl(&mut browser, 'd'), None);
            let (action, _) = press(&mut browser, &[KeyCode::Char(answer), KeyCode::Enter]);
            assert_eq!(action, expected);
        }
    }

    #[test]
    fn highlights_whole_letters() {
        let marked = |text, width, query| {
            let spans = highlight(text, width, query, Style::new()).spans;
            let hits = spans.iter().filter(|span| span.style != Style::new());
            hits.map(|span| &*span.content).collect::<String>()
        };
        assert_eq!(marked("İİ Review", 20, "re review"), "Review");
        assert_eq!(marked("日本 cafe\u{301}s", 20, "cafe"), "cafe\u{301}");
        assert_eq!(marked("a review", 6, "review"), "rev");
    }

    #[test]
    fn markdown_only_changes_colors() {
        let body = "# a\n  1. b `c` `\n````md\n# d\n```\n````\n> e";
        let lines: Vec<_> = markdown(body).collect();
        let text: Vec<_> = lines.iter().map(Line::to_string).collect();
        assert_eq!(text.join("\n"), body);
        assert_eq!(lines[0], "# a".bold().into());
        assert_eq!(lines[1].spans[2], "`c`".fg(style::ACCENT));
        assert_eq!(lines[3], "# d".fg(style::ACCENT).into());
        assert_eq!(lines[4], "```".fg(style::ACCENT).into());
        assert_eq!(lines[6], "> e".dim().into());
    }

    #[test]
    fn draws_marks_and_colors() {
        let mut browser = browser();
        let text = "+++\ndescription = 'ﾊﾟｿｺﾝ review'\n+++\n- ```\n  # a\n  ```\n# Title";
        browser.prompts = vec![Prompt::parse("a", text).unwrap(); 50];
        browser.query = "REVIEW".into();
        let (_, screen) = press(&mut browser, &[KeyCode::Down; 30]);
        // Four prompts fit in the list, and the preview shows one of them.
        assert_eq!(screen.matches("ﾊﾟｿｺﾝ review").count(), 5, "{screen}");
        let mut terminal = Terminal::new(TestBackend::new(80, 12)).unwrap();
        let cells = &terminal
            .draw(|frame| browser.draw(frame))
            .unwrap()
            .buffer
            .content;
        let marked = cells
            .iter()
            .filter(|cell| cell.modifier == Modifier::UNDERLINED);
        assert_eq!(marked.count(), 4 * "review".len());
        let title = cells.iter().find(|cell| cell.symbol() == "T").unwrap();
        assert_eq!(title.modifier, Modifier::BOLD);
    }

    #[test]
    fn selecting_changes_nothing() {
        let mut browser = browser();
        for key in ['n', 'e', 'd'] {
            assert_eq!(ctrl(&mut browser, key), None);
            assert!(browser.deleting.is_none());
        }
    }
}
