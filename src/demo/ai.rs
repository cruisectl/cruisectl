//! The AI of the demo. It starts no program and sends nothing: its answer is
//! made up from the note, or from what it is about.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::json;
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;

use crate::ai::{AiError, Answer, Choice, Job, Login, Programs, Reply, Status};

/// Long enough to see that it writes.
const TIME: Duration = Duration::from_secs(4);
const LONGEST_TITLE: usize = 60;

pub fn programs() -> Arc<dyn Programs> {
    Arc::new(MadeUp)
}

struct MadeUp;

#[async_trait]
impl Programs for MadeUp {
    async fn status(&self, choice: &Choice) -> Status {
        Status {
            program: choice.program,
            version: None,
            login: Login::Yes,
            login_command: String::new(),
            problem: None,
            notes: vec!["This is the demo: nothing is sent, and the answer is made up.".into()],
            place: None,
        }
    }

    async fn run(
        &self,
        _: &Choice,
        job: &Job,
        cancel: &CancellationToken,
    ) -> Result<Reply, AiError> {
        tokio::select! {
            () = cancel.cancelled() => return Err(AiError::Cancelled),
            () = sleep(TIME) => {}
        }
        let answer = match job.data["note"].as_str() {
            // Only a pull request that is to be split has a size that it should have.
            _ if job.data.get("most_lines").is_some() => split(&job.data),
            // Only the rules for a repo come from its guide too.
            _ if job.data["guide"].is_array() && job.data["comments"].is_array() => {
                rules(&job.data)
            }
            // Only a pull request has files.
            _ if job.data["files"].is_array() => hints(&job.data),
            // And only its comments come in threads.
            _ if job.data["threads"].is_array() => replies(&job.data["threads"]),
            // Only a report has entries, each with its story.
            _ if job.data["stories"][0]["entries"].is_array() => report(&job.data["stories"]),
            // Only the slides of a demo have a goal beside their stories.
            _ if job.data["stories"].is_array() && job.data.get("goal").is_some() => {
                slides(&job.data["stories"])
            }
            // Only a story that is there already has a text.
            note if job.data["text"].is_string() => improved(&job.data, note),
            Some(note) => story(note),
            // Only a story that is checked has comments.
            None if job.data["comments"].is_array() => check(&job.data["title"]),
            None => ideas(),
        };
        Ok(Reply {
            answer: Answer::Checked(answer),
            left_out: Vec::new(),
        })
    }
}

fn ideas() -> serde_json::Value {
    let idea = |title: &str, benefit: &str, gap: &str, questions: &[&str]| {
        json!({
            "title": title, "benefit": benefit, "gap": gap, "nearest": "",
            "questions": questions,
        })
    };
    json!({"ideas": [
        idea(
            "Pay by invoice",
            "Companies can buy without a card.",
            "All ways to pay are for people with a card or a wallet.",
            &["Which customers may use it?", "After how many days is an invoice due?"],
        ),
        idea(
            "Split a payment between two cards",
            "Customers can finish a large order.",
            "An order fails if one card doesn't cover it.",
            &[],
        ),
        idea(
            "Tell customers why a payment was refused",
            "Customers know what to do next.",
            "A refused payment only says that it didn't work.",
            &["Which reasons may we show?"],
        ),
    ]})
}

/// The story with a little more, so that there is something to see.
fn improved(story: &serde_json::Value, note: Option<&str>) -> serde_json::Value {
    let line = note.map(|note| note.split_whitespace().collect::<Vec<_>>().join(" "));
    let line = line.unwrap_or_else(|| "If something goes wrong, customers see what to do".into());
    let text = story["text"].as_str().unwrap_or_default().trim_end();
    json!({
        "title": story["title"],
        "text": format!("{text}\n\nThe AI of the demo made this up:\n\n- [ ] {line}\n"),
        "questions": [],
        "questions_title": "Open questions",
    })
}

/// The first file goes first, so that there is something to see.
fn split(pr: &serde_json::Value) -> serde_json::Value {
    let list = |value: &serde_json::Value| value.as_array().cloned().unwrap_or_default();
    let of = |list: Vec<serde_json::Value>, key: &str| -> Vec<serde_json::Value> {
        list.into_iter().map(|one| one[key].clone()).collect()
    };
    let files = of(list(&pr["files"]), "path");
    let criteria = of(list(&pr["story"]["criteria"]), "number");
    let part = |title: &str, words: &str, files: &[serde_json::Value], criteria: &[_]| json!({"title": title, "words": words, "files": files, "criteria": criteria});
    let parts = match files.split_first() {
        Some((first, others)) if !others.is_empty() => vec![
            part(
                "Prepare it",
                "Nothing uses it yet.",
                std::slice::from_ref(first),
                &[],
            ),
            part("Use it", "It needs the first part.", others, &criteria),
        ],
        _ => Vec::new(),
    };
    let why = match parts.len() {
        0 => "It is one file, so it can stay one. The AI of the demo made this up.",
        _ => "The first file can go alone. The AI of the demo made this up.",
    };
    json!({"why": why, "parts": parts})
}

/// At the first new line of two files, so that there is something to go to.
fn hints(pr: &serde_json::Value) -> serde_json::Value {
    let list = |value: &serde_json::Value| value.as_array().cloned().unwrap_or_default();
    let files = list(&pr["files"]);
    let new_line = |file: &serde_json::Value| {
        let lines = list(&file["lines"]);
        lines.iter().find_map(|line| {
            let (name, code) = line.as_str()?.split_once(' ')?;
            code.starts_with('+').then(|| name.to_owned())
        })
    };
    let places = files.iter().filter_map(|file| {
        let line = new_line(file)?;
        let words = "Does the user hear of it if this fails? The AI of the demo made this up.";
        Some(json!({"path": file["path"], "line": line, "words": words}))
    });
    let places: Vec<_> = places.take(2).collect();
    let criteria = list(&pr["story"]["criteria"]);
    let criteria = criteria.iter().enumerate().map(|(at, criterion)| {
        let path = files.first().filter(|_| at == 0).map(|file| &file["path"]);
        let (is_there, words) = match path {
            Some(_) => ("yes", "The first file could do it."),
            None => ("unsure", "The lines don't show it."),
        };
        json!({
            "number": criterion["number"], "is_there": is_there,
            "path": path.and_then(|path| path.as_str()).unwrap_or_default(), "words": words,
        })
    });
    json!({
        "summary": "It does what its title says. The AI of the demo made this up.",
        "criteria": criteria.collect::<Vec<_>>(),
        "places": places,
    })
}

/// What the made-up comments repeat, and a line that the made-up guide has twice.
fn rules(repo: &serde_json::Value) -> serde_json::Value {
    let list = |value: &serde_json::Value| value.as_array().cloned().unwrap_or_default();
    let comments = list(&repo["comments"]);
    let about = |word: &str| -> Vec<serde_json::Value> {
        let has_it = |it: &&serde_json::Value| {
            let words = it["words"].as_str();
            words.is_some_and(|words| words.contains(word))
        };
        let those = comments.iter().filter(has_it);
        those.map(|it| it["number"].clone()).collect()
    };
    let rules = json!([
        {
            "way": "linter", "words": "Find `unwrap` outside of tests.", "why": "",
            "comments": about("unwrap"),
        },
        {
            "way": "sentence",
            "words": "Name the unit of a number, such as `wait_seconds`.",
            "why": "A tool can't know what a number counts. The AI of the demo made this up.",
            "comments": about("unit"),
        },
    ]);
    let files = list(&repo["guide"]);
    let removals = files.iter().filter_map(|file| {
        let lines = list(&file["lines"]);
        let mut same = lines.iter().filter(|line| {
            let text = line["text"].as_str();
            text.is_some_and(|text| text.contains("cargo test"))
        });
        let (stays, goes) = (same.next()?, same.next()?);
        Some(json!({
            "file": file["file"], "first": goes["number"], "last": goes["number"],
            "text": goes["text"], "same_as": stays["number"],
            "why": "Both say when to run the tests. The AI of the demo made this up.",
        }))
    });
    json!({"rules": rules, "removals": removals.collect::<Vec<_>>()})
}

/// One of each kind, as far as there are comments.
fn replies(threads: &serde_json::Value) -> serde_json::Value {
    let kinds = [
        (
            "reply",
            "Good point. I'll look into it before I merge this.",
        ),
        ("change", "Do what the comment asks for."),
        ("decide", "Only you know whether this is planned."),
    ];
    let threads = threads.as_array().cloned().unwrap_or_default();
    let answers = threads.iter().zip(kinds.iter().cycle());
    let answers = answers.map(|(thread, (kind, words))| {
        let words = format!("{words} The AI of the demo made this up.");
        json!({"thread": thread["number"], "kind": kind, "words": words})
    });
    json!({"answers": answers.collect::<Vec<_>>()})
}

/// A sentence for each story, which only repeats its title.
fn report(stories: &serde_json::Value) -> serde_json::Value {
    let list = |value: &serde_json::Value| value.as_array().cloned().unwrap_or_default();
    let sentences = list(stories).into_iter().enumerate().map(|(at, story)| {
        let entries = list(&story["entries"]);
        let title = story["title"].as_str().or_else(|| {
            let mut titles = entries.iter().map(|entry| &entry["title"]);
            titles.find_map(|title| title.as_str())
        });
        let made_up = if at == 0 {
            " The AI of the demo made this up."
        } else {
            ""
        };
        let text = match title {
            Some(title) => format!("I went on with this: {title}.{made_up}"),
            None => format!("I helped others with their work.{made_up}"),
        };
        let numbers = entries.iter().map(|entry| entry["number"].clone());
        json!({"text": text, "from": numbers.collect::<Vec<_>>()})
    });
    json!({"sentences": sentences.collect::<Vec<_>>()})
}

/// Each title once more, since nothing here can say what is better.
fn slides(stories: &serde_json::Value) -> serde_json::Value {
    let stories = stories.as_array().cloned().unwrap_or_default();
    let slides = stories.iter().map(|story| {
        let title = story["title"].as_str().unwrap_or_default();
        json!({
            "number": story["number"], "better": format!("You can use this now: {title}"),
            "for_whom": "Everybody who tries the demo",
            "show": ["Open the app", "Show what is new", "Say that this text is made up"],
        })
    });
    json!({"slides": slides.collect::<Vec<_>>()})
}

/// Not each story is ready, so that there is something to see.
fn check(title: &serde_json::Value) -> serde_json::Value {
    let has_questions = title.as_str().is_some_and(|title| title.len() % 2 == 1);
    if !has_questions {
        return json!({"readiness": "ready", "reason": "", "parts": [], "questions": []});
    }
    json!({
        "readiness": "unclear",
        "reason": "The story doesn't say who may use this. The AI of the demo made this up.",
        "parts": [],
        "questions": [
            "Is this for all customers, or only for those with an account?",
            "What do customers see while it doesn't work?",
        ],
    })
}

/// Fits the template that cruisectl brings along.
fn story(note: &str) -> serde_json::Value {
    let line = note.split_whitespace().collect::<Vec<_>>().join(" ");
    let title: String = line.chars().take(LONGEST_TITLE).collect();
    let text = format!(
        "## User story\n\nAs a customer, I want this: {line}. Then I get what I came for \
         faster.\n\n## Acceptance criteria\n\n- [ ] It works on a phone and on a computer\n- [ ] \
         If something goes wrong, the customer sees what to do next\n- [ ] The team sees in the \
         numbers how often it is used\n\n## Notes\n\nThe AI of the demo made this up.\n"
    );
    json!({
        "title": title,
        "text": text,
        "questions": ["Which customers get it first?"],
        "questions_title": "Open questions",
    })
}
