//! A made-up pandoc and its files, for tests.

use flate2::Compression;
use flate2::write::DeflateEncoder;
use tempfile::TempDir;

use super::archive::{END, LIST_ENTRY, MAIN, START};
use super::{Archive, Command, Pandoc, PandocError, PandocFile, PathBuf, Write, fs};

/// A made-up Pandoc, which does what this script says.
pub struct Fake {
    pub folder: TempDir,
}

impl Fake {
    pub fn new(script: &str) -> Self {
        Self::of_version("echo pandoc 3.1.3", script)
    }

    /// `version` is what it does if it is asked for that. It has a presentation with one
    /// slide in its folder.
    pub fn of_version(version: &str, script: &str) -> Self {
        let script = format!("[ \"$1\" = --version ] && {{ {version}; exit; }}\n{script}");
        let folder = TempDir::new().expect("a folder");
        // Written by another program: a test beside this one can start a program while we
        // write, and as long as that has our file open, nobody can run it.
        let written = Command::new("/bin/sh")
            .args([
                "-c",
                "printf '%s' \"$1\" > \"$2\" && chmod 755 \"$2\"",
                "sh",
            ])
            .arg(format!("#!/bin/sh\n{script}\n"))
            .arg(folder.path().join("pandoc"))
            .status();
        assert!(written.expect("a shell").success());
        let fake = Self { folder };
        fs::write(fake.path("made"), one_slide()).expect("write");
        fake
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    pub fn read(&self, name: &str) -> String {
        fs::read_to_string(self.path(name)).expect("a file of the program")
    }

    /// `$HOME` is the folder of the program, so that it can leave notes there.
    pub fn pandoc(&self) -> Pandoc {
        let folder = self.folder.path().as_os_str().to_owned();
        let mut path = folder.clone();
        path.push(":/usr/bin:/bin");
        Pandoc::of_system(move |name| match name {
            "PATH" => Some(path.clone()),
            "HOME" => Some(folder.clone()),
            "XDG_DATA_HOME" => None,
            _ => Some("secret".into()),
        })
    }

    pub fn make(&self) -> Result<PandocFile, PandocError> {
        self.pandoc().powerpoint("# Sprint 42\n".into(), None)
    }
}

/// What gives the presentation of a [`Fake`].
pub const MADE: &str = "cat \"$HOME/made\"";

/// The presentation of a [`Fake`].
pub fn one_slide() -> Vec<u8> {
    presentation(1, 1)
}

/// An archive with these parts, packed or as they are.
pub fn archive(parts: &[(&str, &[u8])], is_packed: bool) -> Vec<u8> {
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
pub fn presentation(slides: usize, listed: usize) -> Vec<u8> {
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

pub fn shows(bytes: &[u8]) -> Option<bool> {
    Archive::open(bytes)?.shows_its_slides()
}
