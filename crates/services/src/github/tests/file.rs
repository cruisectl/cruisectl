//! A whole file of a pull request.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::Value;

use super::*;
use crate::domain::{PrId, Sha};
use crate::github::file::read;
use crate::github::reader::Reader;

const FILE: &str = "/repos/shop/pay/contents/src/two%20words.rs";
const BLOB: &str = "/repos/shop/pay/git/blobs/b10b";
const CODE: &str = "fn main() {}\n";

async fn open(client: &Client, commit: &str, path: &str) -> Result<Vec<u8>, Failed> {
    let pr = PrId {
        repo: "shop/pay".into(),
        number: 7,
    };
    let on = Reader::new(client.clone()).for_user();
    read(&on, &pr, &Sha(commit.into()), path).await
}

/// In lines, as GitHub sends it.
fn encoded() -> String {
    let text = STANDARD.encode(CODE);
    format!("{}\n{}\n", &text[..8], &text[8..])
}

fn described(size: usize, content: &str, encoding: &str) -> Value {
    json!({
        "type": "file",
        "size": size,
        "sha": "b10b",
        "content": content,
        "encoding": encoding,
    })
}

async fn answer(body: Value) -> Result<Vec<u8>, Failed> {
    let blob = json!({"content": encoded(), "encoding": "base64", "size": CODE.len()});
    let (_fake, client) = start(alex().page(FILE, body).page(BLOB, blob)).await;
    open(&client, "b2", "src/two words.rs").await
}

#[tokio::test(start_paused = true)]
async fn a_file_is_read_as_it_is_in_the_commit() {
    let whole = described(CODE.len(), &encoded(), "base64");
    let (fake, client) = start(alex().page(FILE, whole)).await;
    let read = open(&client, "b2", "src/two words.rs").await;

    assert_eq!(read, Ok(CODE.into()));
    assert_eq!(asked(&fake)[0].url.query(), Some("ref=b2"));
}

#[tokio::test(start_paused = true)]
async fn a_large_file_is_read_in_another_way() {
    assert_eq!(
        answer(described(CODE.len(), "", "none")).await,
        Ok(CODE.into())
    );
}

#[tokio::test(start_paused = true)]
async fn half_a_file_is_none() {
    for body in [
        described(CODE.len() + 1, &encoded(), "base64"),
        described(CODE.len(), "%%%", "base64"),
    ] {
        let read = answer(body).await;
        assert!(matches!(read, Err(Failed::Unreadable(_))), "{read:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn what_is_no_file_or_too_large_is_refused() {
    let link = json!({"type": "symlink", "size": 3, "sha": "b10b", "target": "a.rs"});
    let huge = described(21 * 1024 * 1024, "", "none");
    for body in [json!([]), link, huge] {
        let read = answer(body).await;
        assert!(matches!(read, Err(Failed::Refused(_))), "{read:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn only_a_commit_and_a_path_below_get_into_the_address() {
    let (fake, client) = start(alex()).await;
    for (commit, path) in [
        ("main", "a.rs"),
        ("", "a.rs"),
        ("b2", "../../user"),
        ("b2", ""),
    ] {
        let read = open(&client, commit, path).await;
        assert!(
            matches!(read, Err(Failed::Refused(_))),
            "{commit} {path}: {read:?}"
        );
    }
    assert_eq!(asked(&fake).len(), 0);
}
