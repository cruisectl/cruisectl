//! Whom GitHub asks for a review by itself: the owners of the changed files, as the file
//! `CODEOWNERS` names them.
//!
//! The rules are those of GitHub, which differ from Git's: there is no `!` and no `[ab]`,
//! and `docs/*` leaves out the folders within `docs`.

/// Where GitHub looks for the file. The first one counts.
pub const PLACES: [&str; 3] = [".github/CODEOWNERS", "CODEOWNERS", "docs/CODEOWNERS"];
/// GitHub doesn't use a larger one.
pub const MOST_BYTES: usize = 3 * 1024 * 1024;
/// So many comparisons take about a second.
const MOST_WORK: usize = 5_000_000;

/// What one file says.
#[derive(Debug, Default)]
pub struct CodeOwners<'a> {
    rules: Vec<Rule<'a>>,
    is_unclear: bool,
}

#[derive(Debug)]
struct Rule<'a> {
    pattern: Pattern,
    owners: Vec<&'a str>,
}

#[derive(Debug, Default)]
struct Pattern {
    parts: Vec<Part>,
    /// Ends with a slash, so a file with this name isn't meant.
    is_folder: bool,
    /// Ends with `/*`, which leaves out what is in the folders there.
    is_flat: bool,
}

/// What stands between two slashes.
#[derive(Debug)]
enum Part {
    /// `**`, any number of folders.
    Folders,
    Name(Vec<Sign>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sign {
    /// `*`
    Any,
    /// `?`
    One,
    Is(char),
}

impl<'a> CodeOwners<'a> {
    pub fn read(text: &'a str) -> Self {
        let mut read = Self::default();
        for line in text.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let end = end_of_pattern(line);
            let (pattern, names) = line.split_at(end);
            if is_unsupported(pattern) {
                read.is_unclear = true;
                continue;
            }
            let names = names.split_whitespace();
            let owners: Vec<&str> = names.take_while(|name| !name.starts_with('#')).collect();
            // GitHub skips a line with a mistake in it.
            if owners.iter().all(|name| is_owner(name)) {
                let pattern = Pattern::read(pattern);
                read.rules.push(Rule { pattern, owners });
            }
        }
        read
    }

    /// Whether a line has something that GitHub doesn't support, so that nobody can tell
    /// what it makes of it.
    pub fn is_unclear(&self) -> bool {
        self.is_unclear
    }

    /// Those of the last pattern that matches.
    pub fn of(&self, path: &str) -> &[&'a str] {
        let path: Vec<Vec<char>> = path.split('/').map(|name| name.chars().collect()).collect();
        let mut rules = self.rules.iter().rev();
        let rule = rules.find(|rule| rule.pattern.matches(&path));
        rule.map_or(&[], |rule| &rule.owners)
    }

    /// The owners of all these files but the author, whom GitHub doesn't ask. `None` if that
    /// would take too long.
    pub fn of_all<'p>(
        &self,
        paths: impl Iterator<Item = &'p str>,
        author: Option<&str>,
    ) -> Option<Vec<String>> {
        let mut all: Vec<String> = Vec::new();
        for (count, path) in (1..).zip(paths) {
            if self.rules.len().saturating_mul(count) > MOST_WORK {
                return None;
            }
            for owner in self.of(path) {
                let is_author = author.is_some_and(|author| {
                    let login = owner.strip_prefix('@');
                    login.is_some_and(|login| login.eq_ignore_ascii_case(author))
                });
                let is_known = all.iter().any(|known| known.eq_ignore_ascii_case(owner));
                if !is_author && !is_known {
                    all.push((*owner).into());
                }
            }
        }
        Some(all)
    }
}

/// A space with a backslash before it belongs to the pattern.
fn end_of_pattern(line: &str) -> usize {
    let mut is_escaped = false;
    let end = line.find(|c: char| {
        let is_end = c.is_whitespace() && !is_escaped;
        is_escaped = c == '\\' && !is_escaped;
        is_end
    });
    end.unwrap_or(line.len())
}

fn is_unsupported(pattern: &str) -> bool {
    pattern.starts_with(['!', '\\']) || pattern.contains(['[', ']'])
}

/// A login, a team or an address.
fn is_owner(name: &str) -> bool {
    match name.split_once('@') {
        Some(("", login)) => !login.is_empty(),
        Some((_, host)) => host.contains('.'),
        None => false,
    }
}

impl Pattern {
    fn read(text: &str) -> Self {
        let is_folder = text.ends_with('/');
        let inner = text.trim_end_matches('/');
        // Without a slash before its end, it can be anywhere.
        let is_anywhere = !inner.contains('/');
        let names: Vec<&str> = inner.split('/').filter(|name| !name.is_empty()).collect();
        let is_flat = !is_anywhere && names.last() == Some(&"*");
        let mut parts: Vec<Part> = names.into_iter().map(Part::read).collect();
        if is_anywhere {
            parts.insert(0, Part::Folders);
        }
        // At the end, it means everything within the folder, but not a file of its name.
        if matches!(parts.last(), Some(Part::Folders)) {
            parts.push(Part::Name(vec![Sign::Any]));
        }
        Self {
            parts,
            is_folder,
            is_flat,
        }
    }

    /// Goes through the path once and keeps all parts where the pattern can be by then.
    fn matches(&self, path: &[Vec<char>]) -> bool {
        let mut at = vec![false; self.parts.len() + 1];
        at[0] = true;
        self.skip_folders(&mut at);
        for (nth, name) in path.iter().enumerate() {
            let mut next = vec![false; at.len()];
            for (here, part) in self.parts.iter().enumerate() {
                if !at[here] {
                    continue;
                }
                match part {
                    Part::Folders => next[here] = true,
                    Part::Name(signs) => next[here + 1] |= fits(signs, name),
                }
            }
            self.skip_folders(&mut next);
            at = next;
            let is_file = nth + 1 == path.len();
            let is_meant = if is_file {
                !self.is_folder
            } else {
                !self.is_flat
            };
            if at[self.parts.len()] && is_meant {
                return true;
            }
        }
        false
    }

    /// `**` can also stand for no folder at all.
    fn skip_folders(&self, at: &mut [bool]) {
        for (here, part) in self.parts.iter().enumerate() {
            if at[here] && matches!(part, Part::Folders) {
                at[here + 1] = true;
            }
        }
    }
}

impl Part {
    fn read(name: &str) -> Self {
        if name == "**" {
            return Self::Folders;
        }
        let mut signs = Vec::new();
        let mut letters = name.chars();
        while let Some(letter) = letters.next() {
            signs.push(match letter {
                '*' if signs.last() == Some(&Sign::Any) => continue,
                '*' => Sign::Any,
                '?' => Sign::One,
                '\\' => Sign::Is(letters.next().unwrap_or('\\')),
                letter => Sign::Is(letter),
            });
        }
        Self::Name(signs)
    }
}

/// Only the last `*` ever has to take more, so this never tries all the ways to share out
/// a name.
fn fits(signs: &[Sign], name: &[char]) -> bool {
    let (mut sign, mut letter) = (0, 0);
    let mut star = None;
    while letter < name.len() {
        match signs.get(sign) {
            Some(Sign::Any) => {
                star = Some((sign, letter));
                sign += 1;
                continue;
            }
            Some(Sign::One) => {}
            Some(Sign::Is(wanted)) if *wanted == name[letter] => {}
            _ => {
                let Some((at, taken)) = star else {
                    return false;
                };
                star = Some((at, taken + 1));
                sign = at + 1;
                letter = taken + 1;
                continue;
            }
        }
        sign += 1;
        letter += 1;
    }
    signs[sign..].iter().all(|sign| *sign == Sign::Any)
}

#[cfg(test)]
mod tests;
