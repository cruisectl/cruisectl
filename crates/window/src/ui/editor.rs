//! Lets the user write a text in an editor of their own.
//!
//! The text goes through a file that only the user can read. The file stays until
//! its text is in a draft on disk, whatever happens to the editor or to us.

use std::ffi::{OsStr, OsString};
use std::io::{self, ErrorKind};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Serialize;

use crate::domain::{FoundFile, KnownText};
use crate::paths::Paths;
use crate::story_draft::{EditedPost, EditedText, EditorFile, EditorFiles};

/// Without a wish of the user, the first of these that is there.
const USUAL: [&str; 3] = ["nvim", "vim", "vi"];

#[derive(Debug, thiserror::Error)]
enum EditorError {
    #[error("Could not write a file for the editor: {}. The text is as before.", .0.kind())]
    File(io::Error),
    #[error("No editor was found. Set EDITOR to yours, such as EDITOR=nano.")]
    None,
    #[error("Could not start {program}: {}. The text is as before.", source.kind())]
    Start { program: String, source: io::Error },
    #[error("{program} ended with an error, so the text is as before.")]
    Failed { program: String },
    #[error(
        "The editor changed nothing. If it opens a window of its own, it has to wait, such as \
         code --wait."
    )]
    Unchanged,
    #[error(
        "Could not read what the editor saved, so the text is as before. It's in {}.",
        .0.display()
    )]
    Unreadable(PathBuf),
}

/// What an editor did.
#[derive(Debug, Default)]
pub struct Edited {
    /// The new text, if there is one.
    pub text: Option<String>,
    /// Holds the text until it is safe.
    pub file: Option<EditorFile>,
    /// What went wrong. If there is a text all the same, only the user knows
    /// whether it is any good.
    pub why: Option<String>,
}

impl Edited {
    fn nothing(error: &EditorError) -> Self {
        Self::failed(error.to_string())
    }

    pub fn failed(why: String) -> Self {
        Self {
            why: Some(why),
            ..Self::default()
        }
    }
}

/// What to change in the editor.
#[derive(Clone, Copy, Debug)]
pub enum What<'a> {
    /// A text of a story, which has a draft on disk.
    Story(&'a EditedText),
    /// The same for a comment.
    Post(&'a EditedPost),
    /// Any other text.
    Text(&'a str),
    /// A file that is only opened. No text comes back.
    File(&'a FoundFile),
}

#[derive(Clone, Debug)]
pub struct Editor {
    files: EditorFiles,
    /// The same for comments.
    posts: EditorFiles,
    /// Programs with their arguments, the best one first.
    commands: Vec<Vec<OsString>>,
}

impl Editor {
    /// `variable` reads one of the environment. The files go to the folder for
    /// the data of the profile.
    pub fn of_user(paths: &Paths, variable: impl Fn(&str) -> Option<OsString>) -> Self {
        let wishes = ["VISUAL", "EDITOR"].into_iter().filter_map(variable);
        let wishes = wishes.map(|text| words(&text));
        let usual = USUAL.map(|name| vec![name.into()]);
        let commands = wishes.chain(usual).filter(|words| !words.is_empty());
        Self {
            files: EditorFiles::new(paths),
            posts: EditorFiles::of_posts(paths),
            commands: commands.collect(),
        }
    }

    /// Blocks until the editor ends. It gets the terminal of this program.
    pub fn edit(&self, what: What) -> Edited {
        match what {
            What::Story(about) => self.edit_draft(&self.files, about, about.text_in(&about.input)),
            What::Post(about) => self.edit_draft(&self.posts, about, &about.input.text),
            What::Text(text) => self.edit_text(text, |_| {}),
            What::File(file) => self.view(file),
        }
    }

    /// The caller keeps the text, so the file goes unless only it has the new one. `lent`
    /// gets to know the file first, since nothing removes it if the program ends meanwhile.
    pub fn edit_text(&self, before: &str, lent: impl FnOnce(&Path)) -> Edited {
        let file = match self.files.lend_alone(before) {
            Ok(file) => file,
            Err(source) => return Edited::nothing(&EditorError::File(source)),
        };
        lent(file.path());
        let ended = self.run(file.path());
        let text = match (file.read(), ended.is_ok()) {
            (Ok(text), _) => text,
            (Err(_), true) => {
                return Edited::nothing(&EditorError::Unreadable(file.keep()));
            }
            (Err(_), false) => before.into(),
        };
        let is_new = text != before;
        let why = match ended {
            Err(error) => Some(error),
            Ok(()) => (!is_new).then_some(EditorError::Unchanged),
        };
        Edited {
            text: is_new.then_some(text),
            file: None,
            why: why.map(|why| why.to_string()),
        }
    }

    fn edit_draft(&self, files: &EditorFiles, about: &impl Serialize, before: &str) -> Edited {
        let file = match files.lend(about, before) {
            Ok(file) => file,
            Err(source) => return Edited::nothing(&EditorError::File(source)),
        };
        let ended = self.run(file.path());
        let is_new = |text: &String| text != before;
        match (file.read(), ended) {
            // Even a broken file can hold what the user wrote.
            (Err(_), Ok(()) | Err(EditorError::Failed { .. })) => {
                Edited::nothing(&EditorError::Unreadable(file.path().into()))
            }
            (Ok(text), ended) if is_new(&text) => Edited {
                text: Some(text),
                file: Some(file),
                why: ended.err().map(|error| error.to_string()),
            },
            (read, ended) => {
                // Without a look at it, it stays.
                if let Ok(text) = read {
                    files.remove(KnownText::of(file.id, &text));
                }
                Edited::nothing(&ended.err().unwrap_or(EditorError::Unchanged))
            }
        }
    }

    /// Whatever the user does with the file there is between them and the editor.
    fn view(&self, file: &FoundFile) -> Edited {
        let mut knows_line = true;
        let ended = self.run_with(|program| {
            let words = at_line(program, file);
            knows_line = words.is_some();
            words.unwrap_or_else(|| vec![file.path.clone().into()])
        });
        let why = match ended {
            Ok(()) if knows_line || file.line == 1 => return Edited::default(),
            Ok(()) => format!(
                "cruisectl doesn't know how to tell your editor a line. It's line {}.",
                file.line
            ),
            Err(EditorError::Start { program, source }) => {
                format!("Could not start {program}: {}.", source.kind())
            }
            Err(EditorError::Failed { program }) => format!("{program} ended with an error."),
            Err(other) => other.to_string(),
        };
        Edited::failed(why)
    }

    fn run(&self, path: &Path) -> Result<(), EditorError> {
        self.run_with(|_| vec![path.into()])
    }

    /// `about` gets the name of the program and says what to open.
    fn run_with(&self, mut about: impl FnMut(&str) -> Vec<OsString>) -> Result<(), EditorError> {
        for words in &self.commands {
            let [program, arguments @ ..] = &words[..] else {
                continue;
            };
            let name = Path::new(program).file_name().unwrap_or(program);
            let program_name = name.to_string_lossy().into_owned();
            // Never through a shell, which could take a part of it for something else.
            let ended = Command::new(program)
                .args(arguments)
                .args(about(&program_name))
                .status();
            return match ended {
                Err(error) if error.kind() == ErrorKind::NotFound => continue,
                Err(source) => Err(EditorError::Start {
                    program: program_name,
                    source,
                }),
                Ok(status) if status.success() => Ok(()),
                Ok(_) => Err(EditorError::Failed {
                    program: program_name,
                }),
            };
        }
        Err(EditorError::None)
    }
}

/// How this editor opens a file at a line. `None` if nobody knows.
fn at_line(program: &str, file: &FoundFile) -> Option<Vec<OsString>> {
    let FoundFile { path, line, .. } = file;
    // Behind such a name, the line would count as the column in another file.
    let has_number = |path: &str| {
        let end = path.rsplit_once(':').map(|(_, end)| end);
        end.is_some_and(|end| end.bytes().all(|byte| byte.is_ascii_digit()))
    };
    let words = match program {
        "vi" | "vim" | "nvim" | "view" | "gvim" | "mvim" | "nano" | "pico" | "micro" | "emacs"
        | "emacsclient" | "kak" | "joe" | "jmacs" | "mcedit" | "gedit" => {
            vec![format!("+{line}"), path.clone()]
        }
        "hx" | "helix" | "zed" | "zeditor" | "subl" | "code" | "code-insiders" | "codium"
        | "vscodium" | "cursor" | "windsurf"
            if has_number(path) =>
        {
            return None;
        }
        "hx" | "helix" | "zed" | "zeditor" | "subl" => vec![format!("{path}:{line}")],
        "code" | "code-insiders" | "codium" | "vscodium" | "cursor" | "windsurf" => {
            vec!["--goto".into(), format!("{path}:{line}")]
        }
        _ => return None,
    };
    Some(words.into_iter().map(Into::into).collect())
}

/// The words of a setting such as `code --wait`. Quotes and backslashes keep
/// spaces, as in a shell, but nothing else has a meaning.
fn words(setting: &OsStr) -> Vec<OsString> {
    let mut words = Vec::new();
    let mut word: Option<Vec<u8>> = None;
    let mut quote = None;
    let mut bytes = setting.as_bytes().iter().copied();
    while let Some(byte) = bytes.next() {
        match (quote, byte) {
            (Some(open), _) if byte == open => quote = None,
            (None | Some(b'"'), b'\\') => {
                word.get_or_insert_default().extend(bytes.next());
            }
            (None, b'"' | b'\'') => {
                quote = Some(byte);
                word.get_or_insert_default();
            }
            (None, b' ' | b'\t' | b'\n') => words.extend(word.take()),
            _ => word.get_or_insert_default().push(byte),
        }
    }
    words.extend(word);
    let words = words.into_iter().filter(|word| !word.is_empty());
    words.map(OsString::from_vec).collect()
}

#[cfg(test)]
mod tests;
