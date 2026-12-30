use super::*;
use crate::domain::report::{Detail, PageToTell};
use crate::domain::{PrId, Sha};

fn target() -> AiTarget {
    AiTarget {
        program: "claude".into(),
        provider: None,
        services: Vec::new(),
        secrets: Vec::new(),
    }
}

/// All that needs a yes before a text goes to an AI, without that yes.
fn that_need_a_yes() -> [AiRequest; 10] {
    let id = Uuid::nil();
    let agreed = None;
    let story = StoryKey("PAY-1".into());
    let head = Sha("beef".into());
    let pr = PrId {
        repo: "shop/billing-api".into(),
        number: 7,
    };
    [
        AiRequest::Write {
            notes: Vec::new(),
            is_other_way: true,
            agreed: agreed.clone(),
        },
        AiRequest::Suggest {
            id,
            epic: Some(story.clone()),
            agreed: agreed.clone(),
        },
        AiRequest::Check {
            id,
            story: story.clone(),
            agreed: agreed.clone(),
        },
        AiRequest::Improve {
            id,
            story,
            note: Some("Shorter".into()),
            agreed: agreed.clone(),
        },
        AiRequest::Hints {
            id,
            pr: pr.clone(),
            head: head.clone(),
            agreed: agreed.clone(),
        },
        AiRequest::Replies {
            id,
            pr: pr.clone(),
            agreed: agreed.clone(),
        },
        AiRequest::Split {
            id,
            pr: pr.clone(),
            head,
            agreed: agreed.clone(),
            gives_up: Some(Vec::new()),
        },
        AiRequest::Report {
            id,
            page: Box::new(PageToTell {
                detail: Detail::All,
                stories: Vec::new(),
                named: Vec::new(),
                sure: Vec::new(),
                is_unsure: false,
            }),
            agreed: agreed.clone(),
        },
        AiRequest::Slides {
            id,
            goal: Some("Cards for everybody".into()),
            stories: vec![StoryKey("PAY-1".into())],
            agreed: agreed.clone(),
        },
        AiRequest::Rules {
            id,
            repo: pr.repo,
            agreed,
        },
    ]
}

/// The compiler asks here about each new kind. If it needs a yes, it belongs into the list above.
fn yes_in(request: &mut AiRequest) -> Option<&mut Option<AiTarget>> {
    match request {
        AiRequest::Write { agreed, .. }
        | AiRequest::Suggest { agreed, .. }
        | AiRequest::Check { agreed, .. }
        | AiRequest::Improve { agreed, .. }
        | AiRequest::Hints { agreed, .. }
        | AiRequest::Replies { agreed, .. }
        | AiRequest::Split { agreed, .. }
        | AiRequest::Report { agreed, .. }
        | AiRequest::Slides { agreed, .. }
        | AiRequest::Rules { agreed, .. } => Some(agreed),
        AiRequest::CountChecks { .. }
        | AiRequest::CheckMany { .. }
        | AiRequest::StopChecks
        | AiRequest::DeclineRule { .. }
        | AiRequest::TakeBackRule { .. }
        | AiRequest::ChangeSplit(_)
        | AiRequest::PutAway(_)
        | AiRequest::PutReplyAway(_)
        | AiRequest::Reject { .. }
        | AiRequest::Restore { .. }
        | AiRequest::Stop { .. }
        | AiRequest::TakeBack { .. } => None,
    }
}

/// Otherwise the same question comes again and again.
#[test]
fn a_yes_gets_into_each_request_that_needs_one() {
    for request in that_need_a_yes() {
        let mut allowed = with_consent(request.clone(), target());
        let yes = yes_in(&mut allowed).expect("a place for the yes");
        assert_eq!(yes.take(), Some(target()), "{request:?}");
        assert_eq!(allowed, request, "all else stays");
    }
}

/// Their notes are drafts that could get lost, those of the others aren't.
#[test]
fn only_new_stories_leave_drafts() {
    for wanted in that_need_a_yes() {
        let is_new = matches!(wanted, AiRequest::Write { .. } | AiRequest::Suggest { .. });
        let request = Request {
            ask: 1,
            account: None,
            wanted,
        };
        assert_eq!(request.is_about_story(), !is_new, "{request:?}");
    }
}
