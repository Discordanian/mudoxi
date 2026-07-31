//! Telnet (RFC 854) option filtering for the incoming byte stream.
//!
//! MUD servers interleave telnet control sequences (`IAC` commands and option
//! negotiation) with the actual game text. This module is a small, pure state
//! machine that separates the two: it strips control sequences out of the
//! displayed output, produces the bytes we should send back to negotiate, and
//! flags prompt boundaries (`GA` / end-of-record) so the UI can flush a partial
//! line that has no trailing newline.
//!
//! Negotiation policy is deliberately conservative for this first slice: we
//! refuse every option (reply `DONT` to `WILL`, `WONT` to `DO`, and stay silent
//! on `WONT`/`DONT`). That is the classic loop-free "reject everything" stance —
//! it keeps a session stable without us having to implement any option yet.
//!
//! Byte constants mirror the reference client (`vendor/mm2k-checkout/MudMaster/
//! Client/Telnet.h`), which uses the standard RFC values.

/// Interpret As Command — introduces a telnet command.
const IAC: u8 = 255;
/// Refuse to enable an option on our end.
const DONT: u8 = 254;
/// Ask the peer to enable an option.
const DO: u8 = 253;
/// Decline / announce we will not enable an option.
const WONT: u8 = 252;
/// Announce / request that an option be enabled.
const WILL: u8 = 251;
/// Begin sub-negotiation.
const SB: u8 = 250;
/// Go Ahead — a prompt boundary.
const GA: u8 = 249;
/// End of sub-negotiation.
const SE: u8 = 240;
/// End-of-record command — also treated as a prompt boundary.
const END_OF_RECORD: u8 = 239;

/// The result of feeding bytes to the [`Telnet`] parser.
#[derive(Debug, PartialEq, Eq)]
pub enum TelnetEvent {
    /// Application data (game text) with all telnet control bytes removed.
    Data(Vec<u8>),
    /// Bytes that must be sent back to the server to answer negotiation.
    Send(Vec<u8>),
    /// A prompt boundary (`GA` or end-of-record): flush any partial line.
    Prompt,
}

/// Where the parser is within a telnet byte stream.
#[derive(Debug, Default, Clone, Copy)]
enum State {
    /// Ordinary data.
    #[default]
    Data,
    /// Saw `IAC`; the next byte is a command.
    Command,
    /// Saw `IAC` + a negotiation verb; the next byte is the option code.
    Option(u8),
    /// Inside a sub-negotiation block, discarding its payload.
    Sub,
    /// Inside a sub-negotiation block, having just seen an `IAC`.
    SubCommand,
}

/// A streaming telnet filter. Feed it received bytes; it yields the game text,
/// any negotiation replies, and prompt boundaries.
#[derive(Debug, Default)]
pub struct Telnet {
    state: State,
}

impl Telnet {
    /// Processes a chunk of received bytes, returning ordered events.
    #[must_use]
    pub fn feed(&mut self, input: &[u8]) -> Vec<TelnetEvent> {
        let mut events = Vec::new();
        let mut data = Vec::new();

        for &byte in input {
            self.step(byte, &mut data, &mut events);
        }

        flush_data(&mut data, &mut events);
        events
    }

    fn step(&mut self, byte: u8, data: &mut Vec<u8>, events: &mut Vec<TelnetEvent>) {
        match self.state {
            State::Data => {
                if byte == IAC {
                    self.state = State::Command;
                } else {
                    data.push(byte);
                }
            }
            State::Command => self.step_command(byte, data, events),
            State::Option(verb) => {
                if let Some(reply) = negotiation_reply(verb, byte) {
                    events.push(TelnetEvent::Send(reply));
                }
                self.state = State::Data;
            }
            State::Sub => {
                if byte == IAC {
                    self.state = State::SubCommand;
                }
            }
            State::SubCommand => {
                self.state = if byte == SE { State::Data } else { State::Sub };
            }
        }
    }

    fn step_command(&mut self, byte: u8, data: &mut Vec<u8>, events: &mut Vec<TelnetEvent>) {
        match byte {
            IAC => {
                // A doubled IAC is a literal 0xFF data byte.
                data.push(IAC);
                self.state = State::Data;
            }
            WILL | WONT | DO | DONT => self.state = State::Option(byte),
            SB => self.state = State::Sub,
            GA | END_OF_RECORD => {
                flush_data(data, events);
                events.push(TelnetEvent::Prompt);
                self.state = State::Data;
            }
            _ => self.state = State::Data,
        }
    }
}

/// Emits a [`TelnetEvent::Data`] for any accumulated bytes, then clears them.
fn flush_data(data: &mut Vec<u8>, events: &mut Vec<TelnetEvent>) {
    if !data.is_empty() {
        events.push(TelnetEvent::Data(std::mem::take(data)));
    }
}

/// Computes our reply to a negotiation verb under the "refuse everything"
/// policy. `WONT`/`DONT` are the peer confirming an option is off, so they need
/// no response (which also prevents negotiation loops).
fn negotiation_reply(verb: u8, option: u8) -> Option<Vec<u8>> {
    match verb {
        WILL => Some(vec![IAC, DONT, option]),
        DO => Some(vec![IAC, WONT, option]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{DO, DONT, GA, IAC, SB, SE, Telnet, TelnetEvent, WILL, WONT};

    #[test]
    fn plain_data_passes_through() {
        let mut telnet = Telnet::default();
        let events = telnet.feed(b"hello world");
        assert_eq!(events, vec![TelnetEvent::Data(b"hello world".to_vec())]);
    }

    #[test]
    fn refuses_server_will_with_dont() {
        let mut telnet = Telnet::default();
        // ECHO is option 1.
        let events = telnet.feed(&[IAC, WILL, 1]);
        assert_eq!(events, vec![TelnetEvent::Send(vec![IAC, DONT, 1])]);
    }

    #[test]
    fn refuses_server_do_with_wont() {
        let mut telnet = Telnet::default();
        let events = telnet.feed(&[IAC, DO, 24]);
        assert_eq!(events, vec![TelnetEvent::Send(vec![IAC, WONT, 24])]);
    }

    #[test]
    fn stays_silent_on_wont() {
        let mut telnet = Telnet::default();
        let events = telnet.feed(&[IAC, WONT, 1]);
        assert!(events.is_empty());
    }

    #[test]
    fn doubled_iac_is_literal_byte() {
        let mut telnet = Telnet::default();
        let events = telnet.feed(&[b'a', IAC, IAC, b'b']);
        assert_eq!(events, vec![TelnetEvent::Data(vec![b'a', 0xFF, b'b'])]);
    }

    #[test]
    fn go_ahead_flushes_data_then_prompt() {
        let mut telnet = Telnet::default();
        let events = telnet.feed(&[b'>', b' ', IAC, GA]);
        assert_eq!(
            events,
            vec![TelnetEvent::Data(vec![b'>', b' ']), TelnetEvent::Prompt]
        );
    }

    #[test]
    fn subnegotiation_is_discarded() {
        let mut telnet = Telnet::default();
        // IAC SB <option> <payload...> IAC SE, wrapped in real data. The sub
        // block produces no event, so the surrounding data coalesces.
        let events = telnet.feed(&[b'x', IAC, SB, 31, 0, 80, 0, 24, IAC, SE, b'y']);
        assert_eq!(events, vec![TelnetEvent::Data(vec![b'x', b'y'])]);
    }

    #[test]
    fn command_split_across_feeds() {
        let mut telnet = Telnet::default();
        assert!(telnet.feed(&[IAC]).is_empty());
        assert!(telnet.feed(&[WILL]).is_empty());
        let events = telnet.feed(&[1]);
        assert_eq!(events, vec![TelnetEvent::Send(vec![IAC, DONT, 1])]);
    }
}
