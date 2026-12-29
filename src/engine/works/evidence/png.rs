//! Checks that a file is a picture through and through, as the format of PNG asks for it.
//!
//! Code of the repo may have written it, so it could carry something else under that name: words
//! for whoever reads it next, or a file of the user.

use flate2::{Crc, Decompress, FlushDecompress, Status};

/// In pixels, of a side and of all. A small file can be a picture that fills the memory of
/// whatever shows it.
const LONGEST_SIDE: u32 = 32_767;
const MOST_PIXELS: u64 = 50_000_000;
/// In bytes, of what is unpacked at once.
const PIECE: usize = 64 * 1024;
pub(super) const SIGN: &[u8] = b"\x89PNG\r\n\x1a\n";

/// The same picture without anything else that its file has. `None` if it is no PNG.
///
/// Hints for colours are left out like texts and dates, and so is a palette that nothing needs.
pub(super) fn plain(file: &[u8]) -> Option<Vec<u8>> {
    let mut parts = Parts(file.strip_prefix(SIGN)?);
    let mut plain = SIGN.to_vec();
    let first = parts.next()?;
    let header = Header::read(&first)?;
    first.add_to(&mut plain)?;
    let (mut colours, mut has_clear) = (None, false);
    let mut pixels = Pixels::of(&header)?;
    let mut is_after_pixels = false;
    loop {
        let part = parts.next()?;
        match part.kind {
            b"IDAT" => {
                // All of them stand together.
                if is_after_pixels || header.has_palette() && colours.is_none() {
                    return None;
                }
                pixels.unpack(part.data)?;
                part.add_to(&mut plain)?;
                continue;
            }
            b"PLTE" => {
                if pixels.has_begun || colours.is_some() || has_clear {
                    return None;
                }
                colours = Some(header.colours_in(part.data)?);
                if header.has_palette() {
                    part.add_to(&mut plain)?;
                }
            }
            b"tRNS" => {
                if pixels.has_begun || has_clear || !header.can_be_clear(part.data, colours) {
                    return None;
                }
                has_clear = true;
                part.add_to(&mut plain)?;
            }
            b"IEND" => {
                if !part.data.is_empty() || !pixels.are_whole() {
                    return None;
                }
                part.add_to(&mut plain)?;
                return Some(plain);
            }
            // Whoever doesn't know such a part can't show the picture. The size comes only once.
            kind if kind[0].is_ascii_uppercase() => return None,
            _ => {}
        }
        is_after_pixels = pixels.has_begun;
    }
}

/// One after the other, up to the first that isn't whole.
struct Parts<'a>(&'a [u8]);

impl<'a> Iterator for Parts<'a> {
    type Item = Part<'a>;

    fn next(&mut self) -> Option<Part<'a>> {
        let (length, more) = self.0.split_first_chunk::<4>()?;
        let length = usize::try_from(u32::from_be_bytes(*length)).ok()?;
        let (kind, more) = more.split_first_chunk::<4>()?;
        let (data, _) = more.split_at_checked(length)?;
        let (whole, rest) = self.0.split_at_checked(length.checked_add(12)?)?;
        self.0 = rest;
        Some(Part { kind, data, whole })
    }
}

struct Part<'a> {
    kind: &'a [u8; 4],
    data: &'a [u8],
    /// With its length and its sum.
    whole: &'a [u8],
}

impl Part<'_> {
    /// Only with the right sum.
    fn add_to(&self, picture: &mut Vec<u8>) -> Option<()> {
        let mut sum = Crc::new();
        sum.update(self.kind);
        sum.update(self.data);
        let is_right = self.whole.ends_with(&sum.sum().to_be_bytes());
        is_right.then(|| picture.extend_from_slice(self.whole))
    }
}

struct Header {
    width: u64,
    height: u64,
    /// In bits, of each value.
    depth: u8,
    colour: u8,
    is_interlaced: bool,
}

impl Header {
    fn read(part: &Part) -> Option<Self> {
        if part.kind != b"IHDR" {
            return None;
        }
        let (width, rest) = part.data.split_first_chunk::<4>()?;
        let (height, rest) = rest.split_first_chunk::<4>()?;
        let sides = [*width, *height].map(u32::from_be_bytes);
        let [width, height] = sides.map(u64::from);
        // The two zeros are the only ways to pack and to filter that there are.
        let &[depth, colour, 0, 0, interlaced @ (0 | 1)] = rest else {
            return None;
        };
        let has_depth = match colour {
            0 => matches!(depth, 1 | 2 | 4 | 8 | 16),
            3 => matches!(depth, 1 | 2 | 4 | 8),
            2 | 4 | 6 => matches!(depth, 8 | 16),
            _ => false,
        };
        let has_size = sides.iter().all(|side| (1..=LONGEST_SIDE).contains(side));
        (has_depth && has_size && width * height <= MOST_PIXELS).then_some(Self {
            width,
            height,
            depth,
            colour,
            is_interlaced: interlaced == 1,
        })
    }

    fn has_palette(&self) -> bool {
        self.colour == 3
    }

    /// How many a palette has.
    fn colours_in(&self, palette: &[u8]) -> Option<usize> {
        let count = palette.len() / 3;
        let most = if self.has_palette() {
            1 << self.depth
        } else {
            256
        };
        let may_have = !matches!(self.colour, 0 | 4);
        let is_whole = palette.len().is_multiple_of(3) && (1..=most).contains(&count);
        (may_have && is_whole).then_some(count)
    }

    /// Whether this can say what one can see through.
    fn can_be_clear(&self, data: &[u8], colours: Option<usize>) -> bool {
        match self.colour {
            0 => data.len() == 2,
            2 => data.len() == 6,
            3 => colours.is_some_and(|count| (1..=count).contains(&data.len())),
            _ => false,
        }
    }

    /// The sizes of the pictures in it, one after the other, as bytes in a row and rows.
    fn passes(&self) -> Vec<[u64; 2]> {
        let values = match self.colour {
            2 => 3,
            4 => 2,
            6 => 4,
            _ => 1,
        };
        let bits = values * u64::from(self.depth);
        // Where each of them begins in a square of eight, and its steps.
        let all: &[[u64; 4]] = if self.is_interlaced {
            &[
                [0, 0, 8, 8],
                [4, 0, 8, 8],
                [0, 4, 4, 8],
                [2, 0, 4, 4],
                [0, 2, 2, 4],
                [1, 0, 2, 2],
                [0, 1, 1, 2],
            ]
        } else {
            &[[0, 0, 1, 1]]
        };
        let count = |all: u64, begin: u64, step: u64| all.saturating_sub(begin).div_ceil(step);
        all.iter()
            .map(|[x, y, right, down]| {
                let wide = count(self.width, *x, *right);
                [(wide * bits).div_ceil(8), count(self.height, *y, *down)]
            })
            .filter(|[row, rows]| *row > 0 && *rows > 0)
            .collect()
    }
}

/// Unpacks the pixels without keeping them.
struct Pixels {
    source: Decompress,
    /// In bytes. Each row has one more that says how it was filtered.
    size: u64,
    has_begun: bool,
    has_ended: bool,
    piece: Vec<u8>,
}

impl Pixels {
    fn of(header: &Header) -> Option<Self> {
        let sizes = header.passes().into_iter();
        let size = sizes.map(|[row, rows]| (row + 1) * rows).sum();
        (size > 0).then(|| Self {
            source: Decompress::new(true),
            size,
            has_begun: false,
            has_ended: false,
            piece: vec![0; PIECE],
        })
    }

    fn unpack(&mut self, mut packed: &[u8]) -> Option<()> {
        self.has_begun = true;
        while !packed.is_empty() {
            // Nobody would ever see what stands behind them.
            if self.has_ended {
                return None;
            }
            let (read, written) = (self.source.total_in(), self.source.total_out());
            let step = self
                .source
                .decompress(packed, &mut self.piece, FlushDecompress::None)
                .ok()?;
            let read = usize::try_from(self.source.total_in() - read).ok()?;
            self.has_ended = step == Status::StreamEnd;
            if self.source.total_out() > self.size {
                return None;
            }
            let is_stuck = read == 0 && self.source.total_out() == written && !self.has_ended;
            if is_stuck {
                return None;
            }
            packed = packed.get(read..)?;
        }
        Some(())
    }

    /// Also what was still on its way when the last piece was full.
    fn are_whole(&mut self) -> bool {
        while !self.has_ended {
            let written = self.source.total_out();
            let step = self
                .source
                .decompress(&[], &mut self.piece, FlushDecompress::None);
            self.has_ended = matches!(step, Ok(Status::StreamEnd));
            let is_over = self.source.total_out() > self.size;
            if is_over || !self.has_ended && self.source.total_out() == written {
                return false;
            }
        }
        self.has_begun && self.source.total_out() == self.size
    }
}
