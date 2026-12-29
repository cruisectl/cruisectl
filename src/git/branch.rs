//! Names of branches: made from a story, and checked before Git sees them.

use crate::domain::StoryKey;

const LONGEST: usize = 100;
/// What a longer key has too much makes the name longer instead of its title shorter: the
/// names of a repo and its owner on GitHub can have 140 characters.
const ROOM_FOR_KEY: usize = 40;
/// Git has a file for each branch, in a folder for each part before a `/`. Few
/// file systems take longer names, and Git adds to them.
const LONGEST_PART: usize = 240;
const LONGEST_OF_ALL: usize = 1000;
const TYPE: &str = "{type}";
const ANY_KEY: &str = "{key";
const KEY: &str = "{key}";
/// For repos that only allow lowercase.
const LOWER_KEY: &str = "{key:lower}";
const TITLE: &str = "{title}";

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NameError {
    #[error("The key {0:?} can't be part of a branch name.")]
    Key(String),
    #[error(
        "The branch pattern {0:?} has an unknown part. \
         Use {{type}}, {{key}}, {{key:lower}} and {{title}}."
    )]
    Pattern(String),
    #[error("The branch name {0:?} is longer than {LONGEST} characters, even without the title.")]
    TooLong(String),
    #[error("{0:?} can't be the name of a branch.")]
    Invalid(String),
}

/// The branch for a story in this repo, such as `feat/PAY-142-round-totals`. The
/// title is cut at a word if the name would get too long.
pub fn branch_name(
    repo: &str,
    pattern: &str,
    key: &StoryKey,
    title: &str,
    issue_type: &str,
) -> Result<String, NameError> {
    let named = key.in_branch(repo);
    let is_own = key.own_task().is_some();
    let is_fine = is_own || key.issue().is_some() || is_plain(&named);
    if !is_fine || !named.starts_with(|c: char| c.is_ascii_alphanumeric()) {
        return Err(NameError::Key(key.0.clone()));
    }
    let pattern = pattern.replace(TYPE, branch_type(issue_type));
    let with_key = |name: &str| {
        name.replace(LOWER_KEY, &named.to_ascii_lowercase())
            .replace(KEY, &named)
    };
    let known = with_key(&pattern);
    if known.replace(TITLE, "").contains(['{', '}']) {
        return Err(NameError::Pattern(known));
    }
    let title = if is_own {
        without_numbers(title)
    } else {
        title.into()
    };
    let longest = LONGEST + named.len().saturating_sub(ROOM_FOR_KEY);
    let name = with_title(&pattern, &title, longest, with_key);
    if name.len() > longest {
        return Err(NameError::TooLong(name));
    }
    check_branch(&name)?;
    if !name.split('/').all(is_plain_part) {
        return Err(NameError::Invalid(name));
    }
    Ok(name)
}

/// The pattern without what comes after the key, for the start that all branches of a story
/// have, whatever its title is.
pub fn up_to_key(pattern: &str) -> &str {
    let end = pattern.find(ANY_KEY).and_then(|at| {
        let length = pattern[at..].find('}')?;
        Some(at + length + 1)
    });
    &pattern[..end.unwrap_or(pattern.len())]
}

/// Git's own rules, and no name that a command could take for an option.
pub fn check_branch(name: &str) -> Result<(), NameError> {
    let is_bad = |c: char| c.is_ascii_control() || " ~^:?*[\\".contains(c);
    let part_is_fine = |part: &str| {
        let ends_badly = part.strip_suffix(".lock").is_some();
        let is_short = !part.is_empty() && part.len() <= LONGEST_PART;
        is_short && !part.starts_with('.') && !ends_badly
    };
    let is_fine = name.len() <= LONGEST_OF_ALL
        && !name.starts_with('-')
        && !name.ends_with('.')
        && !["HEAD", "@"].contains(&name)
        && !name.contains("..")
        && !name.contains("@{")
        && !name.contains(is_bad)
        && name.split('/').all(part_is_fine);
    if is_fine {
        return Ok(());
    }
    Err(NameError::Invalid(name.to_string()))
}

fn is_plain(text: &str) -> bool {
    text.chars()
        .all(|c| c.is_ascii_alphanumeric() || "-_".contains(c))
}

fn is_plain_part(part: &str) -> bool {
    !part.starts_with('-') && is_plain(&part.replace('.', ""))
}

/// The usual types of commits and branches. What isn't known is a feature.
fn branch_type(issue_type: &str) -> &'static str {
    match issue_type.trim().to_lowercase().as_str() {
        "bug" | "bugfix" | "defect" | "fehler" | "hotfix" | "incident" => "fix",
        "chore" | "maintenance" | "wartung" => "chore",
        "documentation" | "dokumentation" | "docs" => "docs",
        _ => "feat",
    }
}

/// The key comes in last, so that it is the same with and without a title.
fn with_title(
    pattern: &str,
    title: &str,
    longest: usize,
    with_key: impl Fn(&str) -> String,
) -> String {
    let mut slug = slug(title);
    loop {
        let name = pattern.replace(TITLE, &slug);
        if slug.is_empty() {
            return with_key(&if pattern.contains(TITLE) {
                without_gaps(&name)
            } else {
                name
            });
        }
        let name = with_key(&name);
        if name.len() <= longest {
            return name;
        }
        match slug.rfind('-') {
            Some(end) => slug.truncate(end),
            None => {
                slug.pop();
            }
        }
    }
}

/// The words of a title that don't begin with a digit. A number behind a hyphen can look like a
/// story of Jira, and this branch belongs to none.
fn without_numbers(title: &str) -> String {
    let slug = slug(title);
    let words = slug.split('-');
    let words = words.filter(|word| !word.starts_with(|c: char| c.is_ascii_digit()));
    words.collect::<Vec<_>>().join("-")
}

/// Removes the hyphens and slashes that stood next to a missing title.
fn without_gaps(name: &str) -> String {
    let words = |part: &str| {
        let words: Vec<&str> = part.split('-').filter(|word| !word.is_empty()).collect();
        words.join("-")
    };
    let parts: Vec<String> = name.split('/').map(words).collect();
    let parts: Vec<String> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    parts.join("/")
}

/// Lowercase letters, digits and single hyphens. A title can have any length
/// and any characters, so only its start is looked at.
fn slug(title: &str) -> String {
    let mut slug = String::new();
    for c in title.chars().take(4 * LONGEST) {
        match c {
            // macOS writes an umlaut as a letter and this mark.
            '\u{308}' if slug.ends_with(['a', 'o', 'u']) => slug.push('e'),
            '\u{300}'..='\u{36f}' | '\'' | '’' => {}
            c if c.is_ascii_alphanumeric() => slug.push(c.to_ascii_lowercase()),
            // In one piece, the spelling check takes it for a mistake.
            'ü' | 'Ü' => slug.extend(['u', 'e']),
            c => match spelled_out(c) {
                Some(letters) => slug.push_str(letters),
                None if slug.is_empty() || slug.ends_with('-') => {}
                None => slug.push('-'),
            },
        }
    }
    slug.truncate(LONGEST);
    slug.trim_end_matches('-').to_string()
}

fn spelled_out(c: char) -> Option<&'static str> {
    let lower = c.to_lowercase().next()?;
    Some(match lower {
        'ä' | 'æ' => "ae",
        'ö' | 'œ' | 'ø' => "oe",
        'ß' => "ss",
        'à' | 'á' | 'â' | 'ã' | 'å' | 'ā' | 'ă' | 'ą' => "a",
        'ç' | 'ć' | 'č' => "c",
        'ď' | 'đ' => "d",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ę' | 'ě' => "e",
        'ğ' => "g",
        'ì' | 'í' | 'î' | 'ï' | 'ī' | 'ı' => "i",
        'ł' => "l",
        'ñ' | 'ń' | 'ň' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ō' | 'ő' => "o",
        'ř' => "r",
        'ś' | 'š' | 'ş' | 'ș' => "s",
        'ť' | 'ţ' | 'ț' => "t",
        'ù' | 'ú' | 'û' | 'ū' | 'ů' | 'ű' => "u",
        'ý' | 'ÿ' => "y",
        'ź' | 'ż' | 'ž' => "z",
        _ => return None,
    })
}
