//! The engine in the background, if it runs. It is never started for a report.

use std::time::Duration;

use jiff::Timestamp;
use tokio::runtime::Builder;
use tokio::time::{Instant, timeout_at};

use super::{Part, Words};
use crate::ai::Version;
use crate::domain::Snapshot;
use crate::engine::lock::{LockError, holder};
use crate::paths::Paths;
use crate::protocol::{PROTOCOL, ToUi};
use crate::ui::client::{ClientError, connect};

pub(super) const TITLE: &str = "Engine";
const PATIENCE: Duration = Duration::from_secs(5);
const NO_ANSWER: &str = "running, but it didn't answer in time";

pub(super) fn part(paths: &Paths, now: Timestamp) -> Part {
    part_within(PATIENCE, paths, now)
}

fn part_within(patience: Duration, paths: &Paths, now: Timestamp) -> Part {
    match holder(&paths.lock) {
        Ok(None) => Part::only(TITLE, "not running"),
        Ok(Some(holder)) if holder.is_starting => Part::only(TITLE, "starting"),
        Ok(Some(_)) => match Builder::new_current_thread().enable_all().build() {
            Ok(runtime) => {
                let end = Instant::now() + patience;
                runtime.block_on(ask(end, paths, now))
            }
            Err(error) => Part::only(TITLE, Words::unread(error.kind())),
        },
        Err(error) => Part::only(TITLE, about_lock(&error)),
    }
}

fn about_lock(error: &LockError) -> Words {
    match error {
        LockError::Unsupported(_) => "couldn't be read: the disk has no locks".into(),
        LockError::File { path: _, source } => Words::unread(source.kind()),
    }
}

async fn ask(end: Instant, paths: &Paths, now: Timestamp) -> Part {
    let mut client = match timeout_at(end, connect(paths)).await {
        Ok(Ok(Some(client))) => client,
        // It has stopped just now.
        Ok(Ok(None)) => return Part::only(TITLE, "not running"),
        Ok(Err(ClientError::Connect { path: _, source })) => {
            let why = Words::of(&[&"running, but it can't be reached: ", &source.kind()]);
            return Part::only(TITLE, why);
        }
        Ok(Err(ClientError::Lock(error))) => return Part::only(TITLE, about_lock(&error)),
        Ok(Err(_)) | Err(_) => return Part::only(TITLE, NO_ANSWER),
    };
    let mut part = Part::new(TITLE);
    while let Ok(Some(message)) = timeout_at(end, client.next()).await {
        match message {
            ToUi::Welcome {
                protocol,
                version,
                busy,
            } => {
                part.say("State", "running");
                let version = Version::find(&version);
                let version = version.map_or("not known".into(), |x| Words::of(&[&x]));
                part.say("Version", version);
                part.say("Running sessions", Words::of(&[&busy]));
                if protocol != PROTOCOL {
                    let other = Words::of(&[&protocol, &", but this cruisectl speaks ", &PROTOCOL]);
                    part.say("Protocol", other);
                    // It says nothing more to this one.
                    return part;
                }
                part.say("Protocol", Words::of(&[&protocol]));
            }
            ToUi::Snapshot(snapshot) => {
                tell(&mut part, &snapshot, now);
                return part;
            }
            _ => {}
        }
    }
    if part.lines.is_empty() {
        return Part::only(TITLE, NO_ANSWER);
    }
    part.say("Its data", "couldn't be read: there was no answer in time");
    part
}

/// All of it is counted here, since everything in it is the user's.
fn tell(part: &mut Part, snapshot: &Snapshot, now: Timestamp) {
    let is_known = |is_known| if is_known { "known" } else { "not known" };
    part.say("Account at Jira", is_known(snapshot.account.is_some()));
    part.say("Account at GitHub", is_known(snapshot.github_me.is_some()));
    let answered = snapshot.synced_at.map_or("not known".into(), |at| {
        let minutes = now.duration_since(at).as_mins().max(0).unsigned_abs();
        Words::of(&[&minutes, &" minutes ago"])
    });
    part.say("Last answer of Jira", answered);
    let works = snapshot.works.as_ref().map(Vec::len);
    let counts = [
        ("Problems that it shows", Some(snapshot.problems.len())),
        (
            "Services that it doesn't ask now",
            Some(snapshot.pauses.len()),
        ),
        ("Stories", Some(snapshot.stories.len())),
        ("Pull requests", Some(snapshot.prs.len())),
        ("Runs", Some(snapshot.runs.len())),
        ("Sessions", Some(snapshot.sessions.len())),
        ("Stories of agents that work by themselves", works),
    ];
    for (what, count) in counts {
        let count = count.map_or("not known".into(), |count| Words::of(&[&count]));
        part.say(what, count);
    }
    part.say("Too much to show all", Words::yes_or_no(snapshot.is_cut));
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File};
    use std::os::unix::net::UnixListener;

    use tempfile::TempDir;
    use uuid::Uuid;

    use super::super::tests::paths;
    use super::*;
    use crate::domain::fixtures;

    fn lines(paths: &Paths) -> Vec<String> {
        let part = part_within(Duration::from_millis(300), paths, Timestamp::now());
        part.lines.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn an_engine_that_can_not_be_asked_is_told_from_one_that_does_not_run() {
        let folder = TempDir::new().expect("temp dir");
        let paths = paths(folder.path());
        assert_eq!(lines(&paths), ["not running"]);

        fs::create_dir_all(&paths.data_dir).expect("create");
        let lock = File::create(&paths.lock).expect("create");
        lock.try_lock().expect("free");
        fs::write(&paths.lock, format!("{}\n", Uuid::new_v4())).expect("write");
        assert_eq!(lines(&paths), ["starting"]);

        let socket = folder.path().join("s");
        let _listens = UnixListener::bind(&socket).expect("bind");
        let place = format!("{}\n{}\n", Uuid::new_v4(), socket.display());
        fs::write(&paths.lock, place).expect("write");
        assert_eq!(lines(&paths), ["running, but it didn't answer in time"]);
    }

    #[test]
    fn a_lock_that_can_not_be_read_is_said() {
        let folder = TempDir::new().expect("temp dir");
        let mut paths = paths(folder.path());
        paths.lock = folder.path().join("file/lock");
        fs::write(folder.path().join("file"), "").expect("write");

        assert_eq!(lines(&paths), ["couldn't be read: not a directory"]);
    }

    #[test]
    fn its_data_are_only_counted() {
        let mut snapshot = fixtures::snapshot();
        snapshot.synced_at = Some(fixtures::at(0));
        snapshot.problems = vec!["secret".into(), "secret".into()];
        snapshot.works = None;
        snapshot.is_cut = true;
        let mut part = Part::new(TITLE);

        tell(&mut part, &snapshot, fixtures::at(150));

        let lines: Vec<_> = part.lines.iter().map(ToString::to_string).collect();
        let stories = format!("Stories: {}", snapshot.stories.len());
        let has = |line: &str| assert!(lines.iter().any(|x| x == line), "{line}: {lines:?}");
        has("Last answer of Jira: 2 minutes ago");
        has("Problems that it shows: 2");
        has("Stories of agents that work by themselves: not known");
        has("Too much to show all: yes");
        has(&stories);
        assert!(!part.to_string().contains("secret"), "{part}");

        // As after a change of the clock.
        let mut part = Part::new(TITLE);
        tell(&mut part, &snapshot, fixtures::at(-150));
        assert!(
            part.to_string().contains(" Jira: 0 minutes ago\n"),
            "{part}"
        );
    }
}
