use serde_json::{Value, json};

use super::*;
use crate::domain::{ChangeSize, HowBig};
use crate::github::client::Client;
use crate::github::fake::{Data, Fake, Reply};
use crate::github::tests::start;

const PULL: &str = "/repos/shop/pay/pulls/7";
const FILES: &str = "/repos/shop/pay/pulls/7/files";

fn seven() -> PrId {
    PrId {
        repo: "shop/pay".into(),
        number: 7,
    }
}

fn text(text: &str) -> Value {
    json!({"mode": 33_188, "object": {"text": text, "isTruncated": false}})
}

/// The files in `.github`, at the root and in `docs`.
fn at_base(files: [Value; 3]) -> Reply {
    let [github, root, docs] = files;
    let commit = json!({"github": github, "root": root, "docs": docs});
    let pr =
        json!({"author": {"__typename": "User", "login": "alex"}, "baseRef": {"target": commit}});
    Reply::graph(&json!({"repository": {"pullRequest": pr}}), &[])
}

fn file(name: &str) -> Value {
    json!({
        "sha": "bbcd538c8e72b8c175046e27cc8f907076331401",
        "filename": name,
        "status": "modified",
        "additions": 1,
        "deletions": 0,
    })
}

async fn github(owners: Reply, files: Vec<Value>, count: usize) -> (Fake, Client) {
    let pull = json!({"head": {"sha": "a1"}, "base": {"sha": "b0"}, "changed_files": count});
    let data = Data::default().person("ghp_made-up-by-alex", 101, "alex");
    let data = data.query("CodeOwners", owners);
    start(data.page(PULL, pull).page(FILES, files.into())).await
}

async fn owners(files: [Value; 3], changed: Vec<Value>) -> Owners {
    let count = changed.len();
    let (_fake, client) = github(at_base(files), changed, count).await;
    look(&client).await.expect("owners")
}

async fn look(client: &Client) -> Result<Owners, Failed> {
    read(&Reader::new(client.clone()).for_user(), &seven()).await
}

fn named(names: &[&str]) -> Owners {
    Owners {
        names: names.iter().map(|name| (*name).into()).collect(),
        unread: None,
    }
}

#[tokio::test(start_paused = true)]
async fn the_owners_of_the_changed_files_are_named_without_the_author() {
    let file_of_owners = text("* @lena\n/src/pay/ @shop/pay @alex\n");
    let files = [Value::Null, file_of_owners, Value::Null];
    let changed = vec![file("src/pay/card.rs")];
    assert_eq!(owners(files.clone(), changed).await, named(&["@shop/pay"]));
    let changed = vec![file("README.md"), file("src/pay/card.rs")];
    assert_eq!(owners(files, changed).await, named(&["@lena", "@shop/pay"]));
}

/// A file that moves away is a change for those who had it.
#[tokio::test(start_paused = true)]
async fn the_owners_of_the_old_name_are_asked_too() {
    let mut moved = file("src/new.rs");
    moved["status"] = "renamed".into();
    moved["previous_filename"] = "old/pay.rs".into();
    let files = [text("/old/ @lena"), Value::Null, Value::Null];
    assert_eq!(owners(files, vec![moved]).await, named(&["@lena"]));
}

#[tokio::test(start_paused = true)]
async fn only_the_first_file_counts() {
    let files = [Value::Null, text("* @lena"), text("* @sam")];
    let changed = vec![file("a.rs")];
    assert_eq!(owners(files, changed.clone()).await, named(&["@lena"]));
    let files = [text(""), text("* @lena"), Value::Null];
    assert_eq!(owners(files, changed).await, named(&[]));
}

#[tokio::test(start_paused = true)]
async fn without_a_file_nobody_reads_the_changes() {
    let none = at_base([Value::Null, Value::Null, Value::Null]);
    let (fake, client) = github(none, vec![file("a.rs")], 1).await;
    assert_eq!(look(&client).await, Ok(named(&[])));
    let paths = fake.seen();
    let has_files = paths.iter().any(|seen| seen.url.path() == FILES);
    assert!(!has_files);
}

/// Then others may be asked too, and the user has to hear that.
#[tokio::test(start_paused = true)]
async fn what_can_not_be_read_is_said() {
    let all = || text("* @lena");
    let none = || [Value::Null, Value::Null];
    let look = async |first: Value, changed: Vec<Value>, count: usize| {
        let [root, docs] = none();
        let (_fake, client) = github(at_base([first, root, docs]), changed, count).await;
        look(&client).await.expect("owners")
    };
    let cut = look(all(), vec![file("a.rs")], 2).await;
    assert_eq!(cut.names, ["@lena"]);
    let why = "GitHub doesn't list all changed files.";
    assert_eq!(cut.unread.as_deref(), Some(why));

    let odd = look(all(), vec![file("a\u{200b}.rs")], 1).await;
    let why = "A changed file has a name that can't be shown.";
    assert_eq!(odd.unread.as_deref(), Some(why));

    let unclear = look(text("* @lena\n!b.rs @sam"), vec![file("a.rs")], 1).await;
    let why = "CODEOWNERS has a line that GitHub doesn't support.";
    assert_eq!(unclear.unread.as_deref(), Some(why));

    let mut long = all();
    long["object"]["isTruncated"] = true.into();
    // It is a link to another file.
    let mut link = text("../OWNERS");
    link["mode"] = 40_960.into();
    let folder = json!({"mode": 16_384, "object": {}});
    for file_of_owners in [long, link, folder] {
        let unread = look(file_of_owners, vec![file("a.rs")], 1).await;
        assert_eq!(unread.names, [""; 0]);
        let why = "GitHub doesn't show the text of .github/CODEOWNERS.";
        assert_eq!(unread.unread.as_deref(), Some(why));
    }

    let many = "a.rs @lena\n".repeat(60_000);
    let changed: Vec<Value> = (0..100).map(|nth| file(&format!("{nth}.rs"))).collect();
    let too_much = look(text(&many), changed, 100).await;
    let why = "There are too many files and owners to compare them.";
    assert_eq!(too_much.unread.as_deref(), Some(why));
}

#[tokio::test(start_paused = true)]
async fn a_pull_request_or_a_branch_that_is_gone_is_an_error() {
    let gone = Reply::graph(&json!({"repository": {"pullRequest": null}}), &[]);
    let (_fake, client) = github(gone, Vec::new(), 0).await;
    assert_eq!(look(&client).await, Err(Failed::NotFound));

    let pr = json!({"author": null, "baseRef": null});
    let gone = Reply::graph(&json!({"repository": {"pullRequest": pr}}), &[]);
    let (_fake, client) = github(gone, Vec::new(), 0).await;
    let why = "The branch that it goes into is gone.";
    assert_eq!(look(&client).await, Err(Failed::Refused(why.into())));
}

/// GitHub does as if it weren't there.
#[tokio::test(start_paused = true)]
async fn a_file_that_is_too_large_has_no_owners() {
    let large = format!("* @lena\n#{}", "x".repeat(MOST_BYTES));
    let files = [text(&large), Value::Null, Value::Null];
    assert_eq!(owners(files, vec![file("a.rs")]).await, named(&[]));
}

/// Without the size, the user still has to hear whom GitHub asks.
#[tokio::test(start_paused = true)]
async fn the_size_of_the_change_comes_with_the_owners() {
    let team = async |files: Vec<Value>, count| {
        let (_fake, client) = github(
            at_base([Value::Null, Value::Null, Value::Null]),
            files,
            count,
        )
        .await;
        let on = Reader::new(client).for_user();
        for_team(&on, &seven()).await.expect("notes")
    };
    let files = || vec![file("src/a.rs"), file("Cargo.lock"), file("src/b.rs")];
    let size = |is_cut| ChangeSize {
        lines: 2,
        files: 2,
        is_cut,
        largest: vec![("src/a.rs".into(), 1), ("src/b.rs".into(), 1)],
    };
    let known = |is_cut| HowBig::Known {
        size: size(is_cut),
        most: None,
    };
    assert_eq!(team(files(), 3).await.size, known(false));
    assert_eq!(team(files(), 4).await.size, known(true));

    let bare = json!({"sha": 7});
    let team = team(vec![bare], 1).await;
    assert_eq!(
        (team.owners, team.size),
        (Owners::default(), HowBig::Unread)
    );
}
