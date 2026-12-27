//! What a stream of the kind `exec` carries (ADR 0206): one command, its input, and its output and its errors apart, until its exit code. Both
//! ways it is parts, one after the other: a letter, the length in four bytes (big endian), and that many bytes.

use std::collections::VecDeque;

/// The kind of the stream. It needs the control scope, as a terminal does.
pub const EXEC_KIND: &str = "exec";
/// On the local channel, the same on another computer of the account: `exec:<its id>`.
pub const EXEC_ON: &str = "exec:";
/// The credit of this kind, each way: what a build brings back crosses an ocean, and a small window would wait for it at every step.
pub const EXEC_WINDOW: u32 = 1024 * 1024;
/// The longest part. A command has the whole script of a task in it.
pub const PART_MOST: usize = 256 * 1024;
/// The letter and the length.
pub const HEAD: usize = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    /// The first one: what `sh -c` is given.
    Run(String),
    In(Vec<u8>),
    /// There is no more input.
    InEnds,
    Out(Vec<u8>),
    Err(Vec<u8>),
    /// The last one.
    Ends(i32),
}

impl Part {
    pub fn encode(&self) -> Vec<u8> {
        let code;
        let (letter, body): (u8, &[u8]) = match self {
            Part::Run(line) => (b'r', line.as_bytes()),
            Part::In(b) => (b'i', b),
            Part::InEnds => (b'z', &[]),
            Part::Out(b) => (b'o', b),
            Part::Err(b) => (b'e', b),
            Part::Ends(n) => {
                code = n.to_be_bytes();
                (b'x', &code)
            }
        };
        let mut all = Vec::with_capacity(HEAD + body.len());
        all.push(letter);
        all.extend(u32::try_from(body.len()).unwrap_or(u32::MAX).to_be_bytes());
        all.extend(body);
        all
    }
}

/// What came and is not a whole part yet.
#[derive(Debug, Default)]
pub struct Parts(VecDeque<u8>);

/// What came is not of this protocol: the stream is of no more use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Garbled;

impl Parts {
    pub fn push(&mut self, bytes: &[u8]) {
        self.0.extend(bytes);
    }

    /// The next whole part. `None`: more has to come.
    pub fn next(&mut self) -> Result<Option<Part>, Garbled> {
        let Some(&letter) = self.0.front().filter(|_| self.0.len() >= HEAD) else { return Ok(None) };
        let long = self.0.iter().skip(1).take(4).fold(0usize, |n, b| n << 8 | usize::from(*b));
        if long > PART_MOST {
            return Err(Garbled);
        }
        if self.0.len() < HEAD + long {
            return Ok(None);
        }
        let body: Vec<u8> = self.0.drain(..HEAD + long).skip(HEAD).collect();
        Ok(Some(match letter {
            b'r' => Part::Run(String::from_utf8(body).map_err(|_| Garbled)?),
            b'i' => Part::In(body),
            b'z' if body.is_empty() => Part::InEnds,
            b'o' => Part::Out(body),
            b'e' => Part::Err(body),
            b'x' => Part::Ends(i32::from_be_bytes(body.try_into().map_err(|_| Garbled)?)),
            _ => return Err(Garbled),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_come_back_as_they_went_however_they_are_cut() {
        let all = [
            Part::Run("printf ã\nexit 3".into()),
            Part::In((0..=255).collect()),
            Part::InEnds,
            Part::Out(vec![7; PART_MOST]),
            Part::Err(vec![]),
            Part::Ends(-1),
        ];
        let bytes: Vec<u8> = all.iter().flat_map(Part::encode).collect();
        for cut in [1, 4, 5, 6, 4096, bytes.len()] {
            let (mut parts, mut got) = (Parts::default(), Vec::new());
            for piece in bytes.chunks(cut) {
                parts.push(piece);
                while let Some(part) = parts.next().unwrap() {
                    got.push(part);
                }
            }
            assert_eq!(got, all, "in pieces of {cut}");
        }
    }

    #[test]
    fn what_is_too_long_or_not_of_it_is_refused_before_it_is_kept() {
        for bad in [&[b'o', 0xff, 0, 0, 0][..], b"?\0\0\0\0", b"z\0\0\0\x01a", b"x\0\0\0\x01a", &[b'r', 0, 0, 0, 1, 0xff]] {
            let mut parts = Parts::default();
            parts.push(bad);
            assert_eq!(parts.next(), Err(Garbled), "{bad:?}");
        }
    }
}
