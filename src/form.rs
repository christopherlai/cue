//! The form for writing and editing a prompt.

use anyhow::{Context, Result, bail};
use ratatui::{
    Frame,
    crossterm::event::{self, Event, KeyCode, KeyModifiers},
    layout::{
        Constraint::{Fill, Length},
        Layout,
    },
    style::{Style, Stylize},
    text::Line,
    widgets::{Block, BorderType, Borders, Padding, Paragraph, Wrap},
};
use ratatui_textarea::{CursorMove, TextArea, WrapMode};

use crate::{
    editor,
    prompt::Prompt,
    store::Store,
    style::{self, ACCENT},
    tui::{self, Screen},
};

/// Shows the form until the prompt is saved or the user cancels. Returns the
/// saved prompt and a message that says what was done.
pub fn run(screen: &mut Screen, store: &Store, mut form: Form) -> Result<Option<(Prompt, String)>> {
    loop {
        screen.draw(|frame| form.draw(frame))?;
        match form.handle(event::read()?) {
            None => {}
            Some(Action::Cancel) => return Ok(None),
            Some(Action::Save) => match form.save(store) {
                Ok(message) => return Ok(Some((form.prompt(), message))),
                Err(error) => form.status = format!("{error:#}"),
            },
            Some(Action::OpenEditor) => {
                let old = form.fields[TEXT].lines().join("\n");
                match tui::suspend(screen, || editor::edit(&old)) {
                    Ok(new) if new == old => {}
                    Ok(new) => {
                        form.fields[TEXT].select_all();
                        form.fields[TEXT].insert_str(new);
                    }
                    Err(error) => form.status = format!("{error:#}"),
                }
            }
        }
    }
}

#[derive(Debug, PartialEq)]
enum Action {
    Save,
    OpenEditor,
    Cancel,
}

/// The fields are the name, description and tags, then the text.
const TEXT: usize = 3;

pub struct Form {
    /// The stored prompt being edited, or None for a new one.
    old: Option<Prompt>,
    /// What the form was opened with, or what it stored since.
    initial: Prompt,
    fields: [TextArea<'static>; 4],
    focus: usize,
    /// Asking whether to drop the changes.
    dropping: bool,
    status: String,
}

impl Form {
    /// For a new prompt, starting from what is already known about it.
    pub fn add(prompt: Prompt) -> Self {
        let mut fields = [
            prompt.name.clone(),
            // One written by hand may span lines.
            prompt.description.replace('\n', " "),
            prompt.tags.join(", "),
            prompt.body.clone(),
        ]
        .map(|text| TextArea::new(text.split('\n').map(str::to_owned).collect()));
        for field in &mut fields {
            field.set_cursor_line_style(Style::new());
        }
        for field in &mut fields[..TEXT] {
            field.move_cursor(CursorMove::End);
        }
        fields[TEXT].set_wrap_mode(WrapMode::WordOrGlyph);
        Self {
            old: None,
            focus: if prompt.name.is_empty() { 0 } else { TEXT },
            initial: prompt,
            fields,
            dropping: false,
            status: String::new(),
        }
    }

    pub fn edit(prompt: Prompt) -> Self {
        Self {
            old: Some(prompt.clone()),
            ..Self::add(prompt)
        }
    }

    /// The prompt as it is in the form now.
    fn prompt(&self) -> Prompt {
        let [name, description, tags, body] = self.fields.each_ref().map(|f| f.lines().join("\n"));
        Prompt {
            name: name.trim().to_owned(),
            description: description.trim().to_owned(),
            // A tag can hold a comma, so only split them if they were edited.
            tags: if tags == self.initial.tags.join(", ") {
                self.initial.tags.clone()
            } else {
                let tags = tags.split(',').map(str::trim);
                tags.filter(|t| !t.is_empty()).map(str::to_owned).collect()
            },
            // As when it is read from its file.
            body: body.trim_start_matches('\n').trim_end().to_owned(),
        }
    }

    fn save(&mut self, store: &Store) -> Result<String> {
        let new = self.prompt();
        let Some(old) = &mut self.old else {
            store.create(&new)?;
            return Ok(format!("Added {}", new.name));
        };
        if new == self.initial {
            return Ok(format!("No changes to {}", old.name));
        }
        let renamed = new.name != old.name;
        if !store.get(&old.name).is_ok_and(|stored| stored == *old) {
            let problem = format!("{} was changed or deleted elsewhere", old.name);
            if !renamed {
                bail!("{problem}. To keep your version, save it under another name");
            }
            store.create(&new)?;
            return Ok(format!("Added {}, because {problem}", new.name));
        }
        if renamed {
            store.new_path(&new.name)?;
        }
        let edited = Prompt {
            name: old.name.clone(),
            ..new.clone()
        };
        if edited != *old {
            store.update(&edited)?;
            // Saving again after a failed rename must not take this for
            // someone else's change.
            *old = store.get(&old.name)?;
            self.initial = old.clone();
        }
        if renamed {
            let problem = "your changes are saved, but not the new name";
            store.rename(&old.name, &new.name).context(problem)?;
        }
        Ok(format!("Updated {}", new.name))
    }

    fn handle(&mut self, event: Event) -> Option<Action> {
        let field = &mut self.fields[self.focus];
        let key = match event {
            Event::Key(key) => key,
            Event::Paste(text) => {
                self.dropping = false;
                // Terminals often send line breaks as \r.
                let text = text.replace("\r\n", "\n").replace('\r', "\n");
                field.insert_str(match self.focus {
                    TEXT => text,
                    _ => text.replace('\n', " "),
                });
                return None;
            }
            _ => return None,
        };
        self.status.clear();
        if std::mem::take(&mut self.dropping) {
            let yes = key.code == KeyCode::Char('y') && key.modifiers.is_empty();
            return yes.then_some(Action::Cancel);
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc => return self.cancel(),
            KeyCode::Char('c') if ctrl => return self.cancel(),
            KeyCode::Char('s') if ctrl => return Some(Action::Save),
            KeyCode::Char('o') if ctrl => return Some(Action::OpenEditor),
            KeyCode::Tab => self.focus = (self.focus + 1) % self.fields.len(),
            KeyCode::BackTab => self.focus = self.focus.checked_sub(1).unwrap_or(TEXT),
            KeyCode::Enter if self.focus != TEXT => self.focus += 1,
            // Shift+Enter in some terminals. The text area would delete the
            // line up to the cursor.
            KeyCode::Char('j') if ctrl && self.focus != TEXT => self.focus += 1,
            KeyCode::Char('j') if ctrl => field.insert_newline(),
            _ => {
                field.input(key);
            }
        }
        None
    }

    fn cancel(&mut self) -> Option<Action> {
        self.dropping = self.prompt() != self.initial;
        (!self.dropping).then_some(Action::Cancel)
    }

    fn draw(&mut self, frame: &mut Frame) {
        let page = style::page(frame.area());
        let bottom = if self.dropping {
            let mut line = style::keys(&[("y", "drop them"), ("any other key", "go on")]);
            let question = " Drop your changes? ".bold().reversed();
            line.spans.splice(0..0, [question, "  ".into()]);
            line.into()
        } else if !self.status.is_empty() {
            style::message(&self.status, false)
        } else {
            let open = match page.width {
                ..62 => "editor",
                _ => "open in editor",
            };
            style::keys(&[
                ("tab", "next"),
                ("^S", "save"),
                ("^O", open),
                ("esc", "cancel"),
            ])
            .into()
        };
        let bottom = Paragraph::new(bottom).wrap(Wrap { trim: false });
        let space = u16::from(page.height >= 20);
        let [title, fields, main, footer] = Layout::vertical([
            Length(1 + space),
            Length(3 + space),
            Fill(1),
            Length(bottom.line_count(page.width) as u16),
        ])
        .areas(page);
        frame.render_widget(bottom, footer);

        let heading = match &self.old {
            Some(old) => format!("Edit {}", old.name),
            None => "New prompt".to_owned(),
        };
        frame.render_widget(heading.fg(ACCENT).bold(), title);

        let mut lines = Block::new()
            .borders(Borders::TOP | Borders::BOTTOM)
            .border_style(Style::new().dim())
            .padding(Padding::vertical(space));
        let text = lines.inner(main);
        let [name, description, tags] = Layout::vertical([Length(1); 3]).areas(fields);
        let rows = [
            ("Name", "lowercase letters, digits, - and _", name),
            ("Description", "what it is for", description),
            ("Tags", "separated by commas", tags),
            ("", "the prompt itself", text),
        ];
        for (index, (label, hint, row)) in rows.into_iter().enumerate() {
            let field = &mut self.fields[index];
            let active = index == self.focus;
            let width = if index == TEXT { 0 } else { 14 };
            let [left, middle, right] =
                Layout::horizontal([Length(2), Length(width), Fill(1)]).areas(row);
            if active {
                let bar = Block::new()
                    .borders(Borders::LEFT)
                    .border_type(BorderType::QuadrantOutside)
                    .border_style(ACCENT);
                frame.render_widget(bar, left);
                frame.render_widget(label.fg(ACCENT).bold(), middle);
                field.set_cursor_style(Style::new().reversed());
            } else {
                frame.render_widget(label.dim(), middle);
                field.set_cursor_style(Style::new());
            }
            if active || index == TEXT {
                frame.render_widget(&*field, right);
            } else {
                // The field itself would show the end of a long line.
                let line = Line::from(field.lines()[0].as_str());
                let cut = line.width() > right.width as usize;
                let [start, end] = Layout::horizontal([Fill(1), Length(cut.into())]).areas(right);
                frame.render_widget(line, start);
                frame.render_widget(Line::from("…"), end);
            }
            if field.is_empty() {
                // Not the field's own hint, which starts after the cursor.
                frame.render_widget(hint.dim(), right);
            }
        }

        // Known only once the text is drawn. Rows past the end give the last one.
        let field = &self.fields[TEXT];
        let top = field.scroll_offset().0 as usize;
        let end = top + text.height as usize;
        if top > 0 {
            lines = lines.title_top(Line::from(" ↑ more").right_aligned().dim());
        }
        if field.screen_to_data(end, 0) != field.screen_to_data(end.max(1) - 1, 0) {
            lines = lines.title_bottom(Line::from(" ↓ more").right_aligned().dim());
        }
        frame.render_widget(lines, main);
        style::respect_no_color(frame);
    }
}

#[cfg(test)]
mod tests {
    use ratatui::crossterm::event::KeyEvent;

    use super::*;

    fn press(form: &mut Form, code: KeyCode) -> Option<Action> {
        form.handle(Event::Key(KeyEvent::from(code)))
    }

    #[test]
    fn pasted_text_is_kept_as_it_is() {
        let mut form = Form::add(Prompt::parse("", "").unwrap());
        assert_eq!(form.handle(Event::Paste("code\rreview\n".into())), None);
        assert_eq!(form.focus, 0);
        press(&mut form, KeyCode::BackTab);
        let text = "\tif é {\r\r    日本\r\n}";
        assert_eq!(form.handle(Event::Paste(text.into())), None);
        let prompt = form.prompt();
        assert_eq!(prompt.name, "code review");
        assert_eq!(prompt.body, "\tif é {\n\n    日本\n}");
    }

    #[test]
    fn esc_asks_before_dropping_changes() {
        let mut form = Form::edit(Prompt::parse("a", "text").unwrap());
        assert_eq!(press(&mut form, KeyCode::Esc), Some(Action::Cancel));
        press(&mut form, KeyCode::Char('x'));
        for key in [KeyCode::Esc, KeyCode::Char('n'), KeyCode::Esc] {
            assert_eq!(press(&mut form, key), None);
        }
        assert_eq!(form.prompt().body, "xtext");
        assert_eq!(press(&mut form, KeyCode::Char('y')), Some(Action::Cancel));
    }

    #[test]
    fn saving_changes_only_what_was_edited() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store {
            dir: dir.path().into(),
        };
        let mut old = Prompt::parse("a", "text").unwrap();
        old.tags = vec!["x,y".into()];
        store.create(&old).unwrap();
        store
            .create(&Prompt::parse("a2", "taken").unwrap())
            .unwrap();

        let mut form = Form::edit(old.clone());
        for key in [KeyCode::Char('z'), KeyCode::Tab, KeyCode::Char('2')] {
            press(&mut form, key);
        }
        assert!(form.save(&store).is_err());
        assert_eq!(store.get("a").unwrap(), old);
        press(&mut form, KeyCode::Backspace);
        form.save(&store).unwrap();
        old.body = "ztext".into();
        assert_eq!(store.get("a").unwrap(), old);
    }
}
