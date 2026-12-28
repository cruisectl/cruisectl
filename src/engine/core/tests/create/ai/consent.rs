//! No text goes to a program that the settings or the user didn't allow.

use super::*;
use crate::ai::{Login, Place, Service};
use crate::domain::{AiTarget, ManyStories, StoryKey};

const WAITS: &str = "You haven't agreed yet that an AI program gets this note.";

/// A no isn't told to the engine, and the engine can end before a yes.
#[tokio::test(start_paused = true)]
async fn the_notes_are_drafts_before_the_question() {
    let a = author_with("").await;
    let request = write_all(&[NOTE, "Refunds in parts"]);

    let (_, asked) = consent(a.ask(request.clone()).await);

    let a = a.restarted().await;
    let texts = a.w.texts();
    assert!(texts[0].starts_with(NOTE) && texts[1].starts_with("Refunds in parts"));
    // There is a template to go on with.
    assert!(
        texts
            .iter()
            .all(|text| text.contains("## Acceptance criteria"))
    );
    let page = a.page(a.ids()[0]).await;
    assert_eq!((&*page.input.project, &*page.input.kind), ("PAY", "Story"));
    assert_eq!(page.notes, [WAITS]);

    a.ai.say(Ok(story("Refund a part", AI_TEXT)));
    let result = ended(a.ask(agreeing(request, asked)).await);
    assert_eq!(keys(&result.made), ["PAY-201", "PAY-202"]);
    assert_eq!(a.w.on_disk(), []);
}

#[tokio::test(start_paused = true)]
async fn a_yes_only_counts_for_drafts_that_still_wait() {
    let a = author_with("").await;
    let request = write_all(&["Gone", "Changed", "Stopped"]);
    let (_, asked) = consent(a.ask(request.clone()).await);
    let ids = a.ids();
    a.w.throw_away(ids[0]).await;
    let mut window = Window::open(&a.w, ids[1]).await;
    window.page.input.text = "My own words".into();
    a.w.ask(window.keep()).await;
    let stopped = |draft: &crate::story_draft::Draft| draft.left_by_ai(Some("Stopped.".into()));
    {
        let mut state = a.w.t.engine.lock();
        let entry = &mut state.new_stories.open;
        let entry = entry.iter_mut().find(|entry| entry.draft.id == ids[2]);
        let entry = entry.expect("a draft");
        entry.draft = stopped(&entry.draft);
    }

    let result = ended(a.ask(agreeing(request, asked)).await);

    assert!(!result.is_ok && result.made.is_empty(), "{}", result.text);
    assert!(a.ai.runs().is_empty());
    assert!(a.w.texts().contains(&"My own words".to_string()));
    assert_eq!(a.w.on_disk().len(), 2);
}

/// Such as after a lost connection, when nobody knows what arrived.
#[tokio::test(start_paused = true)]
async fn the_same_request_twice_makes_one_draft_and_one_story() {
    let a = author_with("").await;
    let request = write(NOTE);
    consent(a.ask(request.clone()).await);
    let (_, asked) = consent(a.ask(request.clone()).await);
    assert_eq!(a.w.on_disk().len(), 1);

    ended(a.ask(agreeing(request.clone(), asked)).await);
    let again = ended(a.ask(request).await);

    assert_eq!(
        again.text,
        "This note is a story already. It's in :backlog, or on the board in its sprint."
    );
    assert_eq!((a.w.count("create"), a.ai.runs().len()), (1, 1));
}

pub fn consent(answer: StoryAnswer) -> (String, AiTarget) {
    match answer {
        StoryAnswer::NeedsAiConsent {
            question, target, ..
        } => (question, *target),
        other => panic!("a question, not {other:?}"),
    }
}

fn failure(answer: StoryAnswer) -> String {
    let result = ended(answer);
    assert!(!result.is_ok && result.made.is_empty(), "{}", result.text);
    result.text
}

#[tokio::test(start_paused = true)]
async fn nothing_goes_to_a_program_before_the_user_agrees() {
    let a = author_with("").await;

    let request = write(NOTE);
    let (question, asked) = consent(a.ask(request.clone()).await);

    assert!(question.starts_with("May Claude Code write stories for PAY?"));
    assert_eq!(asked, target(Program::Claude));
    assert!(a.ai.runs().is_empty());
    assert_eq!(a.w.stages(), [UnsavedStage::AiStopped(WAITS.into())]);

    let result = ended(a.ask(agreeing(request, asked)).await);
    assert_eq!(keys(&result.made), ["PAY-201"]);
    assert_eq!(a.w.on_disk(), []);

    // The next one goes without a question, also after a restart.
    let a = a.restarted().await;
    a.ai.say(Ok(story("Something else entirely", AI_TEXT)));
    assert!(ended(a.ask(write("Something else")).await).is_ok);
}

#[tokio::test(start_paused = true)]
async fn another_address_needs_another_yes() {
    let a = author().await;
    let service = |address: &str| Service {
        setting: "ANTHROPIC_BASE_URL".into(),
        address: Some(address.into()),
    };
    let to = |address: &str| crate::ai::Status {
        problem: Some(AiError::OtherService {
            program: Program::Claude,
            services: vec![service(address)],
        }),
        ..ready(Program::Claude)
    };
    a.ai.is(to("https://one.example"));

    let request = write(NOTE);
    let (question, asked) = consent(a.ask(request.clone()).await);
    assert!(question.contains("https://one.example"), "{question}");
    assert!(a.ai.runs().is_empty());

    // It changed while the question was open.
    a.ai.statuses.lock().expect("lock").clear();
    a.ai.is(to("https://two.example"));
    let answer = a.ask(agreeing(request.clone(), asked)).await;
    let (question, asked) = consent(answer);
    assert!(question.contains("https://two.example"), "{question}");
    assert!(a.ai.runs().is_empty());

    assert!(ended(a.ask(agreeing(request, asked)).await).is_ok);
}

#[tokio::test(start_paused = true)]
async fn an_agent_that_is_not_allowed_is_not_offered() {
    let only_copilot = "[[repos]]\npath = \"/nowhere\"\njira_projects = [\"PAY\"]\n\
                        agents = [\"copilot\"]\n";
    let a = author_with(only_copilot).await;
    let request = write(NOTE);
    let (_, asked) = consent(a.ask(request.clone()).await);
    assert_eq!(asked, target(Program::Copilot));
    // Not even if a window says that the user agreed to it.
    let forced = agreeing(request, target(Program::Claude));
    let why = "Your settings allow no AI program for PAY. Look at \"programs\" under [ai], and at \
               \"agents\" of its repos.";
    let text = failure(a.ask(forced).await);
    assert_eq!(
        text,
        format!("Not created. {why} It's a draft in :backlog.")
    );

    let a = author_with("[ai]\nprograms = []\n").await;
    assert!(failure(a.ask(write(NOTE)).await).contains(why));
    assert!(a.ai.runs().is_empty());
}

/// The text would go to another company, whatever the user agreed to before.
#[tokio::test(start_paused = true)]
async fn the_next_program_is_never_used_without_a_question() {
    let a = author().await;
    a.ai.is(crate::ai::Status {
        login: Login::No,
        ..ready(Program::Claude)
    });

    for _ in 0..2 {
        let request = write(NOTE);
        let (question, asked) = consent(a.ask(request.clone()).await);
        assert!(
            question.starts_with(
                "Claude Code isn't logged in. Run \"claude auth login\" in a terminal.\n\
                 May GitHub Copilot CLI write"
            ),
            "{question}"
        );
        assert_eq!(asked, target(Program::Copilot));
        a.ai.say(Err(AiError::TooSlow(Program::Copilot)));
        ended(a.ask(agreeing(request, asked)).await);
    }
}

#[tokio::test(start_paused = true)]
async fn with_a_mistake_in_the_settings_nothing_is_sent() {
    let a = author().await;
    let file = a.w.t.dir.path().join("settings.toml");
    std::fs::write(file, "[ai]\nprograms = [\"claud\"]\n").expect("write");

    let why = failure(a.ask(write(NOTE)).await);

    assert!(why.contains("Your settings have a mistake"), "{why}");
    assert!(a.ai.runs().is_empty());
}

#[tokio::test(start_paused = true)]
async fn the_consent_of_another_account_doesnt_count() {
    let a = author_with("").await;
    let other = serde_json::json!([{
        "account": {"site": "other.atlassian.net", "email": "alex@example.com", "board": 1},
        "target": target(Program::Claude),
    }]);
    for text in [other.to_string(), "[{".into()] {
        let file = a.w.t.dir.path().join("consents.json");
        std::fs::write(file, text).expect("write");
        consent(a.ask(write(NOTE)).await);
    }
    assert!(a.ai.runs().is_empty());
}

/// Otherwise nobody could tell where a command ends.
#[tokio::test(start_paused = true)]
async fn a_command_to_type_is_apart_from_what_follows_it() {
    let a = author().await;
    a.ai.say(Err(AiError::Failed {
        program: Program::Claude,
        code: Some(1),
    }));
    let result = ended(a.ask(write(NOTE)).await);
    assert_eq!(
        result.text,
        "Not created. Claude Code stopped with an error (exit code 1). To see why, run \"claude\" \
         in a terminal. It's a draft in :backlog."
    );

    let file = a.w.t.dir.path().join("settings.toml");
    std::fs::write(file, "[ai]\nprograms = [\"claude\", \"copilot\"]\n").expect("write");
    for program in [Program::Claude, Program::Copilot] {
        a.ai.is(crate::ai::Status {
            login: Login::No,
            ..ready(program)
        });
    }
    let result = ended(a.ask(write("Something else")).await);
    assert_eq!(
        result.text,
        "Not created. Claude Code isn't logged in. Run \"claude auth login\" in a terminal. GitHub \
         Copilot CLI isn't logged in. Run \"copilot login\" in a terminal. It's a draft in :backlog."
    );
}

const LOCAL: &str = "[ai]\nprograms = [\"opencode: ollama/qwen3:8b\", \"claude\"]\n";

fn only(agents: &str) -> String {
    format!(
        "{LOCAL}[[repos]]\npath = \"/nowhere\"\njira_projects = [\"PAY\"]\nagents = [{agents}]\n"
    )
}

fn here() -> Place {
    let model = "qwen3:8b".into();
    Place::Here { model }
}

fn elsewhere() -> Place {
    Place::Elsewhere {
        model: "qwen3:8b".into(),
        host: "https://ollama.com:443".into(),
    }
}

fn unknown() -> Place {
    Place::Unknown {
        model: "qwen3:8b".into(),
        why: "Ollama doesn't answer.".into(),
    }
}

fn now(a: &Author, place: Place) {
    a.ai.statuses.lock().expect("lock").clear();
    a.ai.is(crate::ai::Status {
        place: Some(place),
        ..ready(Program::OpenCode)
    });
}

#[tokio::test(start_paused = true)]
async fn the_question_names_where_a_cloud_model_runs() {
    let a = author_with(LOCAL).await;
    now(&a, here());
    let request = write(NOTE);
    let (question, asked) = consent(a.ask(request.clone()).await);
    assert!(
        question.ends_with(
            "They go to: the provider ollama.\nOllama says that qwen3:8b runs on this computer."
        ),
        "{question}"
    );

    // Somebody gave the name to another model while the question was open.
    now(&a, elsewhere());
    let (question, asked) = consent(a.ask(agreeing(request.clone(), asked)).await);
    assert!(
        question.ends_with(
            "They go to: the provider ollama, https://ollama.com:443 (from the model qwen3:8b of \
             Ollama).\nqwen3:8b doesn't run on this computer: Ollama hands on your texts to \
             https://ollama.com:443."
        ),
        "{question}"
    );
    assert!(a.ai.runs().is_empty());
    assert!(ended(a.ask(agreeing(request, asked)).await).is_ok);
}

/// It costs nothing, but it can take much longer.
#[tokio::test(start_paused = true)]
async fn before_a_check_the_user_reads_what_the_model_costs_and_how_long_it_takes() {
    let a = author_with(LOCAL).await;
    let story = StoryKey("PAY-155".into());
    let one = AiRequest::Check {
        id: Uuid::from_u128(9),
        story: story.clone(),
        agreed: None,
    };
    let many = AiRequest::CountChecks {
        id: Uuid::from_u128(19),
        of: ManyStories::Selected(vec![story]),
    };
    for (place, is_paid, minutes) in [
        (here(), false, 30),
        (elsewhere(), true, 3),
        (unknown(), true, 3),
    ] {
        now(&a, place);
        let (single, _) = consent(a.ask(one.clone()).await);
        let StoryAnswer::NeedsChecks { question, .. } = a.ask(many.clone()).await else {
            panic!("should ask");
        };
        for text in [&single, &question] {
            assert_eq!(text.contains("usage"), is_paid, "{text}");
        }
        let longest = format!("That starts 1 check. It takes {minutes} minutes at most");
        assert!(question.contains(&longest), "{question}");
        assert!(question.ends_with(":ready stop ends it."), "{question}");
    }
}

/// Such as if Ollama took too long the first time.
#[tokio::test(start_paused = true)]
async fn a_place_that_was_found_before_the_last_one_is_not_agreed_to() {
    let a = author_with(LOCAL).await;
    now(&a, unknown());
    let request = write(NOTE);
    let (_, asked) = consent(a.ask(request.clone()).await);

    now(&a, here());
    let (question, asked) = consent(a.ask(agreeing(request.clone(), asked)).await);
    assert!(!question.contains("nobody knows"), "{question}");
    assert_eq!(asked.services, Vec::<String>::new());
    assert!(ended(a.ask(agreeing(request, asked)).await).is_ok);
    assert_eq!(a.ai.agreed(), [Vec::new()]);

    now(&a, elsewhere());
    a.ai.say(Ok(story("Something else entirely", AI_TEXT)));
    let request = write("Something else");
    let (_, asked) = consent(a.ask(request.clone()).await);
    ended(a.ask(agreeing(request, asked)).await);
    assert_eq!(a.ai.agreed()[1], [elsewhere().service().expect("a place")]);
}

/// The strictest repo of a project counts, and those of other projects don't.
#[tokio::test(start_paused = true)]
async fn one_repo_can_keep_the_stories_of_its_project_here() {
    let repo = |path: &str, project: &str, agents: &str| {
        format!(
            "[[repos]]\npath = \"/{path}\"\njira_projects = [\"{project}\"]\nagents = [{agents}]\n"
        )
    };
    let strict = "\"opencode: ollama/*\"";
    let free = "\"opencode: ollama/*\", \"claude\"";
    for (other, is_strict) in [("PAY", true), ("WEB", false)] {
        for turned in [false, true] {
            let mut repos = [repo("a", "PAY", free), repo("b", other, strict)];
            if turned {
                repos.reverse();
            }
            let a = author_with(&format!("{LOCAL}{}", repos.concat())).await;
            now(&a, elsewhere());
            let answer = a.ask(write(NOTE)).await;
            if is_strict {
                let text = failure(answer);
                assert!(
                    text.contains("only models on this computer for PAY"),
                    "{text}"
                );
            } else {
                consent(answer);
            }
        }
    }
}

/// Next time, the same words can stand for another place.
#[tokio::test(start_paused = true)]
async fn a_yes_to_an_unknown_place_counts_only_once() {
    let a = author_with(LOCAL).await;
    now(&a, unknown());
    let request = write(NOTE);
    let (question, asked) = consent(a.ask(request.clone()).await);
    assert!(
        question.contains("can't tell whether qwen3:8b runs"),
        "{question}"
    );
    assert!(ended(a.ask(agreeing(request, asked)).await).is_ok);

    a.ai.say(Ok(story("Something else entirely", AI_TEXT)));
    consent(a.ask(write("Something else")).await);
    assert_eq!(a.ai.runs().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn only_local_means_no_cloud_model() {
    for agents in [
        "\"opencode: ollama/*\"",
        "\"opencode: ollama/qwen3:8b\"",
        "\"opencode: ollama/qwen3:8b\", \"opencode: ollama/x\"",
    ] {
        let a = author_with(&only(agents)).await;
        let other = Place::OtherServer {
            model: "qwen3:8b".into(),
        };
        for place in [elsewhere(), unknown(), other] {
            now(&a, place.clone());
            let text = failure(a.ask(write(NOTE)).await);
            let why = format!(
                "{} Your settings allow only models on this computer for PAY, so nothing was sent.",
                place.note()
            );
            assert!(text.contains(&why), "{text}");
        }
        a.ai.statuses.lock().expect("lock").clear();
        let text = failure(a.ask(write(NOTE)).await);
        assert!(text.contains("OpenCode asks an AI service."), "{text}");

        now(&a, here());
        consent(a.ask(write(NOTE)).await);
        assert!(a.ai.runs().is_empty());
    }
}

/// Whoever also allows a service, or names a model of the internet, wants no such limit.
#[tokio::test(start_paused = true)]
async fn a_project_that_allows_more_is_only_asked() {
    for agents in [
        "",
        "\"claude\", \"opencode: ollama/*\"",
        "\"opencode\"",
        "\"opencode: ollama/qwen3:8b\", \"opencode: ollama/x:cloud\"",
        "\"opencode: ollama*\"",
    ] {
        let a = author_with(&only(agents)).await;
        now(&a, elsewhere());
        let (question, _) = consent(a.ask(write(NOTE)).await);
        assert!(question.contains("https://ollama.com:443"), "{question}");
    }
}

/// It may be there for something else, and the user has never named it.
#[tokio::test(start_paused = true)]
async fn codex_gets_no_text_unless_the_settings_name_it() {
    let a = author_with("").await;
    for program in [Program::Claude, Program::Copilot, Program::OpenCode] {
        a.ai.is(crate::ai::Status {
            login: Login::No,
            ..ready(program)
        });
    }
    let why = ended(a.ask(write(NOTE)).await).text;
    assert!(why.contains("OpenCode isn't logged in"), "{why}");

    let file = a.w.t.dir.path().join("settings.toml");
    std::fs::write(file, "[ai]\nprograms = [\"codex\"]\n").expect("write");
    let (question, asked) = consent(a.ask(write("Something else")).await);
    assert_eq!(asked, target(Program::Codex));
    assert!(question.contains("They go to: OpenAI"), "{question}");
    assert!(a.ai.runs().is_empty());
}

fn secret() -> String {
    format!("ghp_{}", "a1B2".repeat(10))
}

/// Hiding it in silence could change what the user meant, so the user decides.
#[tokio::test(start_paused = true)]
async fn a_note_with_a_secret_needs_a_yes_of_its_own() {
    let a = author().await;
    let note = format!("Log in with {}", secret());

    let request = write(&note);
    let (question, asked) = consent(a.ask(request.clone()).await);

    for part in [
        "Send it to Claude Code anyway?",
        "in your note",
        "Anthropic",
    ] {
        assert!(question.contains(part), "{part} in {question}");
    }
    assert!(!question.contains("May Claude Code"), "{question}");
    assert!(!question.contains(&secret()), "{question}");
    assert!(a.ai.runs().is_empty());
    assert_eq!(a.w.stages(), [UnsavedStage::AiStopped(WAITS.into())]);

    // A yes to the program alone isn't enough.
    let program = AiTarget {
        secrets: Vec::new(),
        ..asked.clone()
    };
    let (again, _) = consent(a.ask(agreeing(request.clone(), program)).await);
    assert_eq!(again, question);
    assert!(a.ai.runs().is_empty());

    ended(a.ask(agreeing(request, asked)).await);
    // As the user wrote it.
    assert_eq!(a.ai.runs()[0].1["note"], note);

    // It counted for this note alone.
    let other = format!("Log out with {}", secret());
    let (_, asked) = consent(a.ask(write(&other)).await);
    assert_eq!(asked.secrets.len(), 1);
    let file = a.w.t.dir.path().join("consents.json");
    let saved = std::fs::read_to_string(file).expect("consents");
    assert!(!saved.contains("secrets"), "{saved}");
}

#[tokio::test(start_paused = true)]
async fn one_question_is_about_the_program_and_the_secret() {
    let a = author_with("").await;
    let request = write_all(&["Refunds", &format!("Log in with {}", secret())]);

    let (question, asked) = consent(a.ask(request.clone()).await);

    assert!(question.starts_with("May Claude Code write stories for PAY?"));
    assert!(question.contains("in note 2 of 2"), "{question}");
    let result = ended(a.ask(agreeing(request, asked)).await);
    assert_eq!(a.ai.runs().len(), 2, "{}", result.text);
    // The program is known from now on.
    a.ai.say(Ok(story("Something else entirely", AI_TEXT)));
    assert!(ended(a.ask(write("Something else")).await).is_ok);
}

#[tokio::test(start_paused = true)]
async fn a_secret_in_the_template_is_named() {
    let a = author().await;
    let repo = a.w.t.dir.path();
    let text = format!("## User story\n\nLog in with {}\n", secret());
    std::fs::write(repo.join("story.md"), text).expect("write");
    let settings = format!(
        "[[repos]]\npath = {repo:?}\njira_projects = [\"PAY\"]\n\
         templates = {{ story = \"story.md\" }}\n"
    );
    std::fs::write(repo.join("settings.toml"), settings).expect("write");

    let (question, _) = consent(a.ask(write(NOTE)).await);

    assert!(question.contains("in the template"), "{question}");
    assert!(a.ai.runs().is_empty());
}
