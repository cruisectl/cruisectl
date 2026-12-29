//! What a sentence says that can be checked: names, numbers, lengths of time and addresses. A
//! reader takes them for facts, so a sentence may only have those of its entries.

use std::collections::HashSet;

/// They look like the one on a keyboard, and an AI likes to write them.
const HYPHENS: [char; 6] = [
    '\u{2010}', '\u{2011}', '\u{2012}', '\u{2013}', '\u{2212}', '\u{FE63}',
];

/// In the languages that reports are likely to have. "One" says too often something else, and
/// so do "due" and "once".
const NUMBERS: [(&str, &[&str]); 24] = [
    ("2", &["two", "zwei", "deux", "dos"]),
    ("3", &["three", "drei", "trois", "tres"]),
    ("4", &["four", "vier", "quatre", "cuatro"]),
    ("5", &["five", "fünf", "cinq", "cinco"]),
    ("6", &["six", "sechs", "seis"]),
    ("7", &["seven", "sieben", "sept", "siete"]),
    ("8", &["eight", "acht", "huit", "ocho"]),
    ("9", &["nine", "neun", "neuf", "nueve"]),
    ("10", &["ten", "zehn", "dix", "diez"]),
    ("11", &["eleven", "elf", "onze"]),
    (
        "12",
        &["twelve", "zwölf", "douze", "doce", "dozen", "dutzend"],
    ),
    ("13", &["thirteen", "dreizehn", "treize", "trece"]),
    ("14", &["fourteen", "vierzehn", "quatorze", "catorce"]),
    ("15", &["fifteen", "fünfzehn", "quinze", "quince"]),
    ("16", &["sixteen", "sechzehn", "seize"]),
    ("17", &["seventeen", "siebzehn"]),
    ("18", &["eighteen", "achtzehn"]),
    ("19", &["nineteen", "neunzehn"]),
    ("20", &["twenty", "zwanzig", "vingt", "veinte"]),
    ("30", &["thirty", "dreißig", "trente", "treinta"]),
    ("50", &["fifty", "fünfzig", "cinquante", "cincuenta"]),
    ("dozens", &["dozens", "dutzende", "docenas"]),
    ("100", &["hundred", "hundreds", "hundert", "hunderte"]),
    ("1000", &["thousand", "thousands", "tausend", "tausende"]),
];

/// The same time counts in another form or language too.
const TIMES: [(&str, &[&str]); 8] = [
    (
        "second",
        &[
            "seconds", "secs", "sekunde", "sekunden", "secondes", "segundos", "secondi",
        ],
    ),
    (
        "minute",
        &[
            "min", "mins", "minute", "minutes", "minuten", "minuto", "minutos", "minuti", "minuut",
        ],
    ),
    (
        "hour",
        &[
            "h", "hr", "hrs", "hour", "hours", "hourly", "stunde", "stunden", "heure", "heures",
            "hora", "horas", "ore", "uur", "uren",
        ],
    ),
    (
        "part of a day",
        &[
            "morning",
            "afternoon",
            "evening",
            "night",
            "overnight",
            "weekend",
            "vormittag",
            "nachmittag",
            "wochenende",
        ],
    ),
    (
        "day",
        &[
            "day",
            "days",
            "tag",
            "tage",
            "tagen",
            "jour",
            "jours",
            "journée",
            "journées",
            "día",
            "días",
            "dia",
            "dias",
            "giorno",
            "giorni",
            "dag",
            "dagen",
        ],
    ),
    (
        "week",
        &[
            "week",
            "weeks",
            "woche",
            "wochen",
            "semaine",
            "semaines",
            "semana",
            "semanas",
            "settimana",
            "settimane",
            "weken",
        ],
    ),
    (
        "month",
        &[
            "month", "months", "monat", "monate", "monaten", "mois", "meses", "mese", "mesi",
            "maand", "maanden",
        ],
    ),
    (
        "year",
        &[
            "year", "years", "jahr", "jahre", "jahren", "année", "années", "año", "años", "anno",
            "anni", "jaar", "jaren",
        ],
    ),
];

/// A "tag" in English is no day.
const BEFORE_TAG: [&str; 9] = [
    "ein", "einen", "einem", "jeden", "pro", "ganzen", "ganzer", "halben", "halber",
];

/// Whether the text says nothing of this kind that its sources don't have.
pub(in crate::ai) fn has_only_claims_of(text: &str, sources: &str) -> bool {
    let (text, sources) = (Claims::of(text), Claims::of(sources));
    let is_known = |pr: &String| sources.prs.iter().any(|known| is_same_pr(pr, known));
    text.keys.is_subset(&sources.keys)
        && text.prs.iter().all(is_known)
        && text.numbers.is_subset(&sources.numbers)
        && text.times.is_subset(&sources.times)
        && text.addresses.is_subset(&sources.addresses)
}

/// `#7` and `pay#7` are short for `shop/pay#7`.
fn is_same_pr(short: &str, whole: &str) -> bool {
    let before = whole.strip_suffix(short);
    before
        .is_some_and(|before| before.is_empty() || short.starts_with('#') || before.ends_with('/'))
}

#[derive(Default)]
struct Claims {
    /// What looks like the key of a story.
    keys: HashSet<String>,
    /// Pull requests, and issues on GitHub.
    prs: HashSet<String>,
    /// Those that are no part of a name. Words with digits count as a whole, such as the ID of
    /// a commit.
    numbers: HashSet<String>,
    times: HashSet<String>,
    addresses: HashSet<String>,
}

impl Claims {
    fn of(text: &str) -> Self {
        let text = text.to_lowercase().replace(HYPHENS, "-");
        let mut claims = Self {
            addresses: addresses(&text),
            ..Self::default()
        };
        let text = with_decimals(&text);
        let mut rest = String::new();
        for word in text.split(|c: char| !c.is_alphanumeric() && !"-_./#".contains(c)) {
            let after = claims.take_pr(word).unwrap_or(word);
            for part in after.split(['/', '_', '#']) {
                claims.take_keys(part, &mut rest);
            }
        }
        claims.numbers = numbers(&rest);
        claims.times = times(&rest);
        claims
    }

    /// Returns what comes after it.
    fn take_pr<'a>(&mut self, word: &'a str) -> Option<&'a str> {
        let (repo, after) = word.split_once('#')?;
        let rest = after.trim_start_matches(|c: char| c.is_ascii_digit());
        let number = &after[..after.len() - rest.len()];
        if number.is_empty() {
            return None;
        }
        self.prs.insert(format!("{repo}#{number}"));
        Some(rest)
    }

    /// `feat-pay-142` has one too, and `2-3` is no number. Everything else goes to the rest.
    fn take_keys(&mut self, part: &str, rest: &mut String) {
        let mut words = part.split('-').peekable();
        while let Some(word) = words.next() {
            let is_number =
                |next: &&str| !next.is_empty() && next.chars().all(|c| c.is_ascii_digit());
            if let Some(number) = words.next_if(is_number) {
                self.keys.insert(format!("{word}-{number}"));
            } else {
                rest.push_str(word);
                rest.push(' ');
            }
        }
    }
}

/// With a point only inside of a number, where some languages have a comma.
fn with_decimals(text: &str) -> String {
    let mut before = ' ';
    let mut chars = text.chars().peekable();
    let mut all = String::new();
    while let Some(c) = chars.next() {
        let is_inside = before.is_ascii_digit() && chars.peek().is_some_and(char::is_ascii_digit);
        all.push(match c {
            '.' | ',' if is_inside => '.',
            '.' | ',' => ' ',
            c => c,
        });
        before = c;
    }
    all
}

/// `007` is the same as `7`.
fn numbers(text: &str) -> HashSet<String> {
    let words = text.split(|c: char| !c.is_alphanumeric() && c != '.');
    let numbers = words.filter_map(|word| {
        if word.contains(char::is_numeric) {
            return Some(word.trim_start_matches('0'));
        }
        named(&NUMBERS, word)
    });
    numbers.map(Into::into).collect()
}

fn times(text: &str) -> HashSet<String> {
    let words = text.split(|c: char| !c.is_alphabetic());
    let mut before = "";
    let mut times = HashSet::new();
    for word in words.filter(|word| !word.is_empty()) {
        let is_time = match word {
            "tag" => BEFORE_TAG.contains(&before),
            // As in "mettre à jour", to update.
            "jour" => before != "à",
            _ => true,
        };
        times.extend(named(&TIMES, word).filter(|_| is_time).map(String::from));
        before = word;
    }
    times
}

fn named(all: &[(&'static str, &[&str])], word: &str) -> Option<&'static str> {
    let mut all = all.iter();
    all.find(|(_, words)| words.contains(&word))
        .map(|(name, _)| *name)
}

/// What many programs turn into a link by themselves: a host, or somebody's address. The name
/// of a file can look like one.
fn addresses(text: &str) -> HashSet<String> {
    let words = text.split(|c: char| !c.is_alphanumeric() && !"-_.@".contains(c));
    let words = words.map(|word| word.trim_matches(['-', '_', '.', '@']));
    let is_address = |word: &&str| {
        let is_end = |end: &str| end.starts_with(char::is_alphabetic) && end.chars().count() > 1;
        let end = word.rsplit_once('.');
        word.contains('@') || end.is_some_and(|(_, end)| is_end(end))
    };
    words.filter(is_address).map(Into::into).collect()
}
