//! Leaves out what looks like a secret, and the names in the paths of a home folder.
//!
//! This is for accidents, such as an agent that quotes its settings. Whoever wants to get a
//! secret past this can. The logins that cruisectl itself has are known, so the engine can
//! look for exactly those.

use std::cell::Cell;
use std::ops::Range;
use std::sync::Arc;

use crate::clean::{clean_but_tabs, hidden_behind_colors, without_colors};
use crate::domain::{has_others, key_edges, start_of_rest};

/// Stands where one was. It does nothing in Markdown.
pub(crate) const HIDDEN: &str = "(hidden)";
/// How tokens of known services begin that no other word has in it.
const CLEAR_TOKENS: [(&str, usize); 12] = [
    ("github_pat_", 20),
    ("ghp_", 20),
    ("ghr_", 20),
    ("glpat-", 16),
    ("xoxa-", 16),
    ("xoxb-", 16),
    ("xoxp-", 16),
    ("xoxr-", 16),
    ("xoxs-", 16),
    ("ATATT", 20),
    ("ATCTT", 20),
    ("AGE-SECRET-KEY-1", 50),
];
/// Others, which count only at the start of a word. Both have the number of characters that
/// come after that at least.
const TOKENS: [(&str, usize); 15] = [
    ("gho_", 20),
    ("ghu_", 20),
    ("ghs_", 20),
    ("xapp-", 16),
    ("sk-", 20),
    ("sk_live_", 16),
    ("rk_live_", 16),
    ("AKIA", 16),
    ("ASIA", 16),
    ("AIza", 30),
    ("npm_", 30),
    ("pypi-", 30),
    ("hf_", 30),
    ("eyJ", 20),
    (BEARER, 20),
];
/// A row of spaces follows this one.
const BEARER: &str = "Bearer";
/// Where the folders of the users are.
const HOMES: [&str; 4] = ["/home/", "/var/home/", "/Users/", "/mnt/c/Users/"];

/// What an agent has to hear about the texts that it gets without their secrets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Gaps {
    /// The mark stands for something in them. Somebody can also have written it.
    pub has_hidden: bool,
    /// Other words were hidden with a key.
    pub lacks_words: bool,
}

/// Hides the logins that cruisectl has itself, whatever form they have.
#[derive(Clone)]
pub struct KnownLogins(Arc<dyn Fn(&str) -> String + Send + Sync>);

impl KnownLogins {
    /// What this puts in the place of one is [`HIDDEN`].
    pub fn hidden_by(hide: impl Fn(&str) -> String + Send + Sync + 'static) -> Self {
        Self(Arc::new(hide))
    }

    /// Where nobody knows any.
    pub fn none() -> Self {
        Self::hidden_by(str::to_owned)
    }

    /// A sign that nobody sees could stand in one, so the text has to be without them.
    pub fn hide(&self, text: &str) -> String {
        (self.0)(text)
    }

    fn hide_all(&self, texts: &[String]) -> Vec<String> {
        let texts = texts.iter();
        texts.map(|text| self.hide(&clean_but_tabs(text))).collect()
    }

    /// As [`all_without_secrets`], and without the known logins.
    pub(crate) fn all_without_secrets(&self, texts: &[String]) -> (Vec<String>, bool) {
        all_without_secrets(&self.hide_all(texts))
    }
}

/// Hides the secrets in the texts for one agent, and remembers what it has to hear about them.
/// The path of a home stays in them.
pub struct Hiding {
    known: KnownLogins,
    gaps: Cell<Gaps>,
}

impl Hiding {
    pub fn new(known: &KnownLogins) -> Self {
        Self {
            known: known.clone(),
            gaps: Cell::default(),
        }
    }

    /// For other texts, about which the agent hears on its own.
    #[must_use]
    pub fn anew(&self) -> Self {
        Self::new(&self.known)
    }

    /// The user's own words, which they send as they are. They were asked about what looks like
    /// a secret, but only the engine finds a login that has no such form.
    pub fn of_user(&self, words: &str) -> String {
        let safe = self.known.hide(&clean_but_tabs(words));
        if !is_changed(&safe, words) {
            return words.into();
        }
        self.add(Gaps {
            has_hidden: true,
            lacks_words: false,
        });
        safe
    }

    fn all_safe(&self, texts: &[String]) -> (Vec<String>, bool) {
        all_code_without_secrets(&self.known.hide_all(texts))
    }

    pub fn safe(&self, text: &str) -> String {
        self.all(&[text.into()]).concat()
    }

    /// The same for texts that stood below each other: a key can go through several of them.
    pub fn all(&self, texts: &[String]) -> Vec<String> {
        let (safe, lacks_words) = self.all_safe(texts);
        let mut both = safe.iter().zip(texts);
        self.add(Gaps {
            has_hidden: both.any(|(safe, text)| is_changed(safe, text)),
            lacks_words,
        });
        safe
    }

    /// One of such texts, if nobody gets the others.
    pub fn one_of(&self, texts: &[String], place: usize) -> String {
        let (mut safe, lacks_words) = self.all_safe(texts);
        let safe = safe.swap_remove(place);
        let has_hidden = is_changed(&safe, &texts[place]);
        self.add(Gaps {
            has_hidden,
            lacks_words: lacks_words && has_hidden,
        });
        safe
    }

    pub fn add(&self, more: Gaps) {
        let known = self.gaps();
        self.gaps.set(Gaps {
            has_hidden: known.has_hidden || more.has_hidden,
            lacks_words: known.lacks_words || more.lacks_words,
        });
    }

    pub fn gaps(&self) -> Gaps {
        self.gaps.get()
    }
}

/// Whether something in the text was hidden. It is cleaned in any case.
pub(crate) fn is_changed(safe: &str, text: &str) -> bool {
    safe != clean_but_tabs(text)
}

/// For a text as somebody wrote it. A sign that nobody sees could stand in a secret and be
/// taken out later, so they go first.
pub(crate) fn without_secrets(text: &str) -> String {
    without_homes(&code_without_secrets(text))
}

/// The same, but only as the text stands, with every backslash. Whoever uses it looks once more
/// at what a reader of the Markdown sees, and then tells nothing of it.
pub(super) fn without_shown_secrets(text: &str) -> String {
    let safe = hidden_behind_colors(&clean_but_tabs(text), |text| {
        filled(text, 0, &shown_secrets_in(text), HIDDEN)
    });
    without_homes(&safe)
}

/// As [`without_secrets`], but for code: a path stays as it is, since another one would be another program.
pub(crate) fn code_without_secrets(code: &str) -> String {
    hidden_behind_colors(&clean_but_tabs(code), |text| {
        filled(text, 0, &secrets_in(text), HIDDEN)
    })
}

/// The first `most` characters of a cleaned text with `…` behind them, or all of it if it isn't
/// longer. It ends before a secret that it would cut: a half of one is found by nobody later.
/// One that is still found without its end can be cut, such as a key with its first line. A
/// password isn't: nobody knows it without the `@` behind it.
pub(crate) fn cut_before_hidden(text: &str, most: usize) -> String {
    let Some((end, _)) = text.char_indices().nth(most) else {
        return text.into();
    };
    // Those behind the rest of a code for a color are only found without it.
    let plain = without_colors(text);
    if plain != text && !secrets_in(&plain).is_empty() {
        return cut_before_hidden(&plain, most);
    }
    let secrets = secrets_in(text);
    let mut cut = secrets
        .iter()
        .filter(|one| one.start < end && end <= one.end);
    let end = cut.next().map_or(end, |cut| {
        let left = secrets_in(&text[..end]);
        let is_found = left.last().is_some_and(|last| *last == (cut.start..end));
        if is_found { end } else { cut.start }
    });
    format!("{}…", &text[..end])
}

/// The same for texts that stood below each other, such as the entries of a list: a key can
/// go through several of them. It also says whether other words were hidden with one, such as
/// all that follows a first line: nobody can tell where that key ends.
pub(crate) fn all_without_secrets(texts: &[String]) -> (Vec<String>, bool) {
    let (safe, has_more) = all_code_without_secrets(texts);
    let safe = safe.iter().map(|text| without_homes(text)).collect();
    (safe, has_more)
}

/// The same, but each path stays as it is.
pub(crate) fn all_code_without_secrets(texts: &[String]) -> (Vec<String>, bool) {
    let (safe, has_more) = lines_without_keys(texts.iter().map(String::as_str));
    let safe = safe.iter().map(|text| code_without_secrets(text)).collect();
    (safe, has_more)
}

/// Only without the private keys that go through several of these texts. Each still needs
/// [`code_without_secrets`], which takes long for a whole log.
pub(crate) fn lines_without_keys<'a>(texts: impl Iterator<Item = &'a str>) -> (Vec<String>, bool) {
    let texts = texts.map(clean_but_tabs).collect();
    let (safe, has_more) = without_shared_keys(texts);
    // As for a single text.
    let plain: Vec<_> = safe.iter().map(|text| without_colors(text)).collect();
    let (safe_plain, has_more_in_plain) = without_shared_keys(plain.clone());
    let safe = if safe_plain == plain {
        safe
    } else {
        safe_plain
    };
    (safe, has_more || has_more_in_plain)
}

/// For a text that goes out as it is, or not at all. The path of a home is no secret here.
pub(crate) fn shows_secret(text: &str) -> bool {
    is_changed(&code_without_secrets(text), text)
}

/// The places of all that looks like a secret, in their order. In Markdown, signs can have a
/// backslash that no reader sees. Only those in a secret are hidden with it: without another
/// one, a name could call somebody.
fn secrets_in(text: &str) -> Vec<Range<usize>> {
    let mut places = shown_secrets_in(text);
    if text.contains('\\') {
        let (plain, starts) = without_backslashes(text);
        let more = shown_secrets_in(&plain).into_iter();
        places.extend(more.map(|place| starts[place.start]..starts[place.end]));
    }
    joined(places)
}

fn shown_secrets_in(text: &str) -> Vec<Range<usize>> {
    let mut places = Keys::of(text).places;
    places.extend(tokens_in(text));
    joined(places)
}

/// In their order, and as one if two of them overlap.
fn joined(mut places: Vec<Range<usize>>) -> Vec<Range<usize>> {
    places.sort_by_key(|place| place.start);
    let mut all: Vec<Range<usize>> = Vec::with_capacity(places.len());
    for place in places {
        match all.last_mut() {
            Some(last) if place.start < last.end => last.end = last.end.max(place.end),
            _ => all.push(place),
        }
    }
    all
}

/// Without those that make Markdown take the next sign as it is. Also where each byte of the
/// new text, and its end, was before. A sign began at its backslash.
fn without_backslashes(markdown: &str) -> (String, Vec<usize>) {
    let mut text = String::with_capacity(markdown.len());
    let mut starts = Vec::with_capacity(markdown.len() + 1);
    let mut signs = markdown.char_indices().peekable();
    while let Some((at, sign)) = signs.next() {
        let escaped = signs.next_if(|(_, next)| sign == '\\' && next.is_ascii_punctuation());
        text.push(escaped.map_or(sign, |(_, next)| next));
        starts.resize(text.len(), at);
    }
    starts.push(markdown.len());
    (text, starts)
}

/// Also for a text of ours that has foreign parts: it takes nothing but the tokens and
/// passwords themselves.
pub(super) fn without_tokens(text: &str) -> String {
    filled(text, 0, &tokens_in(text), HIDDEN)
}

fn tokens_in(text: &str) -> Vec<Range<usize>> {
    let mut token_run = Run::default();
    let mut address = Run::default();
    places(text, |at| {
        token(text, at, &mut token_run)
            .or_else(|| password(text, at, &mut address))
            .or_else(|| basic_login(text, at))
    })
}

/// The same text with `~/` for the folder of a user, since its name is often the login.
pub(super) fn without_homes(text: &str) -> String {
    replaced(text, "~/", |at| {
        starts_path(&text[..at])
            .then(|| home(&text[at..]))
            .flatten()
    })
}

/// The same with `~` for the folder itself, where its path ends there. Only for a text in
/// which a name counts more than an address like it: `/home/settings` can be a page.
pub(crate) fn without_names_of_homes(text: &str) -> String {
    replaced(text, "~", |at| {
        let size = starts_path(&text[..at]).then(|| folder_of_user(&text[at..]));
        let (folder, _) = text[at..].split_at(size.flatten()?.0);
        // It ends the sentence.
        let folder = folder.trim_end_matches('.');
        (!folder.ends_with(['/', '\\'])).then_some(folder.len())
    })
}

/// Whether a path can start behind this. Else it goes on there, or it is a host.
fn starts_path(before: &str) -> bool {
    let is_inside = before.ends_with(['.', '_', '-', '~']) || before.ends_with(":/");
    is_word_start(before) && !is_inside
}

/// `found` says how much is replaced from a place on.
fn replaced(text: &str, with: &str, found: impl FnMut(usize) -> Option<usize>) -> String {
    filled(text, 0, &places(text, found), with)
}

/// `found` says how much of the text belongs to such a place from its start on.
fn places(text: &str, mut found: impl FnMut(usize) -> Option<usize>) -> Vec<Range<usize>> {
    let mut places: Vec<Range<usize>> = Vec::new();
    for (at, _) in text.char_indices() {
        if places.last().is_some_and(|last| at < last.end) {
            continue;
        }
        places.extend(found(at).map(|size| at..at + size));
    }
    places
}

/// Signs that belong together. It is kept, because a long word would otherwise be read again
/// from each place in it. Whoever uses it only goes forward.
#[derive(Default)]
struct Run {
    end: usize,
    /// The last of those that were looked for.
    last: Option<usize>,
}

impl Run {
    fn reach(
        &mut self,
        text: &str,
        at: usize,
        is_part: impl Fn(char) -> bool,
        is_wanted: impl Fn(char) -> bool,
    ) {
        if at < self.end {
            return;
        }
        let rest = &text[at..];
        let end = rest.find(|c| !is_part(c)).unwrap_or(rest.len());
        *self = Self {
            end: at + end,
            last: rest[..end].rfind(is_wanted).map(|last| at + last),
        };
    }
}

/// Whether a word can start after this. Quoted text and addresses have letters there that
/// belong to another sign, such as `\n` and `%3D`.
fn is_word_start(before: &str) -> bool {
    let is_sign = match before.as_bytes() {
        [.., b'\\', b'n' | b'r' | b't'] => true,
        [.., b'%', a, b] => a.is_ascii_hexdigit() && b.is_ascii_hexdigit(),
        _ => false,
    };
    is_sign || !before.ends_with(|c: char| c.is_ascii_alphanumeric())
}

/// How long the token is that starts here.
fn token(text: &str, at: usize, run: &mut Run) -> Option<usize> {
    let of = |tokens: &[(&'static str, usize)]| {
        let found = tokens
            .iter()
            .find(|(start, _)| text[at..].starts_with(start));
        found.map(|(start, least)| (*start, *least))
    };
    let known = of(&CLEAR_TOKENS);
    let (start, least) = known.or_else(|| {
        let other = of(&TOKENS);
        other.filter(|_| is_word_start(&text[..at]))
    })?;
    let mut from = at + start.len();
    if start == BEARER {
        let spaces = text[from..].len() - text[from..].trim_start().len();
        from += (spaces > 0).then_some(spaces)?;
    }
    let is_part = |c: char| c.is_ascii_alphanumeric() || "-_.".contains(c);
    run.reach(text, from, is_part, |c| c.is_ascii_digit());
    // A full stop ends the sentence.
    let end = from + text[from..run.end].trim_end_matches('.').len();
    // Words with hyphens have no numbers in most cases.
    let has_number = run.last.is_some_and(|last| last >= from);
    (has_number && end - from >= least).then_some(end - at)
}

/// How long the login of an address is that begins before this.
fn password(text: &str, at: usize, run: &mut Run) -> Option<usize> {
    if !text[..at].ends_with("://") {
        return None;
    }
    let is_part = |c: char| !c.is_whitespace() && !"\"'`<>".contains(c);
    run.reach(text, at, is_part, |c| c == '@');
    // A password can have this sign too, so the last one counts.
    let end = run.last.filter(|last| *last > at)?;
    let host = text[at..run.end].split(['/', '?', '#']).next()?;
    let is_login = match host.split_once('@') {
        // Everybody has this one.
        Some((user, _)) => user != "git",
        // Either a port, or a password that goes on after the slash.
        None => host
            .rsplit_once(':')
            .is_some_and(|(_, port)| port.contains(|c: char| !c.is_ascii_digit())),
    };
    is_login.then_some(end - at)
}

/// How long the login of a request is, as in `Authorization: Basic YTpi`.
fn basic_login(text: &str, at: usize) -> Option<usize> {
    if text[at..].starts_with(char::is_whitespace) {
        return None;
    }
    let before = &text[..at];
    let kind = before.trim_end();
    if kind.len() == before.len() {
        return None;
    }
    let before = without_word(kind, "basic")?;
    if !names_header(before) {
        return None;
    }
    let end = text[at..].find(|c: char| c.is_whitespace() || "\"'`".contains(c));
    let login = &text[at..end.map_or(text.len(), |end| at + end)];
    let is_word = login.chars().all(|c| c.is_ascii_lowercase());
    (!is_word).then_some(login.len())
}

/// Whether the header stands at the end. Quotes and a colon can follow it, and in code a few
/// letters, as in `b"` and `\t`.
fn names_header(text: &str) -> bool {
    const LETTERS: usize = 5;
    let ends = text.char_indices().rev().map(|(at, _)| at);
    let mut ends = [text.len()].into_iter().chain(ends.take(LETTERS));
    ends.any(|end| {
        let text = text[..end].trim_end_matches(|c: char| !c.is_alphanumeric());
        without_word(text, "authorization").is_some()
    })
}

/// What stands before this word, however it is written.
fn without_word<'a>(text: &'a str, word: &str) -> Option<&'a str> {
    let (before, end) = text.split_at_checked(text.len().checked_sub(word.len())?)?;
    end.eq_ignore_ascii_case(word).then_some(before)
}

/// How long the start of a path is that leads to the folder of a user.
fn home(text: &str) -> Option<usize> {
    const ROOT: &str = "/root/";
    if text.starts_with(ROOT) {
        return Some(ROOT.len());
    }
    let (size, end) = folder_of_user(text)?;
    text[size..].starts_with(end).then_some(size + 1)
}

/// How long the path of such a folder is, up to its name, and what its files come after.
fn folder_of_user(text: &str) -> Option<(usize, char)> {
    let named = |start: &str| {
        let name = text.strip_prefix(start)?;
        let end = name.find(|c: char| !c.is_alphanumeric() && !"._-".contains(c));
        let size = end.unwrap_or(name.len());
        (size > 0).then_some(start.len() + size)
    };
    let drive = text.chars().next().filter(char::is_ascii_alphabetic);
    let folder = HOMES.iter().find_map(|start| named(start));
    let folder = folder.map(|size| (size, '/'));
    folder.or_else(|| Some((named(&format!(r"{}:\Users\", drive?))?, '\\')))
}

/// Texts that stand below each other without the keys in them, and whether other words were
/// hidden too.
fn without_shared_keys(texts: Vec<String>) -> (Vec<String>, bool) {
    let whole = texts.join("\n");
    let keys = Keys::of(&whole);
    if keys.places.is_empty() {
        return (texts, false);
    }
    let mut start = 0;
    let safe = texts.iter().map(|text| {
        let safe = filled(text, start, &keys.places, HIDDEN);
        start += text.len() + 1;
        safe
    });
    (safe.collect(), keys.hide_others)
}

/// Where private keys are, each up to its end or else all that follows. Of one without its
/// beginning, the lines before its end count.
struct Keys {
    places: Vec<Range<usize>>,
    /// There are other words between the first and the last line of one, or the last one has no
    /// end and any words behind it.
    hide_others: bool,
}

impl Keys {
    fn of(text: &str) -> Self {
        let mut places: Vec<Range<usize>> = Vec::new();
        let mut done = 0;
        let mut open = None;
        let mut hide_others = false;
        for edge in key_edges(text) {
            hide_others |= open.is_some() && has_others(&text[done..edge.at.start]);
            let start = open.unwrap_or_else(|| {
                if edge.is_begin {
                    edge.at.start
                } else {
                    done + start_of_rest(&text[done..edge.at.start])
                }
            });
            open = edge.is_begin.then_some(start);
            done = edge.at.end;
            if open.is_none() {
                places.push(start..done);
            }
        }
        places.extend(open.map(|start| start..text.len()));
        hide_others |= open.is_some() && text[done..].contains(char::is_alphanumeric);
        Self {
            places,
            hide_others,
        }
    }
}

/// This text `with` something else at each of these places. They are places in a longer text, in
/// which this one begins at `start`.
fn filled(text: &str, start: usize, places: &[Range<usize>], with: &str) -> String {
    let mut safe = String::with_capacity(text.len());
    let mut done = 0;
    for place in places {
        let from = place.start.saturating_sub(start).min(text.len());
        let to = place.end.saturating_sub(start).min(text.len());
        if from < to {
            safe += &text[done..from];
            safe += with;
            done = to;
        }
    }
    safe + &text[done..]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clean::clean_lines;

    /// No scanner for secrets should find one in this file.
    fn made_up(start: &str) -> String {
        format!("{start}{}", "a1B2".repeat(10))
    }

    fn knows_blue() -> Hiding {
        Hiding::new(&KnownLogins::hidden_by(|text| {
            text.replace("blue42", HIDDEN)
        }))
    }

    #[test]
    fn a_known_login_is_hidden_whatever_its_form() {
        let texts = ["It is blue\u{200b}42.".to_string(), "Nothing".into()];

        let (all, one) = (knows_blue(), knows_blue());

        assert_eq!(all.all(&texts), ["It is (hidden).", "Nothing"]);
        assert_eq!(one.one_of(&texts, 0), "It is (hidden).");
        for hiding in [all, one] {
            assert!(hiding.gaps().has_hidden && !hiding.gaps().lacks_words);
        }
        let other = knows_blue();
        assert_eq!(other.one_of(&texts, 1), "Nothing");
        assert_eq!(other.gaps(), Gaps::default());
    }

    /// They have said yes to what looks like a secret.
    #[test]
    fn only_a_known_login_is_hidden_in_the_words_of_the_user() {
        let hiding = knows_blue();
        let words = format!(
            "Try {}\u{200b}\nin /home/alex/shop",
            crate::domain::samples::token()
        );

        assert_eq!(hiding.of_user(&words), words);
        assert_eq!(hiding.gaps(), Gaps::default());
        assert_eq!(
            hiding.of_user("Try blue\u{200b}42\nnow"),
            "Try (hidden)\nnow"
        );
        assert!(hiding.gaps().has_hidden && !hiding.gaps().lacks_words);
    }

    /// Many editors write a sign like this, and nobody sees it on the page.
    #[test]
    fn a_token_with_backslashes_of_markdown_is_hidden() {
        let token = made_up("ghp_");
        let escaped = token.replace('_', r"\_");
        for (text, safe) in [
            (format!("a {escaped}, b"), "a (hidden), b"),
            // No other backslash goes, or somebody would be called.
            (format!(r"\@log \*{escaped}\*"), r"\@log \*(hidden)\*"),
            (format!("{token} and {escaped}"), "(hidden) and (hidden)"),
            (format!("{escaped} and {token}"), "(hidden) and (hidden)"),
            (
                r"postgres\://shop\:pa55@db".into(),
                r"postgres\://(hidden)@db",
            ),
        ] {
            assert_eq!(code_without_secrets(&text), safe, "{text}");
            assert!(shows_secret(&text));
        }
        for text in [r"C:\_new\table \@log", r"\\_", r"a\"] {
            assert_eq!(code_without_secrets(text), text);
        }
    }

    /// Half of a secret is found by nobody later, except if it still looks like one up to the cut.
    #[test]
    fn a_text_is_cut_beside_its_secrets() {
        let token = made_up("ghp_");
        let row = "a1B2".repeat(16);
        let end = format!("-----END {} KEY-----", "PRIVATE");
        for (text, most, expected) in [
            // The first `@` would end a password that goes on.
            (
                "postgres://shop:pa@55word@db".into(),
                21,
                "postgres://…".into(),
            ),
            // Nothing of it is cut, only the `@` behind it.
            (
                "postgres://shop:pa55word@db".into(),
                24,
                "postgres://…".into(),
            ),
            // The last line would be found alone, but not the one above it.
            (
                format!("For it:\n{row}\n{token}\n{end}"),
                100,
                "For it:\n…".into(),
            ),
            (
                format!("For [31mghp_[0m{} it", &token[4..]),
                12,
                "For …".into(),
            ),
            (
                format!("For it {token}"),
                41,
                format!("For it {}…", &token[..34]),
            ),
            ("See [31mred[0m words".into(), 9, "See [31mr…".into()),
            (token.clone(), 44, token.clone()),
        ] {
            assert_eq!(cut_before_hidden(&text, most), expected);
        }
    }

    #[test]
    fn what_looks_like_a_token_is_hidden() {
        for start in [
            "ghp_",
            "gho_",
            "github_pat_",
            "glpat-",
            "sk-ant-",
            "sk-",
            "xoxb-",
            "AKIA",
            "AIza",
            "ATATT3",
            "npm_",
            "hf_",
            "eyJ",
        ] {
            let token = made_up(start);
            assert_eq!(
                without_tokens(&format!("a `{token}`, b")),
                "a `(hidden)`, b",
                "{start}"
            );
            assert_eq!(without_tokens(&format!("KEY={token}")), "KEY=(hidden)");
            assert_eq!(without_tokens(&format!("{token}. B")), "(hidden). B");
        }
        let three = format!("{}.{}.x-_1", made_up("eyJ"), made_up(""));
        assert_eq!(
            without_tokens(&format!("{three} {three}")),
            "(hidden) (hidden)"
        );
        let header = format!("Bearer {}", made_up(""));
        assert_eq!(without_tokens(&header), "(hidden)");
        let age = format!("AGE-SECRET-KEY-1{}", "QQ7".repeat(19));
        assert_eq!(without_tokens(&age), "(hidden)");
    }

    #[test]
    fn code_keeps_its_paths() {
        let code = |login: &str| format!("COPY {login} /home/node/app /root/app");
        let key = format!("-----BEGIN {}-----MII-----END KEY-----", "PRIVATE KEY");

        for secret in [made_up("ghp_"), key] {
            assert_eq!(code_without_secrets(&code(&secret)), code("(hidden)"));
        }
    }

    #[test]
    fn a_token_is_found_behind_other_signs() {
        for (start, before) in [
            ("ghp_", "x"),
            ("ghs_", r"\n"),
            ("glpat-", "m"),
            ("sk-", r"\n"),
            ("sk-", r"\t"),
            ("sk-", r"\r"),
            ("hf_", "%3D"),
            ("sk-", "sk-learn, "),
        ] {
            let text = format!("{before}{}", made_up(start));
            assert_eq!(without_tokens(&text), format!("{before}(hidden)"));
        }
        for before in ["%zz", "%3", "n"] {
            let text = format!("{before}{}", made_up("hf_"));
            assert_eq!(without_tokens(&text), text);
        }
    }

    /// Reading each word again from every place in it would take minutes.
    #[test]
    fn a_long_word_is_read_once() {
        for piece in ["sk-", "://a:", "Bearer ", "basic "] {
            let text = piece.repeat(400_000 / piece.len());
            assert_eq!(without_tokens(&text), text, "{piece}");
        }
        let dashes = "-----";
        for piece in [
            format!("{dashes}BEGIN "),
            format!("{dashes}BEGIN a{dashes}"),
            "-".into(),
            "Bearer  ".into(),
            "basic  : ".into(),
            format!("basic{}", " ".repeat(399_995)),
            "\u{1b}[".into(),
        ] {
            let text = piece.repeat(400_000 / piece.len());
            assert_eq!(code_without_secrets(&text).is_empty(), text.is_empty());
        }
        let edge = |word: &str| format!("{dashes}{word} PRIVATE KEY{dashes}");
        let ends = format!("ab\n{}", edge("END")).repeat(30_000);
        assert_eq!(code_without_secrets(&ends), "(hidden)".repeat(30_000));
        let keys = (edge("BEGIN") + "a" + &edge("END")).repeat(30_000);
        assert_eq!(code_without_secrets(&keys), "(hidden)".repeat(30_000));
    }

    #[test]
    fn a_login_in_a_header_is_hidden() {
        for (text, expected) in [
            (
                "'Authorization: Basic YWxleDpwYXNz' b",
                "'Authorization: Basic (hidden)' b",
            ),
            (
                r#"{"authorization": "basic YTpiCg=="}"#,
                r#"{"authorization": "basic (hidden)"}"#,
            ),
        ] {
            assert_eq!(without_tokens(text), expected);
        }
    }

    #[test]
    fn a_home_folder_has_no_name() {
        for (text, expected) in [
            ("/home/alex/a /Users/a.b-c_d/e", "~/a ~/e"),
            ("(/root/a) file:///home/alex/a", "(~/a) file://~/a"),
            (r"C:\Users\alex\a", "~/a"),
            ("/mnt/c/Users/alex/a", "~/a"),
            ("/var/home/alex/a", "~/a"),
            (r"a\n/home/alex/b", r"a\n~/b"),
        ] {
            assert_eq!(without_homes(text), expected);
        }
        for text in [
            "https://a.example/home/alex/a",
            "https://home/alex/a",
            "src/home/page/a",
            "./home/page/a",
            "/home/<name>/a /home//a",
            "the page /home/settings, and /home/",
            "/homes/a/b",
            r"C:\Users",
        ] {
            assert_eq!(without_homes(text), text);
        }
    }

    #[test]
    fn a_password_in_an_address_is_hidden() {
        for (text, expected) in [
            (
                "postgres://shop:pa55@db.example/pay",
                "postgres://(hidden)@db.example/pay",
            ),
            (
                "postgres://shop:p@55/w@db.example/pay",
                "postgres://(hidden)@db.example/pay",
            ),
            (
                "\"redis://:p/w1@a.example\", b@c",
                "\"redis://(hidden)@a.example\", b@c",
            ),
            (
                "https://a1B2@git.example/x",
                "https://(hidden)@git.example/x",
            ),
            (
                "http://a.example:80/@b/c http://a.example/@b",
                "http://a.example:80/@b/c http://a.example/@b",
            ),
            ("x://a:b@c x://d:e@f", "x://(hidden)@c x://(hidden)@f"),
            ("https://:x@a.example", "https://(hidden)@a.example"),
            ("https://a.example/x:y@z", "https://a.example/x:y@z"),
            ("ssh://git@a.example", "ssh://git@a.example"),
            ("<x://a:b@c>d@e", "<x://(hidden)@c>d@e"),
            ("x://a:b@c'd@e", "x://(hidden)@c'd@e"),
            ("http://a:1 b@c", "http://a:1 b@c"),
        ] {
            assert_eq!(without_tokens(text), expected);
        }
    }

    #[test]
    fn a_private_key_is_hidden_up_to_its_end() {
        let dashes = "-----";
        let start = format!("{dashes}BEGIN RSA PRIVATE KEY{dashes}\nabc\n");
        let end = format!("{dashes}END RSA PRIVATE KEY{dashes}");
        assert_eq!(
            without_secrets(&format!("a {start}{end} b")),
            "a (hidden) b"
        );
        assert_eq!(without_secrets(&format!("a {start}")), "a (hidden)");
        assert_eq!(without_secrets(&format!("a --{start}")), "a --(hidden)");
        assert_eq!(
            without_secrets(&format!("{start}{end}{start}{end}")),
            "(hidden)(hidden)"
        );
        let whole = format!(
            "{dashes}BEGIN PGP PRIVATE KEY BLOCK{dashes}\nabc\n{dashes}END PGP PRIVATE KEY BLOCK{dashes}"
        );
        assert_eq!(without_secrets(&whole), "(hidden)");
        assert_eq!(
            without_secrets(&format!("{start}{dashes}ENDx{dashes} b")),
            "(hidden)"
        );
        let public = format!("{dashes}BEGIN PUBLIC KEY{dashes} the PRIVATE KEY{dashes}");
        assert_eq!(without_secrets(&public), public);
    }

    /// They come along when somebody copies from a page, and are gone before a text is sent.
    #[test]
    fn a_sign_that_nobody_sees_hides_no_secret() {
        let split = |text: &str, sign: char| {
            let (start, end) = text.split_at(text.len() / 2);
            format!("{start}{sign}{end}")
        };
        let dashes = "-----";
        let begin = format!("{dashes}BEGIN PRIVATE KEY{dashes}");
        for sign in ['\u{200b}', '\u{ad}', '\u{202e}', '\u{feff}', '\u{7}'] {
            let token = split(&made_up("ghp_"), sign);
            let key = format!("{}\nabc", split(&begin, sign));
            for secret in [token, key, format!("x://a:{sign}b@")] {
                let text = format!("a {secret}");
                for safe in [without_secrets(&text), code_without_secrets(&text)] {
                    let is_safe = !safe.contains("a1B2") && !safe.contains("abc");
                    assert!(is_safe && safe.contains("(hidden)"), "{sign:?}");
                }
            }
            assert_eq!(without_secrets(&split("/home/anna/a.rs", sign)), "~/a.rs");
        }
        // This one becomes a space.
        let key = begin.replace("PRIVATE ", "PRIVATE\u{2028}") + "abc";
        assert_eq!(code_without_secrets(&key), "(hidden)");
    }

    /// Pages have spaces that break no line, and these come along too.
    #[test]
    fn any_space_counts_as_one() {
        let dashes = "-----";
        let edge = |word: &str| format!("{dashes}{word} RSA PRIVATE KEY{dashes}");
        let key = format!("{}\nabc\n{}", edge("BEGIN"), edge("END"));
        let bearer = made_up("Bearer ");
        for space in ["\u{a0}", "\u{202f}", "\t", "  ", " \u{a0}\t"] {
            for secret in [&key, &bearer] {
                let safe = without_secrets(&format!("a {} b", secret.replace(' ', space)));
                assert_eq!(safe, "a (hidden) b", "{space:?}");
            }
            for between in [":", "\":", ": \"", "\\\":\\\""] {
                let start = format!("Authorization{between}{space}basic{space}");
                let safe = without_secrets(&format!("{start}YTpiCg== b"));
                assert_eq!(safe, format!("{start}(hidden) b"), "{between} {space:?}");
            }
        }
        assert_eq!(without_secrets("10\u{a0}€"), "10\u{a0}€");
    }

    /// GitHub shows only the last lines above a comment, and people copy only a part.
    #[test]
    fn the_end_of_a_key_is_hidden_without_its_beginning() {
        let dashes = "-----";
        let end = format!("{dashes}END RSA PRIVATE KEY{dashes}");
        let long = "a1B2".repeat(16);
        for (text, expected) in [
            (
                format!("Why?\n{long}\n{long}\nab+/=\n{end}\nb"),
                "Why?\n(hidden)\nb",
            ),
            (
                format!("It is here:\n\n{long}\n\n{end}"),
                "It is here:\n\n(hidden)",
            ),
            (
                format!("> a b\n> {long}\n> ab=\n> {end}"),
                "> a b\n(hidden)",
            ),
            (
                format!("a\r\n\t\"{long}\\n\" +\r\n\t\"{end}\""),
                "(hidden)\"",
            ),
            (
                format!("key = \"{long}\\nab=\\n{end}\\n\""),
                "key = \"(hidden)\\n\"",
            ),
            (format!("Word\nkey = \"ab{end}"), "Word\nkey = \"(hidden)"),
            (
                format!("The last line is {end}"),
                "The last line is (hidden)",
            ),
            (
                format!("Two words\n{end} b {end}"),
                "Two words\n(hidden) b (hidden)",
            ),
        ] {
            assert_eq!(without_secrets(&text), expected);
        }
        let public = format!("{long}\n{}", end.replace("PRIVATE", "PUBLIC"));
        assert_eq!(without_secrets(&public), public);
    }

    /// The start of a text in code can have a letter, and a space can be written as one.
    #[test]
    fn a_login_in_a_header_is_found_in_code() {
        for start in [
            "Authorization=b\"Basic ",
            "Authorization: b'Basic ",
            "Authorization = f\"Basic ",
            "\"Authorization:\\tBasic ",
            "\"Authorization:\\nBasic ",
            "\"authorization\":    rb\"basic ",
        ] {
            let safe = without_secrets(&format!("{start}YTpiCg=="));
            assert_eq!(safe, format!("{start}(hidden)"));
        }
    }

    /// In a quoted difference, or as programs show the lines of a file.
    #[test]
    fn the_end_of_a_key_is_hidden_behind_other_signs() {
        let dashes = "-----";
        let end = format!("{dashes}END RSA PRIVATE KEY{dashes}");
        let long = "a1B2".repeat(16);
        for before in [
            "-",
            "+",
            "    31\t",
            "a.pem:30:",
            "a.pem-30-",
            "# ",
            "// ",
            " * ",
            "> - ",
        ] {
            for last in [vec!["ab+/="], vec!["ab", "=a1B"], vec![]] {
                let lines = [vec![&*long, &*long], last, vec![&*end]].concat();
                let lines: Vec<_> = lines.iter().map(|line| format!("{before}{line}")).collect();
                let safe = without_secrets(&format!("Why is it\nhere?\n{}\nb", lines.join("\n")));
                assert_eq!(safe, "Why is it\nhere?\n(hidden)\nb", "{before}");
            }
        }
        let code = format!("key = 'a b\\n' +\n  '{long}\\n' +\n  'ab=\\n' +\n  '{end}'");
        assert_eq!(without_secrets(&code), "key = 'a b\\n' +\n(hidden)'");
        let text = format!("{long}\nb c\n-{long}\n\n\n\n-ab=\n-{end}");
        assert_eq!(without_secrets(&text), format!("{long}\nb c\n(hidden)"));
        // Words above it are no part of it.
        for text in ["- one\n- two\n- ", "1 a b\n2 "] {
            let safe = without_secrets(&format!("{long}\n\n{text}\n{text}{end}"));
            assert_eq!(safe, format!("{long}\n\n{text}\n{text}(hidden)"));
        }
    }

    #[test]
    fn a_key_is_hidden_across_texts() {
        let dashes = "-----";
        let long = "a1B2".repeat(16);
        let begin = format!("{dashes}BEGIN PRIVATE KEY{dashes}");
        let end = begin.replace("BEGIN", "END");
        let color = |line: &str| line.replace("PRIVATE", "\u{1b}[31mPRI\u{1b}[0mVATE");
        let colored = (color(&begin), color(&end));
        let owned =
            |texts: &[&str]| -> Vec<String> { texts.iter().copied().map(Into::into).collect() };
        let safe = |texts: &[&str]| all_without_secrets(&owned(texts));
        let known = |texts: &[&str], has_more: bool| (owned(texts), has_more);
        for (begin, end) in [(begin, end.clone()), colored] {
            let first = format!("a {begin}");
            let last = format!("{end} b");
            assert_eq!(
                safe(&["é", &first, &long, "", "ab=", &last, "ghp_", "c"]),
                known(
                    &[
                        "é",
                        "a (hidden)",
                        "(hidden)",
                        "",
                        "(hidden)",
                        "(hidden) b",
                        "ghp_",
                        "c"
                    ],
                    false
                )
            );
            let whole = format!("{first}\n{long}\n{last}");
            assert_eq!(safe(&[&whole, "c"]), known(&["a (hidden) b", "c"], false));
            assert_eq!(
                safe(&["c", &first, "d"]),
                known(&["c", "a (hidden)", "(hidden)"], true)
            );
            // Nothing but the end of a sentence is lost here.
            let sentence = format!("{first}.");
            assert_eq!(safe(&["c", &sentence]), known(&["c", "a (hidden)"], false));
        }
        assert_eq!(
            safe(&["a b", &long, &end]),
            known(&["a b", "(hidden)", "(hidden)"], false)
        );
        assert_eq!(safe(&[]), known(&[], false));
        let token = format!("a ghp_{long} /home/anna/b");
        assert_eq!(safe(&[&token, "c"]), known(&["a (hidden) ~/b", "c"], false));
    }

    #[test]
    fn what_is_hidden_with_a_key_is_told() {
        let dashes = "-----";
        let begin = format!("{dashes}BEGIN PRIVATE KEY{dashes}");
        let end = begin.replace("BEGIN", "END");
        let long = "a1B2".repeat(16);
        let is_told = |between: &str| {
            let text = format!("a {begin}{between}{end} b");
            let (texts, is_told) = all_without_secrets(&[text]);
            assert_eq!(texts, ["a (hidden) b"]);
            is_told
        };
        for of_key in [
            format!("\n{long}\n{long}\nab+/=\n=a1B\n"),
            format!("\nProc-Type: 4,ENCRYPTED\nDEK-Info: AES-128-CBC,A1B2\n\n{long}\nab=\n"),
            format!("\nVersion: GnuPG v2\nComment: made up for this\n\n{long}\n"),
            // As programs show the lines of a file, or a part of code.
            format!("\n+{long}\n+ab=\n+"),
            format!("\na.pem-30-{long}\na.pem-31-ab=\na.pem:32:"),
            format!("\n    30\t{long}\n    31\tab=\n    32\t"),
            format!("\\n' +\n  '{long}\\n' +\n  'ab=\\n' +\n  '"),
            format!("\n> - {long}\n> - ab=\n> - "),
            format!(" {long} {long} ab= "),
            " and ends with ".into(),
            "\n".into(),
        ] {
            assert!(!is_told(&of_key), "{of_key}");
        }
        for other in [
            "\nRefunds take three days\n".into(),
            "\nVisa works\n".into(),
            format!("\n{long}\nab=\n\nNote: it is old\n"),
            format!("\nIt is {long}\n"),
            " in it.\nIt ends with ".into(),
        ] {
            assert!(is_told(&other), "{other}");
        }
    }

    #[test]
    fn a_backslash_of_markdown_hides_no_secret() {
        let long = "a1B2".repeat(10);
        for start in ["ghp\\_", "github\\_pat\\_", "glpat\\-", "npm\\_"] {
            assert!(shows_secret(&format!("a {start}{long}")), "{start}");
        }
        for text in ["a \\* b", "C:\\a\\_b", "\\", "a\\"] {
            assert!(!shows_secret(text), "{text}");
        }
    }

    /// Programs color what they found, also only a part of it.
    #[test]
    fn colors_hide_no_secret() {
        let token = made_up("ghp_");
        let (start, rest) = token.split_at(4);
        for text in [
            format!("\u{1b}[01;31m\u{1b}[K{start}\u{1b}[m\u{1b}[K{rest}\u{1b}[0m"),
            format!("{start}\u{1b}[1;38:5:9m{rest}"),
            format!("{start}\u{1b}(B\u{1b}[m{rest}"),
            // Neither ends where the token begins, so nothing of it may go with them.
            format!("\u{1b}{token}"),
            format!("\u{1b}[31{token}"),
        ] {
            // Many texts are clean already.
            for text in [clean_lines(&text), text] {
                let safe = without_secrets(&text);
                assert!(safe.ends_with("(hidden)"), "{}", text.len());
            }
        }
        // Nothing else changes in a text without such a secret.
        let text = format!("[main] [1mb {}", made_up("ghp_"));
        assert_eq!(without_secrets(&text), "[main] [1mb (hidden)");
    }

    #[test]
    fn lines_tabs_and_signs_that_belong_to_a_word_stay() {
        for text in [
            "a\n\tb\t c\n",
            "👩\u{200d}💻 1\u{fe0f}\u{20e3}",
            "می\u{200c}خواهم",
        ] {
            assert_eq!(without_secrets(text), text);
            assert_eq!(code_without_secrets(text), text);
        }
        assert_eq!(code_without_secrets("a\r\nb\r\n"), "a\nb\n");
    }

    #[test]
    fn other_words_stay() {
        for text in [
            "",
            "risk-free-and-very-long-name-1",
            "sk-learn-with-a-very-long-name",
            "ghp_short1",
            "AKIAx",
            "risk-a1B2a1B2a1B2a1B2a1B2",
            "hf_1-sk-learnwithaverylongname",
            // Words and names can end like the start of a token.
            "weighs_correctly_in_2_different_units",
            "raghu_and_anna_pay_with_2_cards",
            "sorgho_and_other_grain_in_2_sizes",
            "linuxapp-with-cards-version-2",
            "Authorization: Basic authentication",
            "Basic a1B2a1B2a1B2",
            "authorization: a, b, c, d, e, f, g, and Basic A1",
            "a -----BEGIN b",
            "Bearer of good news, 1",
            "Bearera1B2a1B2a1B2a1B2a1B2a1B2",
            "authorization: basicA1",
        ] {
            assert_eq!(without_secrets(text), text);
        }
    }
}
