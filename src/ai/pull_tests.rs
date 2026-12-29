//! What a made-up Ollama says while it downloads a model.

use serde_json::Value;

use super::*;
use crate::http::fake::{Fake, Reply, Seen, Service};

const NAME: &str = "small:9b";
const SIZE: u64 = 1_000;

struct Ollama;

impl Service for Ollama {
    fn answer(&mut self, _: &Seen) -> Option<Reply> {
        None
    }

    fn missing(_: &str) -> Reply {
        Reply::text(404, "404 page not found")
    }
}

fn with(path: &str, reply: Reply) -> Fake<Ollama> {
    let fake = Fake::start();
    let method = if path == "/api/version" {
        "GET"
    } else {
        "POST"
    };
    fake.on(method, "127.0.0.1", path, reply);
    fake
}

fn ollama(fake: &Fake<Ollama>) -> LocalOllama {
    LocalOllama::of(Web::to_fake(fake))
}

fn lines(lines: &[Value]) -> Reply {
    let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
    Reply::text(200, text)
}

fn part(digest: &str, done: u64, total: u64) -> Value {
    // As Ollama does it, without a field for nothing.
    if done == 0 {
        return json!({"status": "pulling", "digest": digest, "total": total});
    }
    json!({"status": "pulling", "digest": digest, "total": total, "completed": done})
}

async fn pull(reply: Reply) -> (Result<(), PullError>, Vec<PullStep>) {
    let fake = with("/api/pull", reply);
    let mut steps = Vec::new();
    let ollama = ollama(&fake);
    let result = ollama.pull(NAME, SIZE, |step| steps.push(step)).await;
    let seen = fake.seen();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].url.as_str(), "http://127.0.0.1:11434/api/pull");
    assert_eq!(seen[0].body, json!({"model": NAME}).to_string().as_bytes());
    (result, steps)
}

fn loading(done: u64, total: u64) -> PullStep {
    PullStep::Loading { done, total }
}

#[tokio::test]
async fn a_download_says_how_far_all_its_files_are() {
    let (result, steps) = pull(lines(&[
        json!({"status": "pulling manifest"}),
        part("a", 0, 900),
        part("a", 450, 900),
        part("a", 900, 900),
        part("b", 40, 200),
        part("b", 200, 200),
        json!({"status": "verifying sha256 digest"}),
        json!({"status": "writing manifest"}),
        json!({"status": "success"}),
    ]))
    .await;

    assert_eq!(result, Ok(()));
    assert_eq!(
        steps,
        [
            loading(0, 1_000),
            loading(0, 1_000),
            loading(450, 1_000),
            loading(900, 1_000),
            // It is bigger than we thought.
            loading(940, 1_100),
            loading(1_100, 1_100),
            PullStep::Checking,
            PullStep::Checking,
            PullStep::Checking,
        ]
    );
}

#[tokio::test]
async fn a_download_that_ollama_gives_up_says_why() {
    let why = json!({"error": "no space left \u{1b}on device"});
    let refused = Err(PullError::Refused {
        name: NAME.into(),
        why: "no space left on device".into(),
    });
    // After the first word its status is fine, before that it isn't.
    let late = pull(lines(&[part("a", 1, 900), why.clone()])).await;
    let early = pull(Reply::json(500, &why)).await;

    assert_eq!(late.0, refused);
    assert_eq!(early.0, refused);
}

/// What Ollama 0.40 says after a lost connection, but for the numbers. The address is signed,
/// so it must not be told, and the reason comes after it.
#[tokio::test]
async fn a_reason_with_a_signed_address_keeps_only_what_helps() {
    let signed = "X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Credential=0000%2F20261229%2Fauto%2Fs3\
        %2Faws4_request&X-Amz-Date=20261229T062042Z&X-Amz-Expires=86400&X-Amz-SignedHeaders=host\
        &X-Amz-Signature=0000";
    let why = format!(
        "max retries exceeded: Get \"https://0000.r2.cloudflarestorage.com/ollama/docker/registry\
         /v2/blobs/sha256/e5/{}/data?{signed}\": read tcp 127.0.0.1:56384->127.0.0.1:5999: read: \
         connection reset by peer",
        "e56a".repeat(16)
    );

    let (result, _) = pull(lines(&[part("a", 1, 900), json!({"error": why})])).await;

    assert_eq!(
        result.expect_err("no download").to_string(),
        "Ollama couldn't download small:9b: max retries exceeded: \
         Get \"https://0000.r2.cloudflarestorage.com\": read tcp 127.0.0.1:56384->127.0.0.1:5999: \
         read: connection reset by peer\n\
         Once that is solved, try again: the download goes on where it stopped."
    );
}

#[tokio::test]
async fn a_download_without_a_clear_end_is_not_done() {
    let stopped = Err(PullError::Stopped(NAME.into()));
    for reply in [
        lines(&[part("a", 900, 900)]),
        lines(&[part("a", 900, 900)]).cut(),
        lines(&[]),
        Reply::text(200, "success"),
        Reply::text(200, r#"["success"]"#),
        Reply::text(404, "404 page not found"),
    ] {
        assert_eq!(pull(reply).await.0, stopped);
    }
}

#[tokio::test]
async fn numbers_that_can_not_be_right_do_no_harm() {
    let (result, steps) = pull(lines(&[
        part("a", 2_000, 900),
        part("b", u64::MAX, u64::MAX),
        json!({"digest": "c", "total": -5, "completed": "x"}),
        json!({"status": "success"}),
    ]))
    .await;

    assert_eq!(result, Ok(()));
    assert_eq!(steps[0], loading(900, 1_000));
    assert_eq!(steps[1], loading(u64::MAX, u64::MAX));
}

#[tokio::test]
async fn a_model_on_the_internet_is_never_downloaded() {
    for name in ["big:cloud", "big:20b-cloud", "--big"] {
        let fake = with("/api/pull", lines(&[json!({"status": "success"})]));

        let result = ollama(&fake).pull(name, SIZE, |_| {}).await;

        assert!(matches!(result, Err(PullError::Local(_))), "{name}");
        assert!(fake.seen().is_empty(), "{name}");
    }
}

#[tokio::test]
async fn an_ollama_that_agents_can_not_use_is_known_before_the_download() {
    let check = async |reply: Reply| {
        let fake = with("/api/version", reply);
        ollama(&fake).check(NAME).await
    };
    let version = |version: &str| Reply::json(200, &json!({"version": version}));

    for fine in ["0.18.0", "0.40.26", "1.0.0", "0.41.0-rc1", "0.0.0"] {
        assert_eq!(check(version(fine)).await, Ok(()), "{fine}");
    }
    for old in ["0.17.9", "0.9.1"] {
        let error = Err(LocalError::Old("small:9b:local".into()));
        assert_eq!(check(version(old)).await, error, "{old}");
    }
    for odd in [
        version("new"),
        Reply::text(200, "hello"),
        Reply::text(404, "404 page not found"),
    ] {
        let error = Err(LocalError::Unclear("its version".into()));
        assert_eq!(check(odd).await, error);
    }
    assert_eq!(
        check(Reply::text(200, "").lost()).await,
        Err(LocalError::Unclear("its version".into()))
    );
}

#[tokio::test]
async fn an_ollama_that_does_not_run_says_how_to_start_it() {
    // Nobody can listen at this port.
    let ollama = LocalOllama {
        web: Web::to_this_computer().expect("a client"),
        port: 0,
    };

    assert_eq!(ollama.check(NAME).await, Err(LocalError::Off(0)));
}
