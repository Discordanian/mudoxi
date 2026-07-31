//! Rendering for the TUI shell.
//!
//! This module is deliberately thin: it reads state from [`crate::app::App`]
//! and paints it. The only state it writes back is the output viewport height,
//! which the event loop needs to size a page for scrollback, and a clamp of the
//! scroll offset once the real viewport size is known.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};

use crate::app::App;

/// The input prompt shown to the left of the editable input line.
const PROMPT: &str = "> ";

/// Draws the whole UI for one frame.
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

/// Renders the scrollback buffer, clamping the scroll offset and recording the
/// viewport height on `app` for the event loop's paging logic.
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
        .map(|line| Line::from(line.clone()))
        .collect();

    frame.render_widget(Paragraph::new(lines).block(block), area);
}

/// Renders the editable input line and places the terminal cursor at the end
/// of the typed text.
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
