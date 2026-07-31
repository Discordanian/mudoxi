//! Rendering for the TUI shell.
//!
//! Deliberately thin: reads state from [`crate::app::App`] and paints it. The
//! only writes back are the output viewport height (so the event loop can size a
//! page) and a clamp of the scroll offset once the viewport size is known.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};

use crate::ansi::{self, Segment};
use crate::app::App;

const PROMPT: &str = "> ";

pub fn render(app: &mut App, frame: &mut Frame) {
    let [title, body, input, status] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(frame.area());

    frame.render_widget(Line::from(" mudoxi ".bold().on_blue()).centered(), title);

    render_output(app, frame, body);
    render_input(app, frame, input);
    render_status(app, frame, status);
}

/// Clamps the scroll offset and records the viewport height on `app`, which the
/// event loop needs for paging.
fn render_output(app: &mut App, frame: &mut Frame, area: Rect) {
    let block = Block::default().borders(Borders::ALL).title(" output ");
    let inner = block.inner(area);
    let height = usize::from(inner.height);
    app.viewport_height = height;

    let total = app.output.len();
    let max_scroll = total.saturating_sub(height);
    app.scroll_offset = app.scroll_offset.min(max_scroll);

    // Show a window of `height` lines ending `scroll_offset` lines above the
    // most recent line.
    let start = total
        .saturating_sub(app.scroll_offset)
        .saturating_sub(height);
    let lines: Vec<Line> = app
        .output
        .iter()
        .skip(start)
        .take(height)
        .map(|segments| to_line(segments))
        .collect();

    frame.render_widget(Paragraph::new(lines).block(block), area);
}

/// Also places the terminal cursor at the end of the typed text.
fn render_input(app: &App, frame: &mut Frame, area: Rect) {
    let line = Line::from(vec![
        Span::styled(PROMPT, Style::new().dim()),
        Span::raw(app.input.as_str()),
    ]);
    frame.render_widget(Paragraph::new(line), area);

    let prompt_width = u16::try_from(PROMPT.chars().count()).unwrap_or(u16::MAX);
    let typed_width = u16::try_from(app.input.chars().count()).unwrap_or(u16::MAX);
    let cursor_x = area
        .x
        .saturating_add(prompt_width)
        .saturating_add(typed_width);
    frame.set_cursor_position((cursor_x, area.y));
}

fn to_line(segments: &[Segment]) -> Line<'static> {
    let spans: Vec<Span<'static>> = segments
        .iter()
        .map(|segment| Span::styled(segment.text.clone(), to_style(segment.style)))
        .collect();
    Line::from(spans)
}

/// Converts a neutral [`ansi::Style`] into a `ratatui` [`Style`].
fn to_style(style: ansi::Style) -> Style {
    let mut result = Style::default();
    if let Some(color) = style.fg {
        result = result.fg(to_color(color));
    }
    if let Some(color) = style.bg {
        result = result.bg(to_color(color));
    }
    if style.bold {
        result = result.add_modifier(Modifier::BOLD);
    }
    if style.dim {
        result = result.add_modifier(Modifier::DIM);
    }
    if style.italic {
        result = result.add_modifier(Modifier::ITALIC);
    }
    if style.underline {
        result = result.add_modifier(Modifier::UNDERLINED);
    }
    if style.reverse {
        result = result.add_modifier(Modifier::REVERSED);
    }
    result
}

/// Maps a neutral [`ansi::Color`] to a `ratatui` [`Color`].
const fn to_color(color: ansi::Color) -> Color {
    match color {
        ansi::Color::Black => Color::Black,
        ansi::Color::Red => Color::Red,
        ansi::Color::Green => Color::Green,
        ansi::Color::Yellow => Color::Yellow,
        ansi::Color::Blue => Color::Blue,
        ansi::Color::Magenta => Color::Magenta,
        ansi::Color::Cyan => Color::Cyan,
        ansi::Color::Gray => Color::Gray,
        ansi::Color::DarkGray => Color::DarkGray,
        ansi::Color::LightRed => Color::LightRed,
        ansi::Color::LightGreen => Color::LightGreen,
        ansi::Color::LightYellow => Color::LightYellow,
        ansi::Color::LightBlue => Color::LightBlue,
        ansi::Color::LightMagenta => Color::LightMagenta,
        ansi::Color::LightCyan => Color::LightCyan,
        ansi::Color::White => Color::White,
        ansi::Color::Indexed(index) => Color::Indexed(index),
        ansi::Color::Rgb(r, g, b) => Color::Rgb(r, g, b),
    }
}

/// Renders the status line: scroll state on the left, key hints on the right.
fn render_status(app: &App, frame: &mut Frame, area: Rect) {
    let scroll = if app.scroll_offset == 0 {
        " bottom ".to_owned()
    } else {
        format!(" scrolled +{} ", app.scroll_offset)
    };

    let [left, right] =
        Layout::horizontal([Constraint::Min(1), Constraint::Length(40)]).areas(area);

    frame.render_widget(Line::from(scroll.on_dark_gray()), left);

    let hint = Line::from(vec![
        Span::styled("PgUp/PgDn", Style::new().bold().yellow()),
        Span::raw(" scroll  "),
        Span::styled("Esc", Style::new().bold().yellow()),
        Span::raw(" quit "),
    ])
    .right_aligned();
    frame.render_widget(hint, right);
}
