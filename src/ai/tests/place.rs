//! Where the text for a model of Ollama goes. No test asks the Ollama of this computer.

use std::sync::Arc;
use std::time::Duration;

use super::super::local::{LocalError, OLLAMA_PORT};
use super::super::place::{Form, Server, wanted};
use super::fake::sources;
use super::isolation::variable;
use super::*;
use crate::ai::Status;

const KINDS: [Kind; 2] = [Kind::OpenCode1, Kind::OpenCode2];

fn cloud() -> LocalError {
    LocalError::Elsewhere {
        name: "qwen3:8b".into(),
        host: "https://ollama.com:443".into(),
    }
}

async fn status_of(fake: &Fake, choice: &Choice) -> Status {
    crate::ai::status(&fake.host(), choice).await
}

/// With everything that the program would use.
async fn agreed_to(fake: &Fake) -> (Choice, Status) {
    let mut choice = fake.choice();
    for _ in 0..4 {
        let status = status_of(fake, &choice).await;
        if let Some(AiError::OtherService { services, .. }) = status.problem {
            choice.services.extend(services);
        } else {
            let place = status.place.as_ref().and_then(Place::service);
            choice.services.extend(place);
            return (choice, status);
        }
    }
    panic!("asked again and again: {:?}", choice.services);
}

async fn send(fake: &Fake, choice: &Choice) -> Result<Reply, AiError> {
    run(&fake.host(), choice, &job(), &CancellationToken::new()).await
}

fn place_of(choice: &Choice) -> Vec<Option<&str>> {
    let services = choice.services.iter();
    services.map(|one| one.address.as_deref()).collect()
}

fn put_settings(fake: &Fake, provider: &Value) {
    let settings = json!({"provider": {"ollama": provider}}).to_string();
    fake.put(".config/opencode/opencode.json", &settings);
}

#[tokio::test]
async fn a_text_goes_to_the_cloud_only_if_the_user_agreed() {
    for kind in KINDS {
        let fake = Fake::new(kind);
        fake.ollama.say(&[Err(cloud())]);

        let error = send(&fake, &fake.choice()).await.expect_err("refused");
        let model = "ollama/qwen3:8b".into();
        assert_eq!(error, AiError::Moved { model });
        assert!(!fake.has("args-1"), "the text was sent");

        let (choice, status) = agreed_to(&fake).await;
        assert_eq!(place_of(&choice), [Some("https://ollama.com")]);
        let note = status.place.expect("a place").note();
        assert_eq!(
            note,
            "qwen3:8b doesn't run on this computer: Ollama hands on your texts to \
             https://ollama.com."
        );
        send(&fake, &choice).await.expect("should answer");
    }
}

#[tokio::test]
async fn a_model_on_this_computer_needs_no_other_yes() {
    for kind in KINDS {
        let fake = Fake::new(kind);
        let (choice, status) = agreed_to(&fake).await;
        assert_eq!((status.problem, place_of(&choice)), (None, vec![]));
        let note = status.place.expect("a place").note();
        assert_eq!(note, "Ollama says that qwen3:8b runs on this computer.");
        assert_eq!(fake.ollama.asked(), [(OLLAMA_PORT, "qwen3:8b".into())]);
        send(&fake, &choice).await.expect("should answer");
    }
}

#[tokio::test]
async fn a_server_that_does_not_answer_is_not_called_local() {
    for kind in KINDS {
        let fake = Fake::new(kind);
        fake.ollama.say(&[Err(LocalError::Off(OLLAMA_PORT))]);
        let (choice, status) = agreed_to(&fake).await;
        assert_eq!(place_of(&choice), [Some("a place that nobody knows")]);
        assert_eq!(
            status.place.expect("a place").note(),
            "cruisectl can't tell whether qwen3:8b runs on this computer. Ollama doesn't answer \
             at port 11434 of this computer. Start it with \"ollama serve\"."
        );

        // A yes to that is none to the internet.
        fake.ollama.say(&[Err(cloud())]);
        let error = send(&fake, &choice).await.expect_err("refused");
        assert!(matches!(error, AiError::Moved { .. }), "{error:?}");
        assert!(!fake.has("args-1"));
    }
}

/// Another model can get the same name at any time.
#[tokio::test]
async fn ollama_is_asked_again_before_each_text() {
    for kind in KINDS {
        let fake = Fake::new(kind);
        let (choice, _) = agreed_to(&fake).await;
        // The second try would send the text once more.
        fake.set("output-1", &fake.says("no JSON"));
        fake.ollama.say(&[Ok(()), Err(cloud())]);

        let error = send(&fake, &choice).await.expect_err("refused");

        assert!(matches!(error, AiError::Moved { .. }), "{error:?}");
        assert!(fake.has("args-1") && !fake.has("args-2"));
    }
}

#[tokio::test]
async fn the_ollama_at_the_address_in_the_settings_is_asked() {
    for kind in KINDS {
        let fake = Fake::new(kind);
        put_settings(
            &fake,
            &json!({"options": {"baseURL": "http://localhost:5555/v1"}}),
        );
        fake.ollama.say(&[Err(cloud())]);
        let (choice, _) = agreed_to(&fake).await;
        let places = [Some("http://localhost:5555/v1"), Some("https://ollama.com")];
        assert_eq!(place_of(&choice), places);
        let asked = fake.ollama.asked();
        assert!(asked.iter().all(|(port, _)| *port == 5555), "{asked:?}");
    }
}

/// An organization can set it for version 1.
#[tokio::test]
async fn what_version_1_says_itself_counts_too() {
    let fake = Fake::new(Kind::OpenCode1);
    let say = |models: Value| {
        let settings = json!({"provider": {"ollama": {"models": models}}});
        fake.reply("debug-config", &settings.to_string());
    };
    say(json!({"qwen3:8b": {"id": "other"}}));
    let note = agreed_to(&fake).await.1.place.expect("a place").note();
    assert!(note.contains("give it another name"), "{note}");
    assert!(fake.ollama.asked().is_empty());

    // The other models don't get the text.
    say(json!({"qwen3:8b": {}, "more": {"id": "x"}}));
    let note = agreed_to(&fake).await.1.place.expect("a place").note();
    assert!(note.starts_with("Ollama says"), "{note}");
}

/// The settings of an organization win over those that we hand over. Version 2 lists them.
#[tokio::test]
async fn what_an_organization_sets_for_version_2_counts_too() {
    let fake = Fake::new(Kind::OpenCode2);
    let say = |provider: Value| {
        let settings = json!({"providers": {"ollama": provider}});
        fake.reply("debug-config", &sources(&settings));
    };
    let address = "https://gw.example.com/v1";
    say(json!({"settings": {"baseURL": address}}));
    let error = send(&fake, &fake.choice()).await.expect_err("refused");
    assert!(matches!(error, AiError::OtherService { .. }), "{error:?}");
    let (choice, status) = agreed_to(&fake).await;
    assert_eq!(place_of(&choice), [Some(address)]);
    let model = "qwen3:8b".into();
    assert_eq!(status.place, Some(Place::OtherServer { model }));

    for provider in [
        json!({"canonical": "ollama-cloud"}),
        json!({"models": {"qwen3:8b": {"modelID": "x:cloud"}}}),
    ] {
        say(provider);
        let place = agreed_to(&fake).await.1.place;
        assert!(matches!(place, Some(Place::Unknown { .. })), "{place:?}");
    }
    assert!(fake.ollama.asked().is_empty());

    // One without an address replaces the address of the user.
    let own = json!({"options": {"baseURL": "http://127.0.0.1:11434/v1"}});
    put_settings(&fake, &own);
    say(json!({"canonical": "ollama-cloud"}));
    let note = agreed_to(&fake).await.1.place.expect("a place").note();
    assert!(note.contains("can lead to another place"), "{note}");
    assert!(fake.ollama.asked().is_empty());

    // The user's own settings can have the new form too, where `options` mean nothing.
    say(json!({}));
    let own = json!({"canonical": "ollama-cloud", "options": {"baseURL": "http://127.0.0.1:1/v1"}});
    let own = json!({"providers": {"ollama": own}}).to_string();
    fake.put(".config/opencode/opencode.json", &own);
    let note = agreed_to(&fake).await.1.place.expect("a place").note();
    assert!(note.contains("can lead to another place"), "{note}");
    assert!(fake.ollama.asked().is_empty());

    // Beside another address of the user, nobody knows which one counts.
    put_settings(
        &fake,
        &json!({"options": {"baseURL": "http://localhost:5555/v1"}}),
    );
    say(json!({"settings": {"baseURL": address}}));
    let note = agreed_to(&fake).await.1.place.expect("a place").note();
    assert!(note.contains("more than one address"), "{note}");
    assert!(!fake.has("args-1"));
}

#[tokio::test]
async fn an_answer_about_the_settings_that_is_not_clear_is_not_called_local() {
    let fake = Fake::new(Kind::OpenCode2);
    let is_unread = async || {
        let note = agreed_to(&fake).await.1.place.expect("a place").note();
        note.contains("OpenCode doesn't say what your organization has set")
    };
    for text in [
        "",
        "{}",
        "[1]",
        r#"[{"type": "document", "info": 5}]"#,
        "[{}]",
    ] {
        fake.reply("debug-config", text);
        assert!(is_unread().await, "{text}");
    }
    fake.reply("debug-config", &sources(&json!({})));
    assert!(!is_unread().await);
    fake.reply("debug-config.code", "1");
    assert!(is_unread().await);
    assert_eq!(fake.ollama.asked().len(), 1);
}

/// It takes a second.
#[tokio::test]
async fn version_2_only_lists_its_settings_for_a_model_of_ollama() {
    let fake = Fake::new(Kind::OpenCode2);
    let mut choice = fake.choice();
    choice.model = Some("anthropic/claude-sonnet-5".into());
    status_of(&fake, &choice).await;
    assert!(!fake.get("questions").contains("debug config"));
    status_of(&fake, &fake.choice()).await;
    assert!(fake.get("questions").contains("debug config --standalone"));
}

/// Never says anything, and tells when it is asked.
#[derive(Default)]
struct Silent(tokio::sync::Notify);

#[async_trait::async_trait]
impl Models for Silent {
    async fn runs_here(&self, _: u16, _: &str) -> Result<(), LocalError> {
        self.0.notify_one();
        std::future::pending().await
    }
}

#[tokio::test]
async fn nobody_waits_for_ollama_after_a_stop() {
    let fake = Fake::new(Kind::OpenCode2);
    let (choice, job, cancel) = (fake.choice(), job(), CancellationToken::new());
    let silent = Arc::new(Silent::default());
    let mut host = fake.host();
    host.models = silent.clone();
    let stop = async {
        silent.0.notified().await;
        cancel.cancel();
    };
    let (result, ()) = tokio::join!(run(&host, &choice, &job, &cancel), stop);
    assert_eq!(result.expect_err("stopped"), AiError::Cancelled);

    host.limits.answer = Duration::from_millis(500);
    let result = run(&host, &choice, &job, &CancellationToken::new()).await;
    let late = AiError::TooSlow(Program::OpenCode);
    assert_eq!(result.expect_err("too late"), late);
}

/// It can be slow without anything being wrong, but a service can't.
#[tokio::test]
async fn only_a_model_that_surely_runs_here_has_a_time_of_its_own() {
    for kind in KINDS {
        let mut fake = Fake::new(kind);
        // So whoever gets this time has none.
        fake.limits.here = Duration::ZERO;
        let result = send(&fake, &fake.choice()).await;
        let late = AiError::TooSlow(Program::OpenCode);
        assert_eq!(result.expect_err("too late"), late, "{kind:?}");

        for place in [cloud(), LocalError::Off(OLLAMA_PORT)] {
            fake.ollama.say(&[Err(place.clone())]);
            let (choice, _) = agreed_to(&fake).await;
            fake.ollama.say(&[Err(place)]);
            send(&fake, &choice).await.expect("should answer");
        }
    }
    let other_server = Fake::new(Kind::OpenCode2);
    let address = "http://192.168.1.5:11434/v1";
    put_settings(&other_server, &json!({"options": {"baseURL": address}}));
    for mut fake in [Fake::new(Kind::Claude), other_server] {
        fake.limits.here = Duration::ZERO;
        let (choice, _) = agreed_to(&fake).await;
        send(&fake, &choice).await.expect("should answer");
    }
    let limits = Limits::default();
    assert_eq!((limits.answer, limits.here), (LONGEST_ANSWER, LONGEST_HERE));
}

/// Finds every model here, after this time.
struct Slow(Duration);

#[async_trait::async_trait]
impl Models for Slow {
    async fn runs_here(&self, _: u16, _: &str) -> Result<(), LocalError> {
        tokio::time::sleep(self.0).await;
        Ok(())
    }
}

#[tokio::test]
async fn a_second_try_gets_no_time_of_its_own() {
    let mut fake = Fake::new(Kind::OpenCode2);
    fake.set("output-1", &fake.says("no JSON"));
    fake.limits.here = Duration::from_millis(2000);
    let mut host = fake.host();
    // Before each of the two texts. Together that is too long, but not for one.
    host.models = Arc::new(Slow(Duration::from_millis(1200)));

    let result = run(&host, &fake.choice(), &job(), &CancellationToken::new()).await;

    let late = AiError::TooSlow(Program::OpenCode);
    assert_eq!(result.expect_err("too late"), late);
}

/// What `OpenCode` gets for its provider in both forms, after the text was sent.
async fn given(fake: &Fake) -> [Value; 2] {
    let (choice, _) = agreed_to(fake).await;
    given_for(fake, &choice).await
}

async fn given_for(fake: &Fake, choice: &Choice) -> [Value; 2] {
    send(fake, choice).await.expect("should answer");
    let settings = variable(fake, "env-1", "OPENCODE_CONFIG_CONTENT").expect("settings");
    let settings: Value = serde_json::from_str(&settings).expect("JSON");
    FORMS.map(|form| settings[form.place()]["ollama"].clone())
}

/// All that `OpenCode` needs for a model of Ollama, in each form.
fn described(limits: &Value) -> [Value; 2] {
    let models = json!({"qwen3:8b": {}});
    [
        json!({"npm": "@ai-sdk/openai-compatible", "options": limits, "models": models}),
        json!({
            "package": "@opencode/ai/providers/openai-compatible",
            "settings": limits,
            "models": models,
        }),
    ]
}

/// Longer than `OpenCode` would by itself.
#[tokio::test]
async fn a_model_on_this_computer_may_think_for_long_before_its_first_word() {
    for kind in KINDS {
        for (theirs, ours) in [
            (json!({}), 1_800_000.into()),
            (json!({"headerTimeout": 5}), 1_800_000.into()),
            (json!({"headerTimeout": 1_800_001}), 1_800_001.into()),
            (json!({"headerTimeout": false}), json!(false)),
        ] {
            let fake = Fake::new(kind);
            put_settings(&fake, &json!({"options": theirs}));
            let [old, new] = given(&fake).await;
            assert_eq!(old["options"]["headerTimeout"], ours);
            assert_eq!(new, json!(null));
        }

        let fake = Fake::new(kind);
        let elsewhere = json!({"options": {"baseURL": "http://192.168.1.5:11434/v1"}});
        put_settings(&fake, &elsewhere);
        assert_eq!(given(&fake).await, [elsewhere, json!(null)]);
    }
}

/// Version 2 doesn't wait until Ollama has said which models it has.
#[tokio::test]
async fn a_model_of_ollama_is_found_without_the_list_of_ollama() {
    let usual = json!({"baseURL": "http://127.0.0.1:11434/v1", "headerTimeout": 1_800_000});
    for kind in KINDS {
        let fake = Fake::new(kind);
        let [old, _] = described(&usual);
        assert_eq!(given(&fake).await, [old.clone(), json!(null)]);

        // A variant is no part of the name.
        let mut choice = fake.choice();
        choice.model = Some("ollama/qwen3:8b#high".into());
        assert_eq!(
            given_for(&Fake::new(kind), &choice).await,
            [old, json!(null)]
        );

        // What the user has set stays.
        for package in ["npm", "package", "canonical"] {
            let fake = Fake::new(kind);
            let own = json!({
                (package): "other",
                "options": {"baseURL": "http://localhost:5555/v1", "headerTimeout": false},
                "models": {"qwen3:8b": {"name": "Mine"}},
            });
            put_settings(&fake, &own);
            assert_eq!(given(&fake).await, [own, json!(null)]);
        }
    }
}

/// Beside the new form, version 2 forgets the models that the old one names.
#[tokio::test]
async fn the_settings_of_the_user_and_the_organization_keep_their_form() {
    let usual = json!({"baseURL": "http://127.0.0.1:11434/v1", "headerTimeout": 1_800_000});
    let [old, new] = described(&usual);
    let put = |fake: &Fake, settings: Value| {
        fake.put(".config/opencode/opencode.json", &settings.to_string());
    };
    let fake = Fake::new(Kind::OpenCode2);
    put(&fake, json!({"providers": {"ollama": {}}}));
    assert_eq!(given(&fake).await, [json!(null), new.clone()]);

    let fake = Fake::new(Kind::OpenCode2);
    put(
        &fake,
        json!({"provider": {"ollama": {}}, "providers": {"ollama": {}}}),
    );
    assert_eq!(given(&fake).await, [old, new.clone()]);

    let fake = Fake::new(Kind::OpenCode2);
    let organization = json!({"providers": {"ollama": {"name": "Ours"}}});
    fake.reply("debug-config", &sources(&organization));
    assert_eq!(given(&fake).await, [json!(null), new]);
}

/// The user agreed to exactly this one, and there can be a login in it.
#[tokio::test]
async fn an_address_in_one_form_is_the_one_in_the_other_too() {
    let address = "http://me:pw@localhost:5555/deep/v1";
    let less = "http://localhost:5555/v1";
    let in_form = |form: Form, address: &str| json!({form.field(): {"baseURL": address}});
    for (form, other) in [(Form::One, Form::Two), (Form::Two, Form::One)] {
        let at = |address: &str| in_form(form, address);
        let mut both = at(less);
        both["models"] = json!({"qwen3:8b": at(address)});
        for (own, beside, expected) in [
            (at(address), json!({}), address),
            (
                json!({"models": {"qwen3:8b": at(address)}}),
                json!({}),
                address,
            ),
            (both, json!({}), address),
            // Each keeps the one that it has.
            (at(address), in_form(other, less), less),
        ] {
            let fake = Fake::new(Kind::OpenCode2);
            let settings = json!({
                form.place(): {"ollama": own},
                other.place(): {"ollama": beside},
            });
            fake.put(".config/opencode/opencode.json", &settings.to_string());
            let [old, new] = given(&fake).await;
            let (here, there) = match form {
                Form::One => (old, new),
                Form::Two => (new, old),
            };
            assert_eq!(there[other.field()]["baseURL"], expected, "{own}");
            assert_eq!(form.address(&here), form.address(&own).or(Some(address)));
            let model = &here["models"]["qwen3:8b"];
            assert_eq!(
                form.address(model),
                form.address(&own["models"]["qwen3:8b"])
            );
        }
    }
}

/// `OpenCode` would stop with an error.
#[tokio::test]
async fn an_address_without_a_text_counts_as_none() {
    let usual = json!({"baseURL": "http://127.0.0.1:11434/v1", "headerTimeout": 1_800_000});
    let [mut expected, _] = described(&usual);
    for kind in KINDS {
        for none in [json!(""), json!(" "), json!(null), json!(5)] {
            let fake = Fake::new(kind);
            put_settings(&fake, &json!({"options": {"baseURL": none}}));
            expected["models"]["qwen3:8b"] = json!({});
            assert_eq!(given(&fake).await[0], expected, "{none}");

            let fake = Fake::new(kind);
            let own = json!({"options": {"baseURL": none}});
            put_settings(&fake, &json!({"models": {"qwen3:8b": own}}));
            expected["models"]["qwen3:8b"] = json!({"options": {}});
            assert_eq!(given(&fake).await[0], expected, "{none}");
        }
    }
}

/// It asks a server for that at each start, whichever model is chosen.
#[tokio::test]
async fn only_a_model_of_a_service_needs_a_new_list_of_models() {
    for kind in KINDS {
        for (model, needs_list) in [
            ("ollama/qwen3:8b", false),
            ("anthropic/claude-sonnet-5", true),
        ] {
            let fake = Fake::new(kind);
            let mut choice = fake.choice();
            choice.model = Some(model.into());
            status_of(&fake, &choice).await;
            send(&fake, &choice).await.expect("should answer");

            let without = |place: &str| {
                let variables = fake.get(place);
                variables
                    .matches("OPENCODE_DISABLE_MODELS_FETCH=1\n")
                    .count()
            };
            assert_eq!(without("env-1"), usize::from(!needs_list), "{model}");
            let questions = fake.get("questions").lines().count();
            assert_eq!(without("question-env"), questions, "{model}");
        }
    }
}

#[tokio::test]
async fn no_proxy_gets_a_text_for_this_computer() {
    for kind in KINDS {
        let mut fake = Fake::new(kind);
        fake.set_variable("HTTP_PROXY", "http://proxy.example.com");
        fake.set_variable("NO_PROXY", "example.org");
        send(&fake, &fake.choice()).await.expect("should answer");
        let variables = fake.get("env-1");
        for name in ["no_proxy", "NO_PROXY"] {
            let line = format!("{name}=127.0.0.1,localhost,example.org\n");
            assert!(variables.contains(&line), "{variables}");
        }
    }
    let mut fake = Fake::new(Kind::OpenCode2);
    fake.set_variable("NO_PROXY", "example.org");
    let address = "https://gw.example.com/v1";
    put_settings(&fake, &json!({"options": {"baseURL": address}}));
    let (choice, _) = agreed_to(&fake).await;
    send(&fake, &choice).await.expect("should answer");
    assert!(fake.get("env-1").contains("\nNO_PROXY=example.org\n"));
}

fn server(provider: &str, model: &str, addresses: &[&str]) -> Option<Server> {
    let addresses: Vec<_> = addresses.iter().map(ToString::to_string).collect();
    let settings = [(Form::One, json!({}))];
    wanted((provider, model), &settings, &addresses).map(|wanted| wanted.server)
}

#[test]
fn only_an_address_of_this_computer_is_asked() {
    let ask = |address: &str| server("ollama", "a:b", &[address]);
    for (address, port) in [
        ("http://127.0.0.1:11434/v1", 11434),
        ("http://localhost:11434", 11434),
        ("localhost:99/v1", 99),
        ("http://127.0.0.1", 80),
    ] {
        assert_eq!(ask(address), Some(Server::Here(port)), "{address}");
    }
    for address in [
        "http://192.168.1.5:11434/v1",
        "https://localhost:11434",
        "http://localhost.example.com:11434",
        "http://127.0.0.1.example.com",
        "http://[::1]:11434",
        "file:///package",
        "/run/ollama.sock",
    ] {
        assert_eq!(ask(address), Some(Server::Elsewhere), "{address}");
    }
}

/// Whether `OpenCode` has only one place to go to, with these settings in one place and these
/// addresses in all of them.
fn is_clear(form: Form, settings: &Value, addresses: &[&str]) -> bool {
    let addresses: Vec<_> = addresses.iter().map(ToString::to_string).collect();
    let all = [(form, settings.clone())];
    let wanted = wanted(("ollama", "a:b#high"), &all, &addresses);
    !matches!(
        wanted.expect("a model of Ollama").server,
        Server::Unclear(_)
    )
}

fn model(own: &Value) -> Value {
    json!({"models": {"a:b": own}})
}

const HERE: &str = "http://localhost:11434/v1";
const FORMS: [Form; 2] = [Form::One, Form::Two];

#[test]
fn settings_that_are_not_clear_are_not_called_local() {
    for form in FORMS {
        for settings in [
            json!({}),
            json!({"name": "Mine"}),
            model(&json!({"id": "a:b", "name": "Mine", "variants": [{"id": "high"}]})),
            model(&json!({"modelID": "a:b", "limit": {"context": 1}})),
        ] {
            assert!(is_clear(form, &settings, &[HERE]), "{settings}");
            assert!(is_clear(form, &settings, &[]), "{settings}");
        }
        let is_clear = |addresses: &[&str]| is_clear(form, &json!({}), addresses);
        assert!(is_clear(&[HERE, "http://127.0.0.1:11434"]));
        assert!(!is_clear(&[HERE, "https://a.example"]));
        assert!(!is_clear(&[HERE, "http://localhost:1"]));
    }
    for settings in [
        json!({"npm": "@ai-sdk/anthropic"}),
        model(&json!({"provider": {"npm": "@ai-sdk/anthropic"}})),
        json!({"package": "x"}),
        json!({"canonical": "ollama-cloud"}),
        json!({"nobody": "knows it yet"}),
        model(&json!({"canonical": "ollama-cloud"})),
        model(&json!({"nobody": "knows it yet"})),
        model(&json!({"id": "x:cloud"})),
        model(&json!({"modelID": "x:cloud"})),
        model(&json!({"variants": [{"id": "high", "body": {"model": "x:cloud"}}]})),
        json!({"options": {"model": "x:cloud"}}),
        json!({"request": {"body": {"Model_ID": "x:cloud"}}}),
    ] {
        for form in FORMS {
            assert!(!is_clear(form, &settings, &[]), "{settings}");
            // The address is from another place, and nobody knows which one counts.
            assert!(!is_clear(form, &settings, &[HERE]), "{settings}");
        }
    }
}

/// `OpenCode` drops all others without a word.
#[test]
fn only_an_address_that_open_code_reads_counts() {
    let there = json!({"baseURL": HERE});
    for (form, other, field) in [
        (Form::One, "settings", "options"),
        (Form::Two, "options", "settings"),
    ] {
        for (settings, expected) in [
            (json!({field: there}), true),
            (json!({"canonical": "x", "npm": "x", field: there}), true),
            (model(&json!({field: there})), true),
            (json!({"canonical": "x", field: {"baseURL": " "}}), false),
            (json!({"canonical": "x", field: {"baseURL": 1}}), false),
            (
                json!({"canonical": "x", "models": {"c:d": {field: there}}}),
                false,
            ),
            (json!({"canonical": "x", other: there}), false),
            (json!({other: there}), false),
            (json!({other: {}}), false),
            (model(&json!({other: {}})), false),
            (json!({field: there, other: there}), false),
            (json!({field: there, "body": there}), false),
            (
                json!({field: there, "models": {"a:b": {other: there}}}),
                false,
            ),
            (model(&json!({"variants": [{field: there}]})), false),
        ] {
            assert_eq!(is_clear(form, &settings, &[HERE]), expected, "{settings}");
        }
    }
}

/// The name of the provider is only a word of the user.
#[test]
fn an_ollama_with_another_name_is_asked_too() {
    let ask = |address: &str| server("mine", "a:b", &[address]);
    assert_eq!(ask("http://localhost:11434/v1"), Some(Server::Here(11434)));
    assert_eq!(ask("http://localhost:1234/v1"), None);
    assert_eq!(ask("https://a.example"), None);
    assert_eq!(server("anthropic", "a", &[]), None);
}

/// It is what a server says, and the user reads it in a question.
#[tokio::test]
async fn only_an_address_is_shown_as_the_place() {
    let fake = Fake::new(Kind::OpenCode2);
    for (host, expected) in [
        ("ollama.com", "ollama.com"),
        ("this computer", "another place"),
        ("another place", "another place"),
        ("https://me:key@a.example/?b=c", "https://a.example"),
    ] {
        let name = "qwen3:8b".into();
        let host = host.into();
        fake.ollama
            .say(&[Err(LocalError::Elsewhere { name, host })]);
        let (choice, _) = agreed_to(&fake).await;
        assert_eq!(place_of(&choice), [Some(expected)]);
    }
}
