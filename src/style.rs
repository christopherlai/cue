//! The look shared by the browser and the form. It only uses the terminal's
//! own colors, so it fits light and dark themes.

use std::env;

use ratatui::{
    Frame,
    layout::{Margin, Rect},
    style::{Color, Stylize},
    text::{Line, Span, Text},
};

/// Marks what is selected or active.
pub const ACCENT: Color = Color::Cyan;

/// The screen without its outer space, which small windows do without.
pub fn page(area: Rect) -> Rect {
    if area.width < 60 || area.height < 16 {
        return area;
    }
    area.inner(Margin::new(2, 1))
}

/// Keys drawn as small caps, each followed by what it does.
pub fn keys(hints: &[(&str, &'static str)]) -> Line<'static> {
    let spans = hints.iter().flat_map(|(key, label)| {
        [
            // Wrapping would drop normal spaces at the start of a row.
            Span::from(format!("\u{a0}{key}\u{a0}"))
                .bold()
                .on_dark_gray(),
            Span::from(format!(" {label}   ")).dim(),
        ]
    });
    Line::from_iter(spans)
}

/// Says that something worked, or what went wrong.
pub fn message(text: &str, worked: bool) -> Text<'static> {
    if worked {
        Text::from(format!("✓ {text}")).green()
    } else {
        Text::from(format!("✗ {text}")).red()
    }
}

/// Leaves the colors out if the user set `NO_COLOR`. Crossterm does that too,
/// but in a way that also turns off bold and dim. Call this last.
pub fn respect_no_color(frame: &mut Frame) {
    if env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty()) {
        for cell in &mut frame.buffer_mut().content {
            cell.fg = Color::Reset;
            cell.bg = Color::Reset;
        }
    }
}
