//! TCP networking for a single session.
//!
//! A plain TCP connection over `tokio`. A reader task feeds received bytes
//! through a [`Telnet`] filter (see [`crate::telnet`]): game text is turned
//! into whole lines and forwarded to the UI as [`NetUpdate::Line`], negotiation
//! replies are routed back to the writer task, and prompt boundaries (`GA` /
//! end-of-record) flush a partial line so prompts display without a trailing
//! newline. A writer task drains outgoing byte frames and writes them to the
//! socket. Bytes are treated as lossy UTF-8; ANSI parsing is a later slice.

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::telnet::{Telnet, TelnetEvent};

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
    outgoing: UnboundedSender<Vec<u8>>,
}

impl Connection {
    /// Queues a line to be sent to the server (a trailing CRLF is added).
    /// Dropped silently if the socket has already closed; the UI learns about
    /// that via a [`NetUpdate::Status`].
    pub fn send(&self, line: &str) {
        let _ = self.outgoing.send(format!("{line}\r\n").into_bytes());
    }
}

/// Starts connecting to `addr` in the background, returning a [`Connection`]
/// immediately. Progress and output arrive on `updates`.
///
/// Must be called from within a `tokio` runtime context.
pub fn connect(addr: String, updates: UnboundedSender<NetUpdate>) -> Connection {
    let (out_tx, out_rx) = unbounded_channel::<Vec<u8>>();
    tokio::spawn(run(addr, updates, out_rx, out_tx.clone()));
    Connection { outgoing: out_tx }
}

async fn run(
    addr: String,
    updates: UnboundedSender<NetUpdate>,
    out_rx: UnboundedReceiver<Vec<u8>>,
    out_tx: UnboundedSender<Vec<u8>>,
) {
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
    read_loop(reader, updates, out_tx).await;
}

async fn write_loop(
    mut writer: OwnedWriteHalf,
    mut out_rx: UnboundedReceiver<Vec<u8>>,
    updates: UnboundedSender<NetUpdate>,
) {
    while let Some(bytes) = out_rx.recv().await {
        if writer.write_all(&bytes).await.is_err() {
            let _ = updates.send(NetUpdate::Status("send failed".to_owned()));
            return;
        }
    }
}

async fn read_loop(
    mut reader: OwnedReadHalf,
    updates: UnboundedSender<NetUpdate>,
    out_tx: UnboundedSender<Vec<u8>>,
) {
    let mut buf = [0u8; 4096];
    let mut telnet = Telnet::default();
    let mut pending = String::new();
    loop {
        match reader.read(&mut buf).await {
            Ok(0) => {
                flush_pending(&mut pending, &updates);
                let _ = updates.send(NetUpdate::Status("disconnected".to_owned()));
                return;
            }
            Ok(n) => {
                if let Some(chunk) = buf.get(..n) {
                    for event in telnet.feed(chunk) {
                        handle_event(event, &mut pending, &updates, &out_tx);
                    }
                }
            }
            Err(err) => {
                let _ = updates.send(NetUpdate::Status(format!("read error: {err}")));
                return;
            }
        }
    }
}

fn handle_event(
    event: TelnetEvent,
    pending: &mut String,
    updates: &UnboundedSender<NetUpdate>,
    out_tx: &UnboundedSender<Vec<u8>>,
) {
    match event {
        TelnetEvent::Data(bytes) => {
            pending.push_str(&String::from_utf8_lossy(&bytes));
            emit_complete_lines(pending, updates);
        }
        TelnetEvent::Send(bytes) => {
            let _ = out_tx.send(bytes);
        }
        TelnetEvent::Prompt => flush_pending(pending, updates),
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

/// Emits whatever partial line remains (a prompt, or leftovers at disconnect).
fn flush_pending(pending: &mut String, updates: &UnboundedSender<NetUpdate>) {
    if !pending.is_empty() {
        let line = std::mem::take(pending);
        let _ = updates.send(NetUpdate::Line(line));
    }
}
