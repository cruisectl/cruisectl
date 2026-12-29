//! Finds the passwords in the files that the user gives to an app, so that no step says them.
//!
//! It can't know them all: a password that looks like a word is only found if its name says
//! what it is.

#[cfg(test)]
mod tests;

use crate::secrets::Secret;

/// In characters. Shorter values are words like "test", and hiding them would hide the rest of
/// a sentence too.
const SHORTEST: usize = 6;
/// The same if the name says that it is a secret, such as that of a PIN. Words like "root" still
/// need the length of the others.
const SHORTEST_NAMED: usize = 4;
/// In characters, of a part of an address. Those with a secret are long.
const SHORTEST_PART: usize = 10;
/// What a name ends with if its value is a secret.
const SECRET_ENDS: [&str; 9] = [
    "password",
    "passwd",
    "passphrase",
    "secret",
    "token",
    "key",
    "pwd",
    "credential",
    "auth",
];
/// The same, but only as a word of its own.
const SECRET_WORDS: [&str; 3] = ["pin", "pass", "pw"];

/// A line can be `NAME=value`, `name: value`, one or more `"name": "value"`, an entry of a list
/// or a line without a name, as in a key.
pub(super) fn values_of(line: &str) -> Vec<Secret> {
    let line = line.trim();
    if line.starts_with('#') || line.starts_with("//") {
        return Vec::new();
    }
    let line = line.strip_prefix("- ").map_or(line, str::trim);
    let (mut found, texts) = (Vec::new(), quoted(line));
    match line.split_once(['=', ':']) {
        // A line of a key can end with these signs.
        Some((name, value)) if is_name(name) && !value.trim_matches('=').is_empty() => {
            add_value(name, value, &mut found);
        }
        _ if texts.is_empty() => add_value("", line, &mut found),
        _ => {}
    }
    let mut name = "";
    for (before, text) in texts {
        let is_value = before.trim_end().ends_with([':', '=']);
        // As in `{ password = "…" }`.
        let bare = before.trim_end().trim_end_matches([':', '=']).trim_end();
        let bare = bare.rsplit([' ', '{', ',']).next().unwrap_or_default();
        if is_value {
            let name = if bare.is_empty() { name } else { bare };
            add_text(name, text, &mut found);
        } else {
            add_text("", text, &mut found);
        }
        name = text;
    }
    found.sort_unstable();
    found.dedup();
    found.iter().map(|text| Secret::new(text)).collect()
}

fn is_name(name: &str) -> bool {
    let name = name.trim().trim_start_matches("export ");
    let name = name.trim_matches(['"', '\'']);
    let is_plain = |sign: char| sign.is_alphanumeric() || "_-.".contains(sign);
    !name.is_empty() && name.chars().all(is_plain)
}

/// All texts in quotes, each with what stands between it and the one before.
fn quoted(line: &str) -> Vec<(&str, &str)> {
    let mut all = Vec::new();
    let mut rest = line;
    while let Some(start) = rest.find(['"', '\'']) {
        let (before, quote) = rest.split_at(start);
        let (sign, inner) = quote.split_at(1);
        let Some(end) = inner.find(sign) else {
            break;
        };
        all.push((before, &inner[..end]));
        rest = &inner[end + 1..];
    }
    all
}

/// As it stands in the line, maybe with quotes or a comment behind it.
fn add_value(name: &str, value: &str, found: &mut Vec<String>) {
    let bare = |text: &str| {
        let text = text.trim().trim_end_matches([',', ';']);
        text.trim_matches(['"', '\'', '`']).trim().to_owned()
    };
    let value = value.trim();
    // The texts in there are looked at one by one.
    if value.starts_with(['{', '[']) {
        return;
    }
    // The sign can also belong to the password, so both count.
    if let Some((before, _)) = value.split_once(" #") {
        add_text(name, &bare(before), found);
    }
    add_text(name, &bare(value), found);
}

fn add_text(name: &str, text: &str, found: &mut Vec<String>) {
    let is_secret = says_secret(name, text);
    // Some of these begin with an address, such as `jdbc:sqlserver://db;password=…`.
    add_parts(text, found);
    if let Some((_, rest)) = text.split_once("://") {
        add_address(rest, found);
        if !is_secret {
            return;
        }
    }
    if is_secret && is_long_secret(text) || is_long(text) && !is_harmless(text) {
        found.push(text.into());
    }
}

/// The secrets of a text such as `host=db password=…` or `Server=db;Password=…`, with which
/// programs find a database.
fn add_parts(text: &str, found: &mut Vec<String>) {
    let parts = text.split(|sign: char| sign == ';' || sign.is_whitespace());
    for (name, value) in parts.filter_map(|part| part.split_once('=')) {
        let value = value.trim_matches(['"', '\'']);
        // Of an address with "auth" in it, this isn't the name. Its own search finds the secrets.
        let is_address = name.contains("://");
        if !is_address && says_secret(name, value) && is_long_secret(value) {
            found.push(value.into());
        }
    }
}

fn is_long(value: &str) -> bool {
    value.chars().count() >= SHORTEST
}

/// For one whose name says what it is.
fn is_long_secret(value: &str) -> bool {
    is_long(value) || value.chars().count() >= SHORTEST_NAMED && !is_word(value)
}

/// Whether the name says that its value is one, whatever that looks like. In
/// `PASSWORD=password`, it says nothing that isn't known.
fn says_secret(name: &str, value: &str) -> bool {
    let name = name.trim().trim_matches(['"', '\'']).to_lowercase();
    let mut words = name.split(|sign: char| !sign.is_alphanumeric());
    let is_one = |word: &str| {
        let of_several = word.strip_suffix('s').unwrap_or(word);
        [word, of_several].iter().any(|word| {
            SECRET_ENDS.iter().any(|end| word.ends_with(end)) || SECRET_WORDS.contains(word)
        })
    };
    let is_same = !value.is_empty() && name.contains(&value.to_lowercase());
    words.any(is_one) && !is_same
}

/// Without these, no step could say which page it is about.
fn is_harmless(value: &str) -> bool {
    let is_place = value.starts_with(['/', '.']) || value.starts_with("localhost");
    let is_number = value
        .chars()
        .all(|sign| sign.is_ascii_digit() || sign == '.');
    is_place || is_number || is_word(value)
}

fn is_word(value: &str) -> bool {
    value.chars().all(|sign| sign.is_ascii_lowercase())
}

/// The password of an address, and what looks like one in its path. `rest` follows `://`.
fn add_address(rest: &str, found: &mut Vec<String>) {
    let rest = match login_in(rest) {
        Some((login, rest)) => {
            let word = login.split_once(':').map_or(login, |(_, word)| word);
            if is_long_secret(word) {
                found.push(word.into());
            }
            rest
        }
        None => rest,
    };
    let (place, query) = rest.split_once('?').unwrap_or((rest, ""));
    for part in place.split('/').skip(1).filter(|part| is_random(part)) {
        found.push(part.into());
    }
    for (name, value) in query.split('&').filter_map(|one| one.split_once('=')) {
        if says_secret(name, value) && is_long_secret(value) || is_random(value) {
            found.push(value.into());
        }
    }
}

/// What stands before the host, and the rest. A password can have a slash in it, though it
/// shouldn't, but a page can have an `@` in its path too.
fn login_in(rest: &str) -> Option<(&str, &str)> {
    let host = rest.split(['/', '?']).next().unwrap_or_default();
    if let Some((login, _)) = host.rsplit_once('@') {
        return Some((login, &rest[login.len() + 1..]));
    }
    let (_, port) = host.split_once(':')?;
    if port.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let (place, _) = rest.split_once('?').unwrap_or((rest, ""));
    let (login, _) = place.rsplit_once('@')?;
    Some((login, &rest[login.len() + 1..]))
}

/// Nobody writes a word like this.
fn is_random(part: &str) -> bool {
    let has = |is: fn(char) -> bool| part.chars().any(is);
    part.chars().count() >= SHORTEST_PART
        && has(|sign| sign.is_ascii_digit())
        && has(|sign| sign.is_ascii_uppercase())
        && has(|sign| sign.is_ascii_lowercase())
}
