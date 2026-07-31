//! mudoxi — a MUD client rewrite of MudMaster as a Rust TUI.
//!
//! Phase 0: a minimal runnable skeleton. It sets up the terminal (alternate
//! screen + raw mode via `ratatui::init`), draws a placeholder frame, and quits
//! on `q`, `Esc`, or `Ctrl-C`. Real UI/engine/net modules arrive in later phases.

use std::io;
use std::time::Duration;

use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::{Constraint, Layout};
use ratatui::style::{Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};
use ratatui::{DefaultTerminal, Frame};

/// How long to wait for an input event before re-drawing.
const TICK: Duration = Duration::from_millis(250);

fn main() -> io::Result<()> {
    let mut terminal = ratatui::init();
    let result = App::default().run(&mut terminal);
    ratatui::restore();
    result
}

#[derive(Debug, Default)]
struct App {
    should_quit: bool,
}

impl App {
    fn run(&mut self, terminal: &mut DefaultTerminal) -> io::Result<()> {
        while !self.should_quit {
            terminal.draw(|frame| self.draw(frame))?;
            self.handle_events()?;
        }
        Ok(())
    }

    fn draw(&self, frame: &mut Frame) {
        let [title, body, status] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(1),
        ])
        .areas(frame.area());

        frame.render_widget(Line::from(" mudoxi ".bold().on_blue()).centered(), title);

        let placeholder = Paragraph::new(vec![
            Line::from(""),
            Line::from("MudMaster, reborn in Rust.".italic()),
            Line::from(""),
            Line::from("Phase 0 skeleton — no MUD connection yet."),
        ])
        .block(Block::default().borders(Borders::ALL).title(" output "))
        .centered();
        frame.render_widget(placeholder, body);

        let hint = Line::from(vec![
            Span::raw(" press "),
            Span::styled("q", Style::new().bold().yellow()),
            Span::raw(" or "),
            Span::styled("Esc", Style::new().bold().yellow()),
            Span::raw(" to quit "),
        ]);
        frame.render_widget(hint, status);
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
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => self.should_quit = true,
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.should_quit = true;
            }
            _ => {}
        }
    }
}
