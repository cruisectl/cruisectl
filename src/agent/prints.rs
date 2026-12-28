//! Finds a value in a text without holding it.

use super::copy::digest;

/// An odd number with bits all over, so that each byte changes the whole sum.
const BASE: u32 = 0x0100_0193;

/// What a value is known by. Nobody can tell the value from it.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct Print {
    /// In bytes.
    length: usize,
    /// It is quickly known for each place of a long text, so only the places with the same one
    /// need the digest. It is far too short to tell anything about a login.
    sum: u32,
    digest: String,
}

impl Print {
    pub fn of(value: &[u8]) -> Self {
        Self {
            length: value.len(),
            sum: value.iter().fold(0, |sum, byte| with(sum, *byte)),
            digest: digest(value),
        }
    }

    pub fn length(&self) -> usize {
        self.length
    }

    /// As a line for [`Print::parse`].
    pub fn line(&self) -> String {
        format!("{} {} {}\n", self.length, self.sum, self.digest)
    }

    /// `None` if it isn't a whole line of ours.
    pub fn parse(line: &str) -> Option<Self> {
        let mut parts = line.strip_suffix('\n')?.split(' ');
        let print = Self {
            length: parts.next()?.parse().ok().filter(|length| *length > 0)?,
            sum: parts.next()?.parse().ok()?,
            digest: parts.next()?.into(),
        };
        // Any other line would never be found, and nobody would notice.
        let is_whole = print.digest.len() == digest(b"").len() && print.line() == line;
        is_whole.then_some(print)
    }
}

/// Where one of these values starts in the text. All of them have this length.
pub(super) fn places<'a>(
    prints: Vec<&'a Print>,
    length: usize,
    text: &'a [u8],
) -> impl Iterator<Item = usize> + 'a {
    let first = (1..length).fold(1_u32, |power, _| power.wrapping_mul(BASE));
    let mut sum = 0_u32;
    text.iter().enumerate().filter_map(move |(at, byte)| {
        if let Some(gone) = at.checked_sub(length) {
            sum = sum.wrapping_sub(u32::from(text[gone]).wrapping_mul(first));
        }
        sum = with(sum, *byte);
        let start = (at + 1).checked_sub(length)?;
        if prints.iter().all(|print| print.sum != sum) {
            return None;
        }
        let digest = digest(&text[start..=at]);
        let is_there = prints.iter().any(|print| print.digest == digest);
        is_there.then_some(start)
    })
}

fn with(sum: u32, byte: u8) -> u32 {
    sum.wrapping_mul(BASE).wrapping_add(byte.into())
}
