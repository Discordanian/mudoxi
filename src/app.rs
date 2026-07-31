//! Application state and the main event loop.
//!
//! `App` owns everything the TUI shell needs in Phase 1: the current input
//! line, a scrollback buffer of output lines, input history, and the scroll
//! position. It handles keyboard input and drives redraws; the actual drawing
//! is delegated to [`crate::ui`]. No networking or scripting yet — pressing
//! Enter simply echoes the typed line into the scrollback buffer.

use std::io;
use std::time::Duration;

use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::ui;

/// How long to wait for an input event before re-drawing.
const TICK: Duration = Duration::from_millis(250);

/// The full application state for the TUI shell.
#[derive(Debug, Default)]
pub struct App {
    /// Set once the user asks to quit; ends the event loop.
    should_quit: bool,
    /// The line currently being edited at the input prompt.
    pub(crate) input: String,
    /// Scrollback buffer: every line that has been shown in the output pane.
    pub(crate) output: Vec<String>,
    /// Previously submitted input lines, oldest first, for Up/Down recall.
    history: Vec<String>,
    /// Position within `history` while recalling, or `None` when editing fresh.
    history_cursor: Option<usize>,
    /// Number of lines scrolled up from the bottom of the scrollback buffer.
    pub(crate) scroll_offset: usize,
    /// Height (in lines) of the output viewport, updated on each draw.
    pub(crate) viewport_height: usize,
}

impl App {
    /// Runs the event loop until the user quits.
    ///
    /// # Errors
    ///
    /// Returns any I/O error raised while drawing to or reading from the
    /// terminal.
    pub fn run(&mut self, terminal: &mut DefaultTerminal) -> io::Result<()> {
        while !self.should_quit {
            terminal.draw(|frame| ui::render(self, frame))?;
            self.handle_events()?;
        }
        Ok(())
    }

    fn handle_events(&mut self) -> io::Result<()> {
        if event::poll(TICK)?
            && let Event::Key(key) = event::read()?
        {
            self.handle_key(key);
        }
        Ok(())
    }

    fn handle_key(&mut self, key: KeyEvent) {
        if key.kind != KeyEventKind::Press {
            return;
        }

        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc => self.should_quit = true,
            KeyCode::Char('c') if ctrl => self.should_quit = true,
            KeyCode::Char(c) => self.input.push(c),
            KeyCode::Backspace => {
                self.input.pop();
            }
            KeyCode::Enter => self.submit_input(),
            KeyCode::Up => self.recall_previous(),
            KeyCode::Down => self.recall_next(),
            KeyCode::PageUp => self.scroll_up(),
            KeyCode::PageDown => self.scroll_down(),
            _ => {}
        }
    }

    /// Moves the current input line into the scrollback buffer and history.
    fn submit_input(&mut self) {
        let line = std::mem::take(&mut self.input);
        self.history_cursor = None;
        // Jump back to the newest output whenever the user acts.
        self.scroll_offset = 0;
        if line.is_empty() {
            return;
        }
        self.output.push(format!("> {line}"));
        self.history.push(line);
    }

    /// Recalls the previous history entry (older), moving the cursor up.
    fn recall_previous(&mut self) {
        if self.history.is_empty() {
            return;
        }
        let last = self.history.len().saturating_sub(1);
        let next = self.history_cursor.map_or(last, |i| i.saturating_sub(1));
        if let Some(entry) = self.history.get(next) {
            self.input = entry.clone();
            self.history_cursor = Some(next);
        }
    }

    /// Recalls the next history entry (newer); stepping past the end clears the
    /// input line so the user is back to editing fresh text.
    fn recall_next(&mut self) {
        let Some(current) = self.history_cursor else {
            return;
        };
        let next = current.saturating_add(1);
        if let Some(entry) = self.history.get(next) {
            self.input = entry.clone();
            self.history_cursor = Some(next);
        } else {
            self.input.clear();
            self.history_cursor = None;
        }
    }

    /// Scrolls the output pane one page toward older lines.
    fn scroll_up(&mut self) {
        let page = self.viewport_height.max(1);
        self.scroll_offset = self.scroll_offset.saturating_add(page);
    }

    /// Scrolls the output pane one page toward newer lines.
    fn scroll_down(&mut self) {
        let page = self.viewport_height.max(1);
        self.scroll_offset = self.scroll_offset.saturating_sub(page);
    }
}
