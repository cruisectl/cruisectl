//! Looks into a presentation. It is a zip archive, and what we want to know is in its
//! list of parts and in one of them.

use std::io::Read;

use flate2::read::DeflateDecoder;

/// How every one begins that has something in it.
pub(super) const START: &[u8] = b"PK\x03\x04";
/// This part lists the slides. A template has it too, but a Word file or a sheet doesn't.
const MAIN: &str = "ppt/presentation.xml";
const LIST_ENTRY: &[u8] = b"PK\x01\x02";
const END: &[u8] = b"PK\x05\x06";
const LENGTH_OF_END: usize = 22;
const LONGEST_COMMENT: usize = 0xffff;
/// In bytes. A real one has some thousand, and a small archive can hold a huge part.
const LARGEST_MAIN: u64 = 16 * 1024 * 1024;

pub(super) struct Archive<'a> {
    bytes: &'a [u8],
    parts: Vec<Part>,
}

struct Part {
    name: Vec<u8>,
    is_packed: bool,
    length: usize,
    /// Where its own head begins.
    at: usize,
}

impl<'a> Archive<'a> {
    /// `None` if the list of its parts can't be read.
    pub fn open(bytes: &'a [u8]) -> Option<Self> {
        let earliest = bytes.len().saturating_sub(LENGTH_OF_END + LONGEST_COMMENT);
        let tail = &bytes[earliest..];
        let mut places = tail.windows(END.len());
        let end = earliest + places.rposition(|four| four == END)?;
        let count = short(bytes, end + 10)?;
        let mut at = long(bytes, end + 16)?;
        let mut parts = Vec::new();
        for _ in 0..count {
            if part_of(bytes, at, LIST_ENTRY.len())? != LIST_ENTRY {
                return None;
            }
            let name = short(bytes, at + 28)?;
            let others = short(bytes, at + 30)? + short(bytes, at + 32)?;
            parts.push(Part {
                name: part_of(bytes, at + 46, name)?.to_vec(),
                is_packed: match short(bytes, at + 10)? {
                    0 => false,
                    8 => true,
                    _ => return None,
                },
                length: long(bytes, at + 20)?,
                at: long(bytes, at + 42)?,
            });
            at += 46 + name + others;
        }
        Some(Self { bytes, parts })
    }

    pub fn is_powerpoint(&self) -> bool {
        self.parts.iter().any(|part| part.name == MAIN.as_bytes())
    }

    /// Whether `PowerPoint` finds every slide in it. A slide that isn't in the list is lost
    /// for whoever opens the file. `None` if that can't be read.
    pub fn shows_its_slides(&self) -> Option<bool> {
        let made = self.parts.iter().filter(|part| part.is_slide()).count();
        let main = self.read(MAIN)?;
        let main = String::from_utf8_lossy(&main);
        let listed = main.split('<').filter(|tag| is_listed_slide(tag)).count();
        Some(made > 0 && listed >= made)
    }

    fn read(&self, name: &str) -> Option<Vec<u8>> {
        let part = self
            .parts
            .iter()
            .find(|part| part.name == name.as_bytes())?;
        let before = short(self.bytes, part.at + 26)? + short(self.bytes, part.at + 28)?;
        let packed = part_of(self.bytes, part.at + 30 + before, part.length)?;
        if !part.is_packed {
            return Some(packed.to_vec());
        }
        let mut text = Vec::new();
        let mut unpacked = DeflateDecoder::new(packed).take(LARGEST_MAIN);
        unpacked.read_to_end(&mut text).ok()?;
        Some(text)
    }
}

impl Part {
    /// Such as `ppt/slides/slide1.xml`, but not `ppt/slides/_rels/slide1.xml.rels`.
    fn is_slide(&self) -> bool {
        self.name.starts_with(b"ppt/slides/slide")
    }
}

/// Such as `p:sldId id="256" r:id="rId2"/>`. The sections of a template name slides as
/// well, but without the second one.
fn is_listed_slide(tag: &str) -> bool {
    let (name, rest) = tag.split_once(char::is_whitespace).unwrap_or((tag, ""));
    let name = name.split_once(':').map_or(name, |(_, name)| name);
    name == "sldId" && rest.contains(":id=")
}

fn part_of(bytes: &[u8], at: usize, length: usize) -> Option<&[u8]> {
    bytes.get(at..at.checked_add(length)?)
}

fn short(bytes: &[u8], at: usize) -> Option<usize> {
    let two = part_of(bytes, at, 2)?.try_into().ok()?;
    Some(u16::from_le_bytes(two).into())
}

fn long(bytes: &[u8], at: usize) -> Option<usize> {
    let four = part_of(bytes, at, 4)?.try_into().ok()?;
    usize::try_from(u32::from_le_bytes(four)).ok()
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Write as _;

    use flate2::Compression;
    use flate2::write::DeflateEncoder;

    use super::*;

    /// An archive with these parts, packed or as they are.
    pub(crate) fn archive(parts: &[(&str, &[u8])], is_packed: bool) -> Vec<u8> {
        let two = |number: usize| u16::try_from(number).expect("small").to_le_bytes();
        let four = |number: usize| u32::try_from(number).expect("small").to_le_bytes();
        let (mut bytes, mut list) = (Vec::new(), Vec::new());
        for (name, content) in parts {
            let at = bytes.len();
            let mut data = content.to_vec();
            if is_packed {
                let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
                encoder.write_all(content).expect("pack");
                data = encoder.finish().expect("pack");
            }
            let mut crc = flate2::Crc::new();
            crc.update(content);
            let head = [
                &two(20)[..],
                &two(0),
                &two(if is_packed { 8 } else { 0 }),
                &four(0),
                &crc.sum().to_le_bytes(),
                &four(data.len()),
                &four(content.len()),
                &two(name.len()),
            ]
            .concat();
            // Behind each name can be more, and not the same at both places.
            let (more, others, note) = (b"more", b"others", b"a note");
            bytes.extend([START, &head, &two(more.len()), name.as_bytes(), more, &data].concat());
            let lengths = [two(others.len()), two(note.len())].concat();
            list.extend([LIST_ENTRY, &two(20), &head, &lengths, &two(0), &two(0)].concat());
            list.extend([&four(0)[..], &four(at), name.as_bytes(), others, note].concat());
        }
        let count = two(parts.len());
        let (length, at) = (four(list.len()), four(bytes.len()));
        bytes.extend(list);
        bytes.extend([END, &two(0), &two(0), &count, &count, &length, &at, &two(0)].concat());
        bytes
    }

    /// A presentation with so many slides, of which only some are in its list.
    pub(crate) fn presentation(slides: usize, listed: usize) -> Vec<u8> {
        let entry = |at: usize| format!("<p:sldId id=\"{}\" r:id=\"rId{at}\"/>", 255 + at);
        let entries: String = (1..=listed).map(entry).collect();
        // Each presentation has a master, and `PowerPoint` writes its sections like that.
        let main = format!(
            "<p:presentation><p:sldMasterIdLst><p:sldMasterId id=\"1\" r:id=\"rId9\"/>\
             </p:sldMasterIdLst><p:sldIdLst>{entries}</p:sldIdLst>\
             <p14:sldIdLst><p14:sldId id=\"256\"/><p14:sldId id=\"257\"/></p14:sldIdLst>\
             </p:presentation>"
        );
        let mut parts = vec![(MAIN.to_string(), main)];
        for at in 1..=slides {
            parts.push((format!("ppt/slides/slide{at}.xml"), "<p:sld/>".into()));
            parts.push((
                format!("ppt/slides/_rels/slide{at}.xml.rels"),
                "<a/>".into(),
            ));
        }
        let parts = parts.iter().map(|(name, text)| (&**name, text.as_bytes()));
        archive(&parts.collect::<Vec<_>>(), true)
    }

    fn shows(bytes: &[u8]) -> Option<bool> {
        Archive::open(bytes)?.shows_its_slides()
    }

    #[test]
    fn a_slide_that_is_not_in_the_list_is_lost() {
        assert_eq!(shows(&presentation(3, 3)), Some(true));
        assert_eq!(shows(&presentation(3, 2)), Some(false));
        assert_eq!(shows(&presentation(1, 0)), Some(false));
        assert_eq!(shows(&presentation(0, 0)), Some(false));
    }

    #[test]
    fn parts_that_are_not_packed_can_be_read() {
        let main = b"<p:sldId id=\"256\" r:id=\"rId2\"/>";
        let parts = [(MAIN, &main[..]), ("ppt/slides/slide1.xml", b"<p:sld/>")];
        assert_eq!(shows(&archive(&parts, false)), Some(true));
    }

    #[test]
    fn only_a_presentation_is_powerpoint() {
        let is_powerpoint = |bytes: &[u8]| Archive::open(bytes).map(|it| it.is_powerpoint());
        assert_eq!(is_powerpoint(&presentation(0, 0)), Some(true));
        let word = archive(&[("word/document.xml", b"<w:document/>")], true);
        assert_eq!(is_powerpoint(&word), Some(false));
        assert_eq!(shows(&word), None);
        assert_eq!(is_powerpoint(b"PK\x03\x04 and nothing else"), None);
        // Then the names in the list are no names.
        let mut damaged = archive(&[("a", b"b")], false);
        let mut places = damaged.windows(LIST_ENTRY.len());
        let list = places.position(|four| four == LIST_ENTRY).expect("a list");
        damaged[list] = b'X';
        assert_eq!(is_powerpoint(&damaged), None);
    }

    /// It comes from another program, so nothing in it can be relied on.
    #[test]
    fn a_damaged_archive_is_no_crash() {
        let whole = presentation(2, 2);
        for length in 0..whole.len() {
            shows(&whole[..length]);
            shows(&whole[length..]);
        }
        for at in 0..whole.len() {
            for value in [0, 0xff] {
                let mut damaged = whole.clone();
                damaged[at] = value;
                shows(&damaged);
            }
        }
    }
}
