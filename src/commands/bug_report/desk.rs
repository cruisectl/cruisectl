//! Lets the user look at the report, change it, and decide where it goes.

use std::io::{self, BufRead, ErrorKind, Write};
use std::path::{PathBuf, absolute};

use super::form::{EMPTY_FORM, form_with};
use crate::clean::{clean, clean_draft};
use crate::domain::pr_text::without_secrets;
use crate::files::create;
use crate::secrets::Secret;
use crate::ui::editor::Edited;
use crate::ui::terminal::copy;

const CHOICES: &str = "\
Nothing was sent. What do you want to do with the report?
  e  Change it in your editor
  c  Copy it
  s  Save it as a file
  o  Open the form for a new issue on GitHub with it
  q  Quit
Everybody can read issues. If it's about security, use the private form instead:
https://github.com/cruisectl/cruisectl/security/advisories/new";
/// The choices may have gone out of sight above a long report.
const QUESTION: &str = "e change, c copy, s save, o open the form, q quit. Letter and Enter: ";

/// The user in front of the terminal, and what is within their reach.
pub(super) struct Desk<'a> {
    pub input: &'a mut dyn BufRead,
    pub output: &'a mut dyn Write,
    pub home: Option<PathBuf>,
    /// Those that the program has got, which must not get into a report.
    pub tokens: Vec<Secret>,
    pub edit: &'a dyn Fn(&str) -> Edited,
    /// Opens a page. Returns whether that has worked, as far as anybody knows.
    pub open: &'a dyn Fn(&str) -> bool,
}

impl Desk<'_> {
    /// Shows the report and does what the user wants with it, until they quit. The text
    /// that leaves is always the last one that was shown as a whole.
    pub fn hand_over(&mut self, report: &str) -> io::Result<()> {
        let mut text = report.to_string();
        self.say(&text)?;
        self.say(CHOICES)?;
        while let Some(choice) = self.ask(QUESTION)? {
            match choice.as_str() {
                "e" => {
                    if let Some(new) = self.change(&text)? {
                        text = new;
                    }
                    if text.trim().is_empty() {
                        return self.say("The report is empty, so nothing happens.");
                    }
                }
                "c" => self.copy(&text)?,
                "s" => self.save(&text)?,
                "o" => self.open_form(&text)?,
                "q" => break,
                _ => self.say(CHOICES)?,
            }
        }
        Ok(())
    }

    /// Returns the new text once it was shown, if there is one.
    fn change(&mut self, before: &str) -> io::Result<Option<String>> {
        let edited = (self.edit)(before);
        let Some(text) = edited.text else {
            self.say(&edited.why.unwrap_or_default())?;
            return Ok(None);
        };
        if edited.why.is_some() {
            let question = "Your editor ended with an error, but the text has changed.\n\
                            Take the new one? [y/N] ";
            if !self.agrees(question)? {
                self.say("The report is as before.")?;
                return Ok(None);
            }
        }
        // As the terminal shows it, so that nothing leaves that nobody has seen.
        let text = clean_draft(&text);
        let safe = self.without_secrets(&text);
        if safe != text {
            self.say(
                "\nSomething in it looked like a token, a password or the path of a home folder.\n\
                 It's left out now, so look through the report again.",
            )?;
        }
        self.say("\nThe report is now:\n")?;
        self.say(&safe)?;
        Ok(Some(safe))
    }

    fn without_secrets(&self, text: &str) -> String {
        let own = self.tokens.iter().fold(text.to_string(), |text, token| {
            text.replace(token.expose(), "(hidden)")
        });
        without_secrets(&own)
    }

    fn copy(&mut self, text: &str) -> io::Result<()> {
        copy(&mut self.output, text)?;
        self.say("Copied. If your terminal doesn't allow that, save the report with s instead.")
    }

    fn save(&mut self, text: &str) -> io::Result<()> {
        let name = self.ask("Name of the new file (Enter saves nothing): ")?;
        let Some(name) = name.filter(|name| !name.is_empty()) else {
            return self.say("Nothing was saved.");
        };
        let file = self.place(&name);
        let said = match create(&file, text) {
            Ok(()) => format!("Saved in {}. Only you can read it.", file.display()),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                "There is something with this name already, and it stays. Take another one.".into()
            }
            Err(error) => format!("Could not save it: {}. Try another place.", error.kind()),
        };
        self.say(&clean(&said))
    }

    /// Names like the shell does, since users expect that.
    fn place(&self, name: &str) -> PathBuf {
        let in_home = name.strip_prefix("~/").zip(self.home.as_ref());
        let file = in_home.map_or_else(|| name.into(), |(name, home)| home.join(name));
        absolute(&file).unwrap_or(file)
    }

    fn open_form(&mut self, text: &str) -> io::Result<()> {
        let form = form_with(text);
        let question = if form.is_some() {
            "This hands the report above to GitHub, in the address of the page.\n\
             It becomes public only when you submit it there. Open the page? [y/N] "
        } else {
            "The report above is too long for the address of the page. So it gets copied, and\n\
             you paste it there.\n\
             It becomes public only when you submit it there. Open the page? [y/N] "
        };
        if !self.agrees(question)? {
            return self.say("Nothing was opened.");
        }
        if form.is_none() {
            self.copy(text)?;
        }
        let page = form.as_deref().unwrap_or(EMPTY_FORM);
        let start = if (self.open)(page) {
            "Your browser should show the form now. If not:"
        } else {
            "No browser could be opened. To do it yourself:"
        };
        let next = if form.is_some() {
            "Copy the report with c, open this page and paste it there"
        } else {
            "Open this page and paste the report there"
        };
        self.say(&format!("{start}\n{next}.\n{EMPTY_FORM}"))
    }

    fn agrees(&mut self, question: &str) -> io::Result<bool> {
        let answer = self.ask(question)?.unwrap_or_default().to_lowercase();
        Ok(["y", "yes"].contains(&answer.as_str()))
    }

    /// `None` if the user has ended the input.
    fn ask(&mut self, question: &str) -> io::Result<Option<String>> {
        write!(self.output, "\n{question}")?;
        self.output.flush()?;
        let mut answer = String::new();
        if self.input.read_line(&mut answer)? == 0 {
            // The question has no line end yet.
            writeln!(self.output)?;
            return Ok(None);
        }
        Ok(Some(answer.trim().into()))
    }

    fn say(&mut self, text: &str) -> io::Result<()> {
        writeln!(self.output, "{text}")
    }
}
