//! Raw-mode terminal: termios via ioctl, ppoll waits, byte-stream key/mouse
//! parsing. Resize is noticed by polling winsize each wait slice (no signals).

use alloc::{string::String, vec::Vec};
use core::time::Duration;

use crate::{
    error::Result,
    sys::{self, Monotonic, PollFd, Termios},
};

const ESC: u8 = 0x1b;
const ESC_GRACE: Duration = Duration::from_millis(10);
const RESIZE_POLL_SLICE: Duration = Duration::from_millis(100);

const BRKINT: u32 = 0o000002;
const ICRNL: u32 = 0o000400;
const INPCK: u32 = 0o000020;
const ISTRIP: u32 = 0o000040;
const IXON: u32 = 0o002000;
const OPOST: u32 = 0o000001;
const ECHO: u32 = 0o000010;
const ECHONL: u32 = 0o000100;
const ICANON: u32 = 0o000002;
const ISIG: u32 = 0o000001;
const IEXTEN: u32 = 0o100000;
const CSIZE: u32 = 0o000060;
const PARENB: u32 = 0o000400;
const CS8: u32 = 0o000060;
const VTIME: usize = 5;
const VMIN: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Ctrl(char),
    Enter,
    Esc,
    Backspace,
    Delete,
    Tab,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TermEvent {
    Key(Key),
    MouseDown { x: u16, y: u16 },
    MouseScroll { down: bool },
    Resize,
    Closed,
    Unknown,
}

pub struct Terminal {
    saved: Option<Termios>,
    size_cache: (u16, u16),
    pending: Vec<u8>,
    pos: usize,
    esc_since: Option<Monotonic>,
}

impl Terminal {
    pub fn new() -> Self {
        Self {
            saved: None,
            size_cache: sys::terminal_size(),
            pending: Vec::new(),
            pos: 0,
            esc_since: None,
        }
    }

    pub fn size(&mut self) -> (u16, u16) {
        self.size_cache = sys::terminal_size();
        self.size_cache
    }

    pub fn enable_raw(&mut self) -> Result<()> {
        let original = sys::tc_getattr(0)?;
        sys::save_termios(original);
        let mut raw = original;
        raw.iflag &= !(BRKINT | ICRNL | INPCK | ISTRIP | IXON);
        raw.oflag &= !OPOST;
        raw.lflag &= !(ECHO | ECHONL | ICANON | ISIG | IEXTEN);
        raw.cflag &= !(CSIZE | PARENB);
        raw.cflag |= CS8;
        raw.cc[VMIN] = 0;
        raw.cc[VTIME] = 0;
        sys::tc_setattr(0, &raw)?;
        self.saved = Some(original);
        sys::write_all(
            1,
            b"\x1b[?1049h\x1b[?1000h\x1b[?1002h\x1b[?1003h\x1b[?1006h\x1b[?25l",
        )?;
        Ok(())
    }

    pub fn restore(&mut self) {
        if let Some(termios) = self.saved.take() {
            let _ = sys::tc_setattr(0, &termios);
        }
        let _ = sys::write_all(
            1,
            b"\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1006l\x1b[?1049l\x1b[?25h",
        );
    }

    /// Next event within `timeout`, or `None`. Unknown reports are drained.
    pub fn next_event(&mut self, timeout: Duration) -> Result<Option<TermEvent>> {
        let deadline = Monotonic::now() + timeout;
        loop {
            if let Some(event) = self.try_parse() {
                if event != TermEvent::Unknown {
                    return Ok(Some(event));
                }
                // Drain unknown input on the same deadline.
                if Monotonic::now() >= deadline {
                    return Ok(None);
                }
                continue;
            }

            let now = Monotonic::now();
            if now >= deadline {
                return Ok(None);
            }

            let current = sys::terminal_size();
            if current != self.size_cache {
                self.size_cache = current;
                return Ok(Some(TermEvent::Resize));
            }

            let remaining = deadline.saturating_duration_since(now);
            let slice = if self.esc_since.is_some() {
                remaining.min(ESC_GRACE)
            } else {
                remaining.min(RESIZE_POLL_SLICE)
            };

            let mut fds = [PollFd {
                fd: 0,
                events: sys::POLLIN,
                revents: 0,
            }];
            match sys::ppoll(&mut fds, Some(slice)) {
                Ok(ready) => {
                    if ready > 0 && fds[0].revents != 0 {
                        let mut buf = [0u8; 1024];
                        match sys::read_once(0, &mut buf) {
                            Ok(0) => return Ok(Some(TermEvent::Closed)),
                            Ok(n) => {
                                self.compact();
                                self.pending.extend_from_slice(&buf[..n]);
                            }
                            Err(e) if e.errno() == Some(4) => {}
                            Err(e) => return Err(e),
                        }
                    }
                }
                Err(e) if e.errno() == Some(4) => {}
                Err(e) => return Err(e),
            }
        }
    }

    fn compact(&mut self) {
        if self.pos > 0 {
            if self.pos == self.pending.len() {
                self.pending.clear();
            } else {
                self.pending.drain(..self.pos);
            }
            self.pos = 0;
        }
    }

    fn buffered(&self) -> &[u8] {
        &self.pending[self.pos..]
    }

    fn consume(&mut self, n: usize) {
        self.pos += n;
        if self.pos == self.pending.len() {
            self.pending.clear();
            self.pos = 0;
        }
    }

    /// One buffered event, or `None` when more bytes are needed.
    fn try_parse(&mut self) -> Option<TermEvent> {
        let first = *self.buffered().first()?;

        if first != ESC {
            if first >= 0x80 && incomplete_utf8(self.buffered()) {
                return None;
            }
            return Some(self.parse_plain());
        }

        let len = self.buffered().len();
        if len == 1 {
            // Lone Esc or a split sequence: wait briefly, then report Esc.
            return match self.esc_since {
                None => {
                    self.esc_since = Some(Monotonic::now());
                    None
                }
                Some(since) => {
                    if Monotonic::now().saturating_duration_since(since) >= ESC_GRACE {
                        self.esc_since = None;
                        self.consume(1);
                        Some(TermEvent::Key(Key::Esc))
                    } else {
                        None
                    }
                }
            };
        }
        self.esc_since = None;

        match self.buffered()[1] {
            b'[' => self.parse_csi(),
            b'O' => {
                if len < 3 {
                    return None;
                }
                let key = match self.buffered()[2] {
                    b'A' => Key::Up,
                    b'B' => Key::Down,
                    b'C' => Key::Right,
                    b'D' => Key::Left,
                    b'H' => Key::Home,
                    b'F' => Key::End,
                    _ => {
                        self.consume(3);
                        return Some(TermEvent::Unknown);
                    }
                };
                self.consume(3);
                Some(TermEvent::Key(key))
            }
            ESC => {
                // Double Esc: report the first, keep the second.
                self.consume(1);
                Some(TermEvent::Key(Key::Esc))
            }
            other if other < 0x80 => {
                // Alt+key delivers the bare key.
                self.consume(1);
                Some(self.parse_plain())
            }
            _ => {
                self.consume(2);
                Some(TermEvent::Unknown)
            }
        }
    }

    fn parse_plain(&mut self) -> TermEvent {
        let first = self.buffered()[0];
        if first < 0x80 {
            self.consume(1);
            return TermEvent::Key(match first {
                b'\r' | b'\n' => Key::Enter,
                0x7f | 0x08 => Key::Backspace,
                b'\t' => Key::Tab,
                1..=26 => Key::Ctrl((b'a' + first - 1) as char),
                0 => return TermEvent::Unknown,
                _ => Key::Char(first as char),
            });
        }
        // Copy a prefix so decoding does not borrow across consume().
        let avail = self.buffered().len().min(4);
        let mut tmp = [0u8; 4];
        tmp[..avail].copy_from_slice(&self.buffered()[..avail]);
        match core::str::from_utf8(&tmp[..avail]) {
            Ok(text) => {
                let ch = text.chars().next().unwrap_or('\u{fffd}');
                let len = ch.len_utf8();
                self.consume(len);
                TermEvent::Key(Key::Char(ch))
            }
            Err(_) => {
                self.consume(1);
                TermEvent::Unknown
            }
        }
    }

    fn parse_csi(&mut self) -> Option<TermEvent> {
        let bytes = self.buffered();
        let mut i = 2;
        while i < bytes.len() && (0x30..=0x3f).contains(&bytes[i]) {
            i += 1;
        }
        while i < bytes.len() && (0x20..=0x2f).contains(&bytes[i]) {
            i += 1;
        }
        if i >= bytes.len() {
            return None; // incomplete CSI; wait for more bytes
        }
        let final_byte = bytes[i];
        if !(0x40..=0x7e).contains(&final_byte) {
            self.consume(1);
            return Some(TermEvent::Unknown);
        }
        let params = String::from_utf8_lossy(&bytes[2..i]).into_owned();
        self.consume(i + 1);

        if let Some(mouse) = params.strip_prefix('<') {
            return Some(parse_mouse(mouse, final_byte));
        }
        Some(TermEvent::Key(match final_byte {
            b'A' => Key::Up,
            b'B' => Key::Down,
            b'C' => Key::Right,
            b'D' => Key::Left,
            b'H' => Key::Home,
            b'F' => Key::End,
            b'~' => match params.split(';').next().and_then(parse_u32) {
                Some(1 | 7) => Key::Home,
                Some(3) => Key::Delete,
                Some(4 | 8) => Key::End,
                Some(5) => Key::PageUp,
                Some(6) => Key::PageDown,
                _ => return Some(TermEvent::Unknown),
            },
            _ => return Some(TermEvent::Unknown),
        }))
    }
}

/// True when `bytes` starts with a valid-but-truncated UTF-8 scalar.
fn incomplete_utf8(bytes: &[u8]) -> bool {
    let first = bytes[0];
    let need = match first {
        0xc2..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf4 => 4,
        _ => return false,
    };
    bytes.len() < need && bytes[1..].iter().all(|b| (0x80..=0xbf).contains(b))
}

fn parse_u32(text: &str) -> Option<u32> {
    if text.is_empty() {
        return None;
    }
    let mut value: u32 = 0;
    for byte in text.bytes() {
        if !byte.is_ascii_digit() {
            return None;
        }
        value = value.checked_mul(10)?.checked_add((byte - b'0') as u32)?;
    }
    Some(value)
}

fn parse_mouse(params: &str, final_byte: u8) -> TermEvent {
    let mut parts = params.split(';');
    let (Some(button), Some(x), Some(y)) = (
        parts.next().and_then(parse_u32),
        parts.next().and_then(parse_u32),
        parts.next().and_then(parse_u32),
    ) else {
        return TermEvent::Unknown;
    };
    if final_byte == b'm' {
        return TermEvent::Unknown; // release: nothing to do
    }
    match button {
        64 => TermEvent::MouseScroll { down: false },
        65 => TermEvent::MouseScroll { down: true },
        0 => TermEvent::MouseDown {
            x: (x.saturating_sub(1)).min(u16::MAX as u32) as u16,
            y: (y.saturating_sub(1)).min(u16::MAX as u32) as u16,
        },
        _ => TermEvent::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn terminal_with(bytes: &[u8]) -> Terminal {
        let mut term = Terminal::new();
        term.pending = bytes.to_vec();
        term
    }

    fn parse_one(bytes: &[u8]) -> Option<TermEvent> {
        terminal_with(bytes).try_parse()
    }

    #[test]
    fn parses_plain_and_control_keys() {
        assert_eq!(parse_one(b"q"), Some(TermEvent::Key(Key::Char('q'))));
        assert_eq!(parse_one(b" "), Some(TermEvent::Key(Key::Char(' '))));
        assert_eq!(parse_one(b"\r"), Some(TermEvent::Key(Key::Enter)));
        assert_eq!(parse_one(b"\n"), Some(TermEvent::Key(Key::Enter)));
        assert_eq!(parse_one(b"\x7f"), Some(TermEvent::Key(Key::Backspace)));
        assert_eq!(parse_one(b"\x15"), Some(TermEvent::Key(Key::Ctrl('u'))));
        assert_eq!(parse_one(b"\x04"), Some(TermEvent::Key(Key::Ctrl('d'))));
        assert_eq!(parse_one(b"\x03"), Some(TermEvent::Key(Key::Ctrl('c'))));
        assert_eq!(
            parse_one("é".as_bytes()),
            Some(TermEvent::Key(Key::Char('é')))
        );
    }

    #[test]
    fn parses_escape_sequences() {
        assert_eq!(parse_one(b"\x1b[A"), Some(TermEvent::Key(Key::Up)));
        assert_eq!(parse_one(b"\x1b[B"), Some(TermEvent::Key(Key::Down)));
        assert_eq!(parse_one(b"\x1b[C"), Some(TermEvent::Key(Key::Right)));
        assert_eq!(parse_one(b"\x1b[D"), Some(TermEvent::Key(Key::Left)));
        assert_eq!(parse_one(b"\x1b[H"), Some(TermEvent::Key(Key::Home)));
        assert_eq!(parse_one(b"\x1b[F"), Some(TermEvent::Key(Key::End)));
        assert_eq!(parse_one(b"\x1bOA"), Some(TermEvent::Key(Key::Up)));
        assert_eq!(parse_one(b"\x1b[5~"), Some(TermEvent::Key(Key::PageUp)));
        assert_eq!(parse_one(b"\x1b[6~"), Some(TermEvent::Key(Key::PageDown)));
        assert_eq!(parse_one(b"\x1b[3~"), Some(TermEvent::Key(Key::Delete)));
        assert_eq!(parse_one(b"\x1b[1;5C"), Some(TermEvent::Key(Key::Right)));
    }

    #[test]
    fn parses_sgr_mouse() {
        assert_eq!(
            parse_one(b"\x1b[<0;10;6M"),
            Some(TermEvent::MouseDown { x: 9, y: 5 })
        );
        assert_eq!(
            parse_one(b"\x1b[<65;10;6M"),
            Some(TermEvent::MouseScroll { down: true })
        );
        assert_eq!(
            parse_one(b"\x1b[<64;10;6M"),
            Some(TermEvent::MouseScroll { down: false })
        );
        assert_eq!(parse_one(b"\x1b[<0;10;6m"), Some(TermEvent::Unknown));
    }

    #[test]
    fn incomplete_sequences_wait() {
        assert_eq!(parse_one(b"\x1b[5"), None);
        assert_eq!(parse_one(b"\x1bO"), None);
        assert_eq!(parse_one(&[0xc3]), None, "truncated UTF-8 waits");
        assert_eq!(parse_one(b"\x1b"), None, "lone Esc waits out grace");
    }

    #[test]
    fn drains_multiple_events_in_order() {
        let mut term = terminal_with(b"jq\x1b[A");
        assert_eq!(term.try_parse(), Some(TermEvent::Key(Key::Char('j'))));
        assert_eq!(term.try_parse(), Some(TermEvent::Key(Key::Char('q'))));
        assert_eq!(term.try_parse(), Some(TermEvent::Key(Key::Up)));
        assert_eq!(term.try_parse(), None);
    }
}
