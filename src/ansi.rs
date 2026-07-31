//! ANSI escape-sequence parsing into neutral styled text segments.
//!
//! MUD output carries SGR ("Select Graphic Rendition") escape sequences —
//! `ESC [ … m` — for colours and attributes. This module is a pure, stateful
//! parser that turns a line of text with embedded escapes into a list of
//! [`Segment`]s, each a run of text plus the [`Style`] in effect for it. Colours
//! are kept as neutral values here; the mapping to `ratatui` styles lives in the
//! (deliberately thin) UI layer.
//!
//! The parser is stateful across calls: SGR state (the "current" style) carries
//! from one line to the next, matching how a real terminal behaves when a colour
//! is set and not reset before the newline.
//!
//! Non-SGR escape sequences (cursor movement, screen clears, …) are recognised
//! and discarded rather than rendered as garbage. 256-colour (`38;5;n`) and
//! true-colour (`38;2;r;g;b`) selectors are supported; anything unrecognised is
//! ignored.

/// A colour, in the terminal's own terms. Named variants map 1:1 to the 16
/// standard ANSI colours; `Indexed`/`Rgb` cover the 256-colour and true-colour
/// selectors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Color {
    Black,
    Red,
    Green,
    Yellow,
    Blue,
    Magenta,
    Cyan,
    Gray,
    DarkGray,
    LightRed,
    LightGreen,
    LightYellow,
    LightBlue,
    LightMagenta,
    LightCyan,
    White,
    Indexed(u8),
    Rgb(u8, u8, u8),
}

/// The visual attributes in effect for a run of text.
// More than three bools, but each is an independent, orthogonal SGR attribute;
// grouping them into sub-structs would only obscure the mapping to the codes.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Style {
    pub fg: Option<Color>,
    pub bg: Option<Color>,
    pub bold: bool,
    pub dim: bool,
    pub italic: bool,
    pub underline: bool,
    pub reverse: bool,
}

/// A run of text sharing a single [`Style`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    pub text: String,
    pub style: Style,
}

impl Segment {
    /// A segment of unstyled text (used for locally generated lines).
    #[must_use]
    pub fn plain(text: String) -> Self {
        Self {
            text,
            style: Style::default(),
        }
    }
}

/// A stateful SGR parser. Feed it lines in order; the current style persists
/// across calls.
#[derive(Debug, Default)]
pub struct Ansi {
    current: Style,
}

impl Ansi {
    /// Parses one line, returning its styled segments. The line should not
    /// contain a trailing newline.
    #[must_use]
    pub fn parse(&mut self, line: &str) -> Vec<Segment> {
        let mut segments = Vec::new();
        let mut buf = String::new();
        let mut chars = line.chars().peekable();

        while let Some(ch) = chars.next() {
            if ch == '\x1b' {
                flush(&mut buf, self.current, &mut segments);
                self.consume_escape(&mut chars);
            } else {
                buf.push(ch);
            }
        }
        flush(&mut buf, self.current, &mut segments);
        segments
    }

    /// Consumes the escape sequence following an `ESC`. Applies SGR sequences to
    /// the current style; recognises and discards other CSI sequences.
    fn consume_escape(&mut self, chars: &mut std::iter::Peekable<std::str::Chars>) {
        if chars.peek() != Some(&'[') {
            // Not a CSI sequence (e.g. `ESC c`); drop the single following byte.
            chars.next();
            return;
        }
        chars.next();

        let mut body = String::new();
        while let Some(&ch) = chars.peek() {
            chars.next();
            if is_csi_final(ch) {
                if ch == 'm' {
                    self.apply_sgr(&body);
                }
                return;
            }
            body.push(ch);
        }
    }

    /// Applies the parameters of an `ESC [ … m` sequence to the current style.
    fn apply_sgr(&mut self, body: &str) {
        let params: Vec<u16> = if body.is_empty() {
            vec![0]
        } else {
            body.split(';').map(|p| p.parse().unwrap_or(0)).collect()
        };

        let mut codes = params.into_iter();
        while let Some(code) = codes.next() {
            match code {
                0 => self.current = Style::default(),
                1 => self.current.bold = true,
                2 => self.current.dim = true,
                3 => self.current.italic = true,
                4 => self.current.underline = true,
                7 => self.current.reverse = true,
                22 => {
                    self.current.bold = false;
                    self.current.dim = false;
                }
                23 => self.current.italic = false,
                24 => self.current.underline = false,
                27 => self.current.reverse = false,
                38 => {
                    if let Some(color) = parse_extended(&mut codes) {
                        self.current.fg = Some(color);
                    }
                }
                39 => self.current.fg = None,
                48 => {
                    if let Some(color) = parse_extended(&mut codes) {
                        self.current.bg = Some(color);
                    }
                }
                49 => self.current.bg = None,
                _ => {
                    if let Some(color) = foreground(code) {
                        self.current.fg = Some(color);
                    } else if let Some(color) = background(code) {
                        self.current.bg = Some(color);
                    }
                }
            }
        }
    }
}

/// Emits a [`Segment`] for any buffered text, then clears the buffer.
fn flush(buf: &mut String, style: Style, segments: &mut Vec<Segment>) {
    if !buf.is_empty() {
        segments.push(Segment {
            text: std::mem::take(buf),
            style,
        });
    }
}

/// Whether `ch` is a CSI final byte (`0x40..=0x7e`), which ends a sequence.
fn is_csi_final(ch: char) -> bool {
    ('\x40'..='\x7e').contains(&ch)
}

/// Reads an extended colour selector (`5;n` for indexed, `2;r;g;b` for RGB)
/// from the remaining SGR parameters.
fn parse_extended(codes: &mut std::vec::IntoIter<u16>) -> Option<Color> {
    match codes.next() {
        Some(5) => take_u8(codes).map(Color::Indexed),
        Some(2) => {
            let r = take_u8(codes)?;
            let g = take_u8(codes)?;
            let b = take_u8(codes)?;
            Some(Color::Rgb(r, g, b))
        }
        _ => None,
    }
}

/// Pulls the next parameter as a `u8`, if present and in range.
fn take_u8(codes: &mut std::vec::IntoIter<u16>) -> Option<u8> {
    codes.next().and_then(|value| u8::try_from(value).ok())
}

/// Maps a foreground SGR code (`30..=37`, `90..=97`) to a colour.
const fn foreground(code: u16) -> Option<Color> {
    let color = match code {
        30 => Color::Black,
        31 => Color::Red,
        32 => Color::Green,
        33 => Color::Yellow,
        34 => Color::Blue,
        35 => Color::Magenta,
        36 => Color::Cyan,
        37 => Color::Gray,
        90 => Color::DarkGray,
        91 => Color::LightRed,
        92 => Color::LightGreen,
        93 => Color::LightYellow,
        94 => Color::LightBlue,
        95 => Color::LightMagenta,
        96 => Color::LightCyan,
        97 => Color::White,
        _ => return None,
    };
    Some(color)
}

/// Maps a background SGR code (`40..=47`, `100..=107`) to a colour.
const fn background(code: u16) -> Option<Color> {
    let color = match code {
        40 => Color::Black,
        41 => Color::Red,
        42 => Color::Green,
        43 => Color::Yellow,
        44 => Color::Blue,
        45 => Color::Magenta,
        46 => Color::Cyan,
        47 => Color::Gray,
        100 => Color::DarkGray,
        101 => Color::LightRed,
        102 => Color::LightGreen,
        103 => Color::LightYellow,
        104 => Color::LightBlue,
        105 => Color::LightMagenta,
        106 => Color::LightCyan,
        107 => Color::White,
        _ => return None,
    };
    Some(color)
}

#[cfg(test)]
mod tests {
    use super::{Ansi, Color, Segment, Style};

    #[test]
    fn plain_text_is_one_default_segment() {
        let mut ansi = Ansi::default();
        assert_eq!(
            ansi.parse("hello"),
            vec![Segment {
                text: "hello".to_owned(),
                style: Style::default(),
            }]
        );
    }

    #[test]
    fn foreground_color_then_reset() {
        let mut ansi = Ansi::default();
        let segments = ansi.parse("\x1b[31mred\x1b[0m");
        assert_eq!(
            segments,
            vec![Segment {
                text: "red".to_owned(),
                style: Style {
                    fg: Some(Color::Red),
                    ..Style::default()
                },
            }]
        );
        // After the reset, the parser is back to default.
        assert_eq!(
            ansi.parse("plain"),
            vec![Segment::plain("plain".to_owned())]
        );
    }

    #[test]
    fn bold_attribute_is_captured() {
        let mut ansi = Ansi::default();
        let segments = ansi.parse("\x1b[1mX");
        assert_eq!(
            segments,
            vec![Segment {
                text: "X".to_owned(),
                style: Style {
                    bold: true,
                    ..Style::default()
                },
            }]
        );
    }

    #[test]
    fn indexed_and_rgb_colors() {
        let mut ansi = Ansi::default();
        assert_eq!(
            ansi.parse("\x1b[38;5;196mA").first().map(|s| s.style.fg),
            Some(Some(Color::Indexed(196)))
        );

        let mut ansi = Ansi::default();
        assert_eq!(
            ansi.parse("\x1b[38;2;10;20;30mB")
                .first()
                .map(|s| s.style.fg),
            Some(Some(Color::Rgb(10, 20, 30)))
        );
    }

    #[test]
    fn style_persists_across_lines() {
        let mut ansi = Ansi::default();
        assert!(ansi.parse("\x1b[32m").is_empty());
        assert_eq!(
            ansi.parse("green"),
            vec![Segment {
                text: "green".to_owned(),
                style: Style {
                    fg: Some(Color::Green),
                    ..Style::default()
                },
            }]
        );
    }

    #[test]
    fn non_sgr_csi_is_discarded() {
        let mut ansi = Ansi::default();
        assert_eq!(
            ansi.parse("\x1b[2Jhi"),
            vec![Segment::plain("hi".to_owned())]
        );
    }

    #[test]
    fn split_before_and_after_color_change() {
        let mut ansi = Ansi::default();
        let segments = ansi.parse("a\x1b[34mb");
        assert_eq!(
            segments,
            vec![
                Segment::plain("a".to_owned()),
                Segment {
                    text: "b".to_owned(),
                    style: Style {
                        fg: Some(Color::Blue),
                        ..Style::default()
                    },
                },
            ]
        );
    }
}
