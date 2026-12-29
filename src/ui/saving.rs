//! Writes a file for the user, whose name they chose.

use std::borrow::Cow;
use std::fmt;
use std::fs::File;
use std::io::{ErrorKind, Read as _};
use std::path::{Path, PathBuf};

use uuid::Uuid;

use crate::domain::slides::{AgentsOnSlides, Deck};
use crate::files::{is_missing, replace, replace_if};
use crate::pandoc::{Pandoc, PandocError};
use crate::ui::text::clean;

/// What a report is written as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Markdown,
    Csv,
}

impl Format {
    pub fn ending(self) -> &'static str {
        match self {
            Self::Markdown => "md",
            Self::Csv => "csv",
        }
    }

    /// As the name of the file says.
    pub fn of(file: &Path) -> Option<Self> {
        let ending = file.extension()?.to_str()?;
        let mut all = [Self::Markdown, Self::Csv].into_iter();
        all.find(|format| format.ending().eq_ignore_ascii_case(ending))
    }
}

/// What slides are written as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlidesFormat {
    Markdown,
    PowerPoint,
}

impl SlidesFormat {
    pub fn ending(self) -> &'static str {
        match self {
            Self::Markdown => "md",
            Self::PowerPoint => "pptx",
        }
    }

    /// As the name of the file says.
    pub fn of(file: &Path) -> Option<Self> {
        let ending = file.extension()?.to_str()?;
        let mut all = [Self::Markdown, Self::PowerPoint].into_iter();
        all.find(|format| format.ending().eq_ignore_ascii_case(ending))
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct NewFile {
    pub path: PathBuf,
    /// Empty for a presentation, which is only made while it is saved.
    pub text: String,
    pub about: FileAbout,
    /// Whether the user wants it in the place of the one that is there.
    pub replaces: bool,
}

/// What to tell the user once it is written.
#[derive(Clone, PartialEq, Eq)]
pub enum FileAbout {
    Report {
        /// Whether it lacks what a client needn't see.
        for_client: bool,
        /// The hours in it that the user has entered.
        hours: Vec<Uuid>,
    },
    /// The same page as an AI and the user wrote it, by the ID of the text.
    ReportText {
        for_client: bool,
        id: Uuid,
    },
    Slides(Box<SlidesInFile>),
}

#[derive(Clone, PartialEq, Eq)]
pub struct SlidesInFile {
    /// What was dropped from it was chosen, but doesn't count as finished now.
    pub deck: Deck,
    pub agents: AgentsOnSlides,
    pub format: SlidesFormat,
    /// The file with the look that a presentation gets.
    pub template: Option<PathBuf>,
}

impl SlidesInFile {
    /// Those that a program can't find, whatever folder it starts in.
    fn missing_pictures(&self) -> Vec<PathBuf> {
        let pictures = self
            .deck
            .slides
            .iter()
            .filter_map(|slide| slide.picture.as_ref());
        let pictures = pictures.map(PathBuf::from);
        let is_missing = |path: &PathBuf| !(path.is_absolute() && path.is_file());
        pictures.filter(is_missing).collect()
    }

    /// The bytes of a `PowerPoint` file. Pictures that aren't there would stop Pandoc, and
    /// those that `PowerPoint` doesn't know would make it call the file damaged.
    fn presentation(&self, pandoc: &Pandoc) -> Result<(Vec<u8>, SavedGaps), PandocError> {
        let mut gaps = SavedGaps {
            missing: self.missing_pictures(),
            ..SavedGaps::default()
        };
        let mut deck = self.deck.clone();
        for slide in &mut deck.slides {
            let Some(picture) = slide.picture.take().map(PathBuf::from) else {
                continue;
            };
            if gaps.missing.contains(&picture) {
                continue;
            }
            if is_for_powerpoint(&picture) {
                slide.picture = Some(picture.to_string_lossy().into_owned());
            } else {
                gaps.unfit.push(picture);
            }
        }
        let made = pandoc.powerpoint(deck.markdown(self.agents), self.template.as_deref())?;
        gaps.layouts = made.missing_layouts;
        Ok((made.bytes, gaps))
    }
}

/// Whether it surely is a picture that `PowerPoint` shows. Pandoc goes by the name and never
/// looks inside.
fn is_for_powerpoint(picture: &Path) -> bool {
    let ending = picture.extension().and_then(|ending| ending.to_str());
    let is_known = |ending: &str| {
        let mut all = ["png", "jpg", "jpeg", "gif"].into_iter();
        all.any(|known| known.eq_ignore_ascii_case(ending))
    };
    let mut start = Vec::new();
    let read = File::open(picture).and_then(|file| file.take(8).read_to_end(&mut start));
    let begins: [&[u8]; 3] = [b"\x89PNG\r\n\x1a\n", b"\xff\xd8\xff", b"GIF8"];
    ending.is_some_and(is_known)
        && read.is_ok()
        && begins.iter().any(|begin| start.starts_with(begin))
}

/// The text can be long, and it is nobody's business.
impl fmt::Debug for NewFile {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.debug_struct("NewFile")
            .field("path", &self.path)
            .field("length", &self.text.len())
            .field("replaces", &self.replaces)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SavedFile {
    Done,
    /// The file is there, but not as the user wants it.
    WithGaps(SavedGaps),
    /// Nothing can make a presentation here, for this reason.
    NeedsPandoc(String),
    /// There is another one, which stays as it is.
    /// If its name is a link, this is the file that it leads to.
    IsThere(Option<PathBuf>),
}

/// What a file of slides lacks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SavedGaps {
    /// These pictures aren't there.
    pub missing: Vec<PathBuf>,
    /// `PowerPoint` can't show these.
    pub unfit: Vec<PathBuf>,
    /// The template has no layouts with these names.
    pub layouts: Vec<&'static str>,
}

/// Only the user can read it, and it is never there in half. The error is for the user.
pub fn save(file: &NewFile, pandoc: &Pandoc) -> Result<SavedFile, String> {
    let NewFile {
        path,
        text,
        replaces,
        ..
    } = file;
    let shown = clean(&path.to_string_lossy());
    if path.is_dir() {
        return Err(format!("{shown} is a folder. Choose another name."));
    }
    if !replaces && !is_missing(path) {
        return Ok(SavedFile::IsThere(behind(path)));
    }
    let (bytes, gaps) = match &file.about {
        FileAbout::Report { .. } | FileAbout::ReportText { .. } => {
            (Cow::from(text.as_bytes()), SavedGaps::default())
        }
        FileAbout::Slides(slides) => match slides.format {
            SlidesFormat::Markdown => {
                let missing = slides.missing_pictures();
                let gaps = SavedGaps {
                    missing,
                    ..SavedGaps::default()
                };
                (Cow::from(text.as_bytes()), gaps)
            }
            SlidesFormat::PowerPoint => match slides.presentation(pandoc) {
                Ok((bytes, gaps)) => (bytes.into(), gaps),
                Err(error) if error.is_about_program() => {
                    return Ok(SavedFile::NeedsPandoc(error.to_string()));
                }
                Err(error) => return Err(error.to_string()),
            },
        },
    };
    let written = if *replaces {
        replace(path, bytes).map(|()| true)
    } else {
        // Somebody else can have made one in the meantime.
        replace_if(path, bytes, || Ok(is_missing(path)))
    };
    let folder = path.parent().unwrap_or(Path::new("/"));
    let folder = clean(&folder.to_string_lossy());
    match written {
        Ok(true) if gaps == SavedGaps::default() => Ok(SavedFile::Done),
        Ok(true) => Ok(SavedFile::WithGaps(gaps)),
        Ok(false) => Ok(SavedFile::IsThere(behind(path))),
        Err(error) => Err(match error.kind() {
            ErrorKind::NotFound => {
                format!("The folder {folder} isn't there. Create it or choose another one.")
            }
            ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => {
                format!("You can't write in {folder}. Choose another folder.")
            }
            kind => format!("{shown} could not be saved: {kind}."),
        }),
    }
}

/// A link that leads nowhere has nothing behind it, so it is a file like others.
fn behind(path: &Path) -> Option<PathBuf> {
    path.is_symlink().then(|| path.canonicalize().ok())?
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use tempfile::TempDir;

    use super::*;
    use crate::domain::StoryKey;
    use crate::domain::report::StoryLine;
    use crate::domain::slides::Slide;
    use crate::pandoc::tests::{Fake, MADE, one_slide};

    /// Where Pandoc isn't installed.
    fn nothing() -> Pandoc {
        Pandoc::of_system(|_| None)
    }

    fn file(folder: &TempDir, name: &str) -> NewFile {
        NewFile {
            path: folder.path().join(name),
            text: "# 2026-12-01\n".into(),
            about: FileAbout::Report {
                for_client: false,
                hours: Vec::new(),
            },
            replaces: false,
        }
    }

    #[test]
    fn a_new_file_is_only_for_its_owner() {
        let folder = TempDir::new().expect("a folder");
        let file = file(&folder, "week.md");

        assert_eq!(save(&file, &nothing()), Ok(SavedFile::Done));

        assert_eq!(fs::read_to_string(&file.path).expect("read"), file.text);
        let mode = file.path.metadata().expect("metadata").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(fs::read_dir(folder.path()).expect("list").count(), 1);
    }

    #[test]
    fn another_file_is_only_replaced_if_the_user_wants_it() {
        let folder = TempDir::new().expect("a folder");
        let new = file(&folder, "week.md");
        fs::write(&new.path, "mine").expect("write");

        assert_eq!(save(&new, &nothing()), Ok(SavedFile::IsThere(None)));
        assert_eq!(fs::read_to_string(&new.path).expect("read"), "mine");

        let wanted = NewFile {
            replaces: true,
            ..new
        };
        assert_eq!(save(&wanted, &nothing()), Ok(SavedFile::Done));
        assert_eq!(fs::read_to_string(&wanted.path).expect("read"), wanted.text);
    }

    #[test]
    fn a_link_that_leads_nowhere_is_a_file_too() {
        let folder = TempDir::new().expect("a folder");
        let new = file(&folder, "week.md");
        std::os::unix::fs::symlink("nowhere", &new.path).expect("link");

        assert_eq!(save(&new, &nothing()), Ok(SavedFile::IsThere(None)));
    }

    #[test]
    fn a_link_to_a_file_says_where_it_leads() {
        let folder = TempDir::new().expect("a folder");
        let shared = folder.path().canonicalize().expect("a path").join("shared");
        fs::create_dir(&shared).expect("a folder");
        let behind = shared.join("week.md");
        fs::write(&behind, "mine").expect("write");
        let new = file(&folder, "week.md");
        std::os::unix::fs::symlink("shared/week.md", &new.path).expect("link");

        assert_eq!(
            save(&new, &nothing()),
            Ok(SavedFile::IsThere(Some(behind.clone())))
        );
        assert_eq!(fs::read_to_string(&behind).expect("read"), "mine");
    }

    #[test]
    fn a_folder_that_isnt_there_is_named() {
        let folder = TempDir::new().expect("a folder");
        let why = save(&file(&folder, "old/week.md"), &nothing()).expect_err("no folder");
        let old = folder.path().join("old");
        let expected = format!("The folder {} isn't there.", old.display());
        assert!(why.starts_with(&expected), "{why}");
        assert!(!old.exists());
    }

    #[test]
    fn a_folder_is_never_replaced() {
        let folder = TempDir::new().expect("a folder");
        fs::create_dir(folder.path().join("week.md")).expect("a folder");
        for replaces in [false, true] {
            let new = NewFile {
                replaces,
                ..file(&folder, "week.md")
            };
            let why = save(&new, &nothing()).expect_err("a folder");
            assert!(why.contains("is a folder"), "{why}");
        }
    }

    /// One slide for each picture, in a file with this name.
    fn slides(folder: &TempDir, name: &str, pictures: &[Option<&Path>]) -> NewFile {
        let slide = |picture: Option<&Path>| Slide {
            story: StoryLine {
                key: StoryKey("PAY-1".into()),
                title: None,
                link: None,
            },
            better: "Refunds".into(),
            for_whom: String::new(),
            details: Vec::new(),
            picture: picture.map(|path| path.to_string_lossy().into_owned()),
            show: String::new(),
            prs: Vec::new(),
            by_agent: false,
        };
        let path = folder.path().join(name);
        NewFile {
            about: FileAbout::Slides(Box::new(SlidesInFile {
                deck: Deck {
                    title: "Sprint 42".into(),
                    goal: None,
                    slides: pictures.iter().copied().map(slide).collect(),
                    also: Vec::new(),
                    next: Vec::new(),
                    unknown: Vec::new(),
                    dropped: Vec::new(),
                    unread: Vec::new(),
                },
                agents: AgentsOnSlides::Named,
                format: SlidesFormat::of(&path).expect("a format"),
                template: None,
            })),
            ..file(folder, name)
        }
    }

    /// Who shows the slides starts in another folder.
    #[test]
    fn a_picture_that_isnt_there_is_named_and_the_slides_are_saved() {
        let folder = TempDir::new().expect("a folder");
        let here = folder.path().join("here.png");
        fs::write(&here, "a picture").expect("write");
        let gone = folder.path().join("gone.png");
        let saved = |name: &str, pictures: &[Option<&Path>]| {
            let new = slides(&folder, name, pictures);
            let saved = save(&new, &nothing());
            assert!(new.path.is_file(), "{name}");
            saved
        };

        assert_eq!(saved("a.md", &[None, Some(&here)]), Ok(SavedFile::Done));
        // It is there for these tests, but not for who shows the slides.
        let near = Path::new("Cargo.toml");
        assert!(near.is_file());
        let gaps = SavedGaps {
            missing: vec![gone.clone(), near.into()],
            ..SavedGaps::default()
        };
        assert_eq!(
            saved("b.md", &[Some(&gone), Some(&here), Some(near)]),
            Ok(SavedFile::WithGaps(gaps))
        );
    }

    /// Pandoc would give up because of the first one that is missing, and take the others
    /// as they are, so that `PowerPoint` calls the whole file damaged.
    #[test]
    fn powerpoint_only_gets_pictures_that_it_can_show() {
        let folder = TempDir::new().expect("a folder");
        let add = |name: &str, start: &[u8]| {
            let path = folder.path().join(name);
            fs::write(&path, start).expect("write");
            path
        };
        let good = [
            add("a.png", b"\x89PNG\r\n\x1a\n..."),
            add("b.JPG", b"\xff\xd8\xff..."),
            add("c.jpeg", b"\xff\xd8\xff..."),
            add("d.gif", b"GIF89a..."),
        ];
        let bad = [
            add("empty.png", b""),
            add("page.png", b"<html>"),
            add("drawing.svg", b"<svg"),
            add("photo.webp", b"RIFF....WEBP"),
            add("other-name.txt", b"\x89PNG\r\n\x1a\n..."),
        ];
        let gone = folder.path().join("gone.png");
        let all = good.iter().chain(&bad).chain([&gone]);
        let all: Vec<_> = all.map(|path| Some(path.as_path())).collect();

        let pandoc = Fake::new(&format!("cat > \"$HOME/slides\"\n{MADE}"));
        let new = slides(&folder, "demo.pptx", &all);
        let gaps = SavedGaps {
            missing: vec![gone.clone()],
            unfit: bad.to_vec(),
            layouts: Vec::new(),
        };
        assert_eq!(save(&new, &pandoc.pandoc()), Ok(SavedFile::WithGaps(gaps)));
        assert_eq!(fs::read(&new.path).expect("read"), one_slide());
        let markdown = pandoc.read("slides");
        assert_eq!(markdown.matches("# Refunds").count(), all.len());
        let pictures: Vec<_> = markdown.lines().filter(|x| x.starts_with("![")).collect();
        let expected = good.map(|path| format!("![]({})", path.display()));
        assert_eq!(pictures, expected);
    }

    #[test]
    fn a_presentation_only_names_agents_if_the_user_wants_it() {
        let folder = TempDir::new().expect("a folder");
        let pandoc = Fake::new(&format!("cat > \"$HOME/slides\"\n{MADE}"));
        for (name, agents) in [
            ("a.pptx", AgentsOnSlides::Named),
            ("b.pptx", AgentsOnSlides::LeftOut),
        ] {
            let mut new = slides(&folder, name, &[None]);
            let FileAbout::Slides(about) = &mut new.about else {
                panic!("no slides")
            };
            about.deck.slides[0].by_agent = true;
            about.agents = agents;
            assert_eq!(save(&new, &pandoc.pandoc()), Ok(SavedFile::Done));
            let names_them = pandoc.read("slides").contains("agent");
            assert_eq!(names_them, agents == AgentsOnSlides::Named, "{name}");
        }
    }

    #[test]
    fn a_failed_run_leaves_the_old_file() {
        let folder = TempDir::new().expect("a folder");
        let new = NewFile {
            replaces: true,
            ..slides(&folder, "demo.pptx", &[None])
        };
        fs::write(&new.path, "mine").expect("write");
        let pandoc = Fake::new("echo 'pandoc: no' >&2; exit 1");
        let why = "Pandoc could not make the file: no";
        assert_eq!(save(&new, &pandoc.pandoc()), Err(why.into()));
        let needs = "PowerPoint needs Pandoc, and it isn't installed";
        assert_eq!(
            save(&new, &nothing()),
            Ok(SavedFile::NeedsPandoc(needs.into()))
        );
        assert_eq!(fs::read_to_string(&new.path).expect("read"), "mine");
        assert_eq!(fs::read_dir(folder.path()).expect("list").count(), 1);
    }

    /// The question comes at once, and the program only runs after the answer.
    #[test]
    fn a_presentation_that_is_there_is_asked_about_first() {
        let folder = TempDir::new().expect("a folder");
        let new = slides(&folder, "demo.pptx", &[None]);
        fs::write(&new.path, "mine").expect("write");
        let pandoc = Fake::new(&format!("touch \"$HOME/ran\"\n{MADE}"));
        assert_eq!(save(&new, &pandoc.pandoc()), Ok(SavedFile::IsThere(None)));
        assert!(!pandoc.path("ran").exists());
    }

    /// Pandoc can take a while, and by then somebody else can have made one.
    #[test]
    fn a_file_that_comes_while_pandoc_runs_is_asked_about() {
        let folder = TempDir::new().expect("a folder");
        let new = slides(&folder, "demo.pptx", &[None]);
        let theirs = format!("echo mine > '{}'\n{MADE}", new.path.display());
        let pandoc = Fake::new(&theirs);
        assert_eq!(save(&new, &pandoc.pandoc()), Ok(SavedFile::IsThere(None)));
        assert_eq!(fs::read_to_string(&new.path).expect("read"), "mine\n");
    }

    #[test]
    fn the_template_of_the_user_is_used_and_what_it_lacks_is_named() {
        let folder = TempDir::new().expect("a folder");
        let template = folder.path().join("look.pptx");
        fs::write(&template, one_slide()).expect("write");
        let warning = "echo 'no layout named \"Two Content\" there' >&2";
        let pandoc = Fake::new(&format!(
            "echo \"$@\" > \"$HOME/arguments\"\n{warning}\n{MADE}"
        ));
        let mut new = slides(&folder, "demo.pptx", &[None]);
        if let FileAbout::Slides(slides) = &mut new.about {
            slides.template = Some(template.clone());
        }
        let gaps = SavedGaps {
            layouts: vec!["Two Content"],
            ..SavedGaps::default()
        };
        assert_eq!(save(&new, &pandoc.pandoc()), Ok(SavedFile::WithGaps(gaps)));
        let arguments = pandoc.read("arguments");
        assert!(
            arguments.contains(&template.display().to_string()),
            "{arguments}"
        );
    }

    #[test]
    fn the_text_stays_out_of_debug() {
        let folder = TempDir::new().expect("a folder");
        let text = format!("{:?}", file(&folder, "week.md"));
        assert!(!text.contains("2026"), "{text}");
    }
}
