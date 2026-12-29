//! The made-up answer to `:report text`.

use jiff::civil::Date;
use jiff::tz::TimeZone;
use tokio_util::sync::CancellationToken;

use crate::ai::{Answer, Choice, Program, read_report, report_job};
use crate::demo::programs;
use crate::domain::report::Detail;
use crate::domain::samples::report;

#[tokio::test(start_paused = true)]
async fn each_story_of_the_report_gets_a_sentence() {
    let choice = Choice {
        program: Program::Claude,
        model: None,
        allowed: vec![Program::Claude],
        services: Vec::new(),
        variables: Vec::new(),
    };
    let pages = report().pages(&TimeZone::UTC, Date::MAX);
    let page = pages[0].to_tell(Detail::All, &[]);
    let (programs, cancel) = (programs(), CancellationToken::new());

    let reply = programs.run(&choice, &report_job(&page), &cancel).await;

    let Answer::Checked(value) = reply.expect("an answer").answer else {
        panic!("an answer in the form that was asked for");
    };
    let (sentences, left_out) = read_report(&value, &page).expect("a report");
    assert_eq!((sentences.len(), left_out), (page.stories.len(), 0));
    assert!(sentences[0].text.contains("made this up"));
}
