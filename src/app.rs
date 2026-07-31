//! Application state and the main event loop.
//!
//! `App` owns the TUI shell state — input line, scrollback, history, scroll
//! position — handles keys, and drives redraws. Drawing lives in [`crate::ui`];
//! network I/O arrives over a channel from [`crate::net`].

use std::io;
use std::time::Duration;

use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use crate::ansi::{Ansi, Segment};
use crate::net::{self, Connection, NetUpdate};
use crate::ui;

/// Input poll timeout; kept short so network output is drained and shown promptly.
const TICK: Duration = Duration::from_millis(50);

#[derive(Debug)]
pub struct App {
    should_quit: bool,
    pub(crate) input: String,
    /// Every output line, pre-split into styled segments.
    pub(crate) output: Vec<Vec<Segment>>,
    history: Vec<String>,
    /// Position within `history` while recalling, or `None` when editing fresh.
    history_cursor: Option<usize>,
    /// Lines scrolled up from the bottom of the scrollback.
    pub(crate) scroll_offset: usize,
    /// Output viewport height, updated each draw; used to size a page.
    pub(crate) viewport_height: usize,
    net_rx: UnboundedReceiver<NetUpdate>,
    /// The active session, or `None` when running offline.
    connection: Option<Connection>,
    ansi: Ansi,
}

impl App {
    /// Builds the app, connecting to `addr` in the background if given, else
    /// running offline. Must be called within a `tokio` runtime context.
    #[must_use]
    pub fn new(addr: Option<String>) -> Self {
        let (net_tx, net_rx) = unbounded_channel();
        let (connection, banner) = addr.map_or_else(
            || {
                (
                    None,
                    "mudoxi — offline (pass host:port to connect)".to_owned(),
                )
            },
            |addr| (Some(net::connect(addr, net_tx)), "connecting…".to_owned()),
        );
        Self {
            should_quit: false,
            input: String::new(),
            output: vec![vec![Segment::plain(format!("*** {banner}"))]],
            history: Vec::new(),
            history_cursor: None,
            scroll_offset: 0,
            viewport_height: 0,
            net_rx,
            connection,
            ansi: Ansi::default(),
        }
    }

    /// Runs the event loop until the user quits.
    ///
    /// # Errors
    ///
    /// Returns any I/O error raised while drawing to or reading from the
    /// terminal.
    pub fn run(&mut self, terminal: &mut DefaultTerminal) -> io::Result<()> {
        while !self.should_quit {
            self.drain_network();
            terminal.draw(|frame| ui::render(self, frame))?;
            self.handle_events()?;
        }
        Ok(())
    }

    fn drain_network(&mut self) {
        while let Ok(update) = self.net_rx.try_recv() {
            match update {
                NetUpdate::Line(line) => {
                    let segments = self.ansi.parse(&line);
                    self.output.push(segments);
                }
                NetUpdate::Status(status) => self
                    .output
                    .push(vec![Segment::plain(format!("*** {status}"))]),
            }
        }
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

    fn submit_input(&mut self) {
        let line = std::mem::take(&mut self.input);
        self.history_cursor = None;
        // Jump back to the newest output whenever the user acts.
        self.scroll_offset = 0;
        if line.is_empty() {
            return;
        }
        self.output.push(vec![Segment::plain(format!("> {line}"))]);
        if let Some(connection) = &self.connection {
            connection.send(&line);
        }
        self.history.push(line);
    }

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

    /// Stepping past the newest entry clears the input, back to fresh editing.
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

    fn scroll_up(&mut self) {
        let page = self.viewport_height.max(1);
        self.scroll_offset = self.scroll_offset.saturating_add(page);
    }

    fn scroll_down(&mut self) {
        let page = self.viewport_height.max(1);
        self.scroll_offset = self.scroll_offset.saturating_sub(page);
    }
}
