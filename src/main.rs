//! mudoxi — a MUD client rewrite of `MudMaster` as a Rust TUI.
//!
//! Entry point: builds a `tokio` runtime for networking, sets up/tears down the
//! terminal, and hands control to [`App`]. The application state and event loop
//! live in [`app`]; rendering lives in [`ui`]; TCP I/O lives in [`net`]; telnet
//! option filtering lives in [`telnet`]; ANSI colour parsing lives in [`ansi`].
//!
//! Usage: `mudoxi [host:port]`. With an address it connects on startup; without
//! one it runs as an offline shell.

mod ansi;
mod app;
mod net;
mod telnet;
mod ui;

use std::io;

use app::App;

fn main() -> io::Result<()> {
    let runtime = tokio::runtime::Runtime::new()?;
    let _guard = runtime.enter();

    let addr = std::env::args().nth(1);

    let mut terminal = ratatui::init();
    let result = App::new(addr).run(&mut terminal);
    ratatui::restore();
    result
}
