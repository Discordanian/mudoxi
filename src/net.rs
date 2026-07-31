//! TCP networking for a single session.
//!
//! Phase 2, first slice: a plain TCP connection over `tokio`. A reader task
//! turns received bytes into whole lines and forwards them to the UI via an
//! [`UnboundedSender<NetUpdate>`]; a writer task drains outgoing lines and
//! writes them to the socket with a trailing CRLF. Telnet option negotiation
//! and ANSI parsing are handled in later slices — for now bytes are treated as
//! lossy UTF-8 and control sequences pass through untouched.

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

/// A message from the network layer to the UI.
#[derive(Debug)]
pub enum NetUpdate {
    /// A complete line of output received from the server.
    Line(String),
    /// A connection lifecycle message (connected, disconnected, error).
    Status(String),
}

/// A handle to an active (or connecting) session used to send input.
#[derive(Debug)]
pub struct Connection {
    outgoing: UnboundedSender<String>,
}

impl Connection {
    /// Queues a line to be sent to the server. Dropped silently if the socket
    /// has already closed; the UI learns about that via a [`NetUpdate::Status`].
    pub fn send(&self, line: &str) {
        let _ = self.outgoing.send(line.to_owned());
    }
}

/// Starts connecting to `addr` in the background, returning a [`Connection`]
/// immediately. Progress and output arrive on `updates`.
///
/// Must be called from within a `tokio` runtime context.
pub fn connect(addr: String, updates: UnboundedSender<NetUpdate>) -> Connection {
    let (out_tx, out_rx) = unbounded_channel::<String>();
    tokio::spawn(run(addr, updates, out_rx));
    Connection { outgoing: out_tx }
}

async fn run(addr: String, updates: UnboundedSender<NetUpdate>, out_rx: UnboundedReceiver<String>) {
    let stream = match TcpStream::connect(&addr).await {
        Ok(stream) => stream,
        Err(err) => {
            let _ = updates.send(NetUpdate::Status(format!(
                "could not connect to {addr}: {err}"
            )));
            return;
        }
    };
    let _ = updates.send(NetUpdate::Status(format!("connected to {addr}")));

    let (reader, writer) = stream.into_split();
    tokio::spawn(write_loop(writer, out_rx, updates.clone()));
    read_loop(reader, updates).await;
}

async fn write_loop(
    mut writer: tokio::net::tcp::OwnedWriteHalf,
    mut out_rx: UnboundedReceiver<String>,
    updates: UnboundedSender<NetUpdate>,
) {
    while let Some(line) = out_rx.recv().await {
        if writer.write_all(line.as_bytes()).await.is_err()
            || writer.write_all(b"\r\n").await.is_err()
        {
            let _ = updates.send(NetUpdate::Status("send failed".to_owned()));
            return;
        }
    }
}

async fn read_loop(
    mut reader: tokio::net::tcp::OwnedReadHalf,
    updates: UnboundedSender<NetUpdate>,
) {
    let mut buf = [0u8; 4096];
    let mut pending = String::new();
    loop {
        match reader.read(&mut buf).await {
            Ok(0) => {
                emit_pending(&mut pending, &updates);
                let _ = updates.send(NetUpdate::Status("disconnected".to_owned()));
                return;
            }
            Ok(n) => {
                if let Some(chunk) = buf.get(..n) {
                    pending.push_str(&String::from_utf8_lossy(chunk));
                    emit_complete_lines(&mut pending, &updates);
                }
            }
            Err(err) => {
                let _ = updates.send(NetUpdate::Status(format!("read error: {err}")));
                return;
            }
        }
    }
}

/// Drains every complete (newline-terminated) line out of `pending`, leaving any
/// trailing partial line in place for the next read.
fn emit_complete_lines(pending: &mut String, updates: &UnboundedSender<NetUpdate>) {
    while let Some(pos) = pending.find('\n') {
        let end = pos.saturating_add(1);
        let line: String = pending.drain(..end).collect();
        let trimmed = line.trim_end_matches(['\r', '\n']).to_owned();
        let _ = updates.send(NetUpdate::Line(trimmed));
    }
}

/// Emits whatever partial line remains (e.g. a prompt) when the socket closes.
fn emit_pending(pending: &mut String, updates: &UnboundedSender<NetUpdate>) {
    if !pending.is_empty() {
        let line = std::mem::take(pending);
        let _ = updates.send(NetUpdate::Line(line));
    }
}
