//! What a text says as Markdown, to look for issues in it.
//!
//! Bots copy the notes of other repos into pull requests, with links such as
//! `[#42](https://github.com/up/stream/issues/42)`. So a link counts as its address and not as
//! its words. In code, GitHub links nothing.

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

use crate::github::prs::without_comments;

/// Elements whose words don't count.
const HIDING: [&str; 3] = ["a", "code", "pre"];

/// The words of a text, with links as their addresses, and without code and pictures.
pub(super) fn shown(text: &str) -> String {
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut shown = Shown::default();
    // What GitHub doesn't show there is mostly an example from a template.
    for event in Parser::new_ext(&without_comments(text), options) {
        shown.take(event);
    }
    shown.words
}

/// A title is no Markdown, apart from code between backticks.
pub(super) fn without_code(title: &str) -> String {
    let parts: Vec<&str> = title.split('`').collect();
    // The last backtick can be alone.
    let is_shown = |at: &usize| at.is_multiple_of(2) || at + 1 == parts.len();
    let shown = (0..parts.len()).filter(is_shown).map(|at| parts[at]);
    shown.collect::<Vec<_>>().join(" ")
}

#[derive(Default)]
struct Shown {
    words: String,
    /// The lines of a block of HTML, since a tag can go over several.
    html: String,
    /// In how many links, pictures and blocks of code the next words are.
    depth: usize,
    /// The element of HTML that hides the next words until it ends.
    hidden_in: Option<String>,
}

impl Shown {
    fn take(&mut self, event: Event) {
        match event {
            Event::Text(words) => self.add(&words),
            Event::Html(line) => self.html.push_str(&line),
            Event::InlineHtml(tag) => self.markup(&tag),
            Event::End(TagEnd::HtmlBlock) => {
                let html = std::mem::take(&mut self.html);
                self.markup(&html);
                self.add(" ");
            }
            Event::Start(Tag::Link { dest_url, .. }) => {
                self.address(&dest_url);
                self.depth += 1;
            }
            Event::Start(Tag::Image { .. } | Tag::CodeBlock(_)) => self.depth += 1,
            Event::End(TagEnd::Link | TagEnd::Image | TagEnd::CodeBlock) => {
                self.depth = self.depth.saturating_sub(1);
            }
            // These can stand within a name.
            Event::Start(Tag::Emphasis | Tag::Strong | Tag::Strikethrough)
            | Event::End(TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough) => {}
            _ => self.add(" "),
        }
    }

    fn add(&mut self, words: &str) {
        if self.depth == 0 && self.hidden_in.is_none() {
            self.words.push_str(words);
        }
    }

    fn address(&mut self, address: &str) {
        // What follows is a place on the page, and no number of an issue.
        let page = address.split('#').next().unwrap_or_default();
        self.add(&format!(" {page} "));
    }

    fn markup(&mut self, html: &str) {
        let mut rest = html;
        while let Some((before, after)) = rest.split_once('<') {
            self.add(before);
            let Some((tag, after)) = after.split_once('>') else {
                return;
            };
            self.tag(tag);
            rest = after;
        }
        self.add(rest);
    }

    fn tag(&mut self, tag: &str) {
        self.add(" ");
        let (is_end, tag) = tag
            .strip_prefix('/')
            .map_or((false, tag), |tag| (true, tag));
        let name = tag.split(|c: char| !c.is_ascii_alphanumeric()).next();
        let name = name.unwrap_or_default().to_ascii_lowercase();
        if is_end {
            self.hidden_in.take_if(|hiding| *hiding == name);
            return;
        }
        let href = href(tag);
        if name == "a" {
            self.address(href.unwrap_or_default());
        }
        // Without an address, it is only a place to go to, which often has no end.
        let is_hiding = HIDING.contains(&&*name) && (name != "a" || href.is_some());
        if self.hidden_in.is_none() && is_hiding {
            self.hidden_in = Some(name);
        }
    }
}

/// The address in the tag of a link.
fn href(tag: &str) -> Option<&str> {
    let at = tag.to_ascii_lowercase().find("href")?;
    let value = tag[at + "href".len()..].trim_start();
    let value = value.strip_prefix('=').unwrap_or_default().trim_start();
    let quote = value.chars().next().filter(|c| "\"'".contains(*c));
    match quote {
        Some(quote) => value[1..].split(quote).next(),
        None => value.split_whitespace().next().or(Some("")),
    }
}
