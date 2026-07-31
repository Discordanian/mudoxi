//! mudoxi — a MUD client rewrite of `MudMaster` as a Rust TUI.
//!
//! Entry point: sets up/tears down the terminal and hands control to [`App`].
//! The application state and event loop live in [`app`]; all rendering lives in
//! [`ui`]. Networking and the scripting engine arrive in later phases.

mod app;
mod ui;

use std::io;

use app::App;

fn main() -> io::Result<()> {
    let mut terminal = ratatui::init();
    let result = App::default().run(&mut terminal);
    ratatui::restore();
    result
}
