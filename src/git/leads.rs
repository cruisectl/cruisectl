//! Whether Git can read all that leads to commits in a Git folder: names, and the lists of where
//! they were before. It passes over the rest, often without a word, and then nobody hears of the
//! commits there.

use std::collections::HashSet;
use std::io::{self, BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

use super::error::GitError;
use super::files::on_disk;
use super::program::failure;
use super::repo::Commit;
use super::run::Output;
use super::stand_in::StandIn;
use super::walk::Place;

/// Changes that Git has put away for the time of a rebase or merge. Nothing else leads there.
const PUT_AWAY: [&str; 3] = [
    "rebase-merge/autostash",
    "rebase-apply/autostash",
    "MERGE_AUTOSTASH",
];
/// More than any ID with the end of its line.
const LONGEST_ID: usize = 100;
/// Far more than the IDs, the author and the time in a line of a list.
const LONGEST_FACTS: u64 = 4096;
/// Of the rest of such a line, in bytes. An agent can make a file huge without filling it, and
/// then reading it would take hours.
const LONGEST_REST: usize = 1024 * 1024;

/// Fails if there is anything that Git would pass over. Returns the commits that have to be
/// asked for by their ID, because `--all` and `--reflog` don't find them.
pub(super) async fn check_leads(stand_in: &StandIn<'_>) -> Result<Vec<Commit>, GitError> {
    let data = stand_in.data().to_path_buf();
    let put_away = on_disk(move || {
        let place = check_files(&data, &["refs", "logs"])?;
        put_away_in(&data, &place)
    });
    let put_away = put_away.await?;
    names(stand_in, &[]).await?;
    let head = stand_in.call(["symbolic-ref", "--quiet", "HEAD"]);
    let answer = stand_in.answer(&head).await?;
    let is_detached = match answer.code {
        // A branch without a commit is fine. The others were looked at above.
        Some(0) => false,
        Some(1) => true,
        _ => return Err(damaged(stand_in, &answer)),
    };
    let head = is_detached.then_some(("HEAD", "HEAD"));
    let of_files = put_away
        .iter()
        .map(|(file, commit)| (*file, commit.as_str()));
    for (file, commit) in head.into_iter().chain(of_files) {
        let look = stand_in.call(["cat-file", "-e", commit]);
        let answer = stand_in.answer(&look).await?;
        if answer.code == Some(0) {
            continue;
        }
        // Git says nothing about an ID that isn't there.
        let why = if answer.errors.is_empty() {
            "its commit is missing".to_string()
        } else {
            failure(&answer).to_string()
        };
        let path = stand_in.data().join(file);
        return Err(GitError::Damaged { path, why });
    }
    Ok(put_away.into_iter().map(|(_, commit)| commit).collect())
}

/// The commits with a name in this folder of `refs`, each once. Fails if Git would pass over
/// anything there, or if a name leads to something else.
pub(super) async fn names_below(
    stand_in: &StandIn<'_>,
    start: &'static str,
) -> Result<HashSet<Commit>, GitError> {
    let data = stand_in.data().to_path_buf();
    on_disk(move || check_files(&data, &[start]).map(drop)).await?;
    let names = names(stand_in, &[start]).await?;
    let commits = names.lines().map(|line| {
        let commit = line.strip_prefix("commit ").and_then(Commit::parse);
        commit.ok_or_else(|| GitError::Damaged {
            path: stand_in.data().join(start),
            why: "a name in it leads to no commit".to_string(),
        })
    });
    commits.collect()
}

/// The kind and the ID of all that has a name, or a name below `start`.
async fn names(stand_in: &StandIn<'_>, start: &[&str]) -> Result<String, GitError> {
    let words = ["for-each-ref", "--format=%(objecttype) %(objectname)"];
    let names = stand_in.words(&[&words[..], start].concat());
    let answer = stand_in.answer(&names.long()).await?;
    // It only warns about a name that it can't read.
    if answer.code != Some(0) || !answer.errors.is_empty() {
        return Err(damaged(stand_in, &answer));
    }
    Ok(String::from_utf8_lossy(&answer.text).into_owned())
}

fn damaged(stand_in: &StandIn<'_>, answer: &Output) -> GitError {
    GitError::Damaged {
        path: stand_in.data().to_path_buf(),
        why: failure(answer).to_string(),
    }
}

fn damaged_file(data: &Path, path: &Path, why: String) -> GitError {
    let path = data.join(path);
    GitError::Damaged { path, why }
}

/// Fails if anything in these folders can't be read, or what else Git needs for names.
fn check_files(data: &Path, starts: &[&str]) -> Result<Place, GitError> {
    let damaged = |path: &Path, why: String| damaged_file(data, path, why);
    let failed = |path: &Path, error: &io::Error| damaged(path, error.kind().to_string());
    let place = Place::open(data).map_err(|error| failed(Path::new(""), &error))?;
    let mut files = vec![PathBuf::from("HEAD")];
    let packed = Path::new("packed-refs");
    files.extend(place.has(packed).then(|| packed.to_path_buf()));
    for start in starts.iter().map(Path::new) {
        let inside = match place.below(start) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            inside => inside.map_err(|error| failed(start, &error))?,
        };
        let unseen = inside.walk_folders(&mut |path, entries| {
            let of_files = entries.iter().filter(|(_, kind)| !kind.is_dir());
            files.extend(of_files.map(|(name, _)| start.join(path).join(name)));
            true
        });
        let unseen = unseen.map_err(|error| failed(start, &error))?;
        if let Some(folder) = unseen.closed.first() {
            let denied = io::ErrorKind::PermissionDenied.into();
            return Err(failed(&start.join(folder), &denied));
        }
        if let Some(folder) = unseen.too_deep.first() {
            return Err(damaged(&start.join(folder), "it is too deep".to_string()));
        }
    }
    for path in files {
        let file = place.file(&path).map_err(|error| failed(&path, &error))?;
        let facts = file.metadata().map_err(|error| failed(&path, &error))?;
        if !facts.is_file() {
            return Err(damaged(&path, "it is no file".to_string()));
        }
        if path.starts_with("logs") && !is_list(file).map_err(|error| failed(&path, &error))? {
            return Err(damaged(&path, "a line in it has no commits".to_string()));
        }
    }
    Ok(place)
}

/// Returns which of [`PUT_AWAY`] are there, with their commits.
fn put_away_in(data: &Path, place: &Place) -> Result<Vec<(&'static str, Commit)>, GitError> {
    let damaged = |path: &Path, why: String| damaged_file(data, path, why);
    let failed = |path: &Path, error: &io::Error| damaged(path, error.kind().to_string());
    let mut put_away = Vec::new();
    for name in PUT_AWAY {
        let path = Path::new(name);
        if !place.has(path) {
            continue;
        }
        let text = place.start_of(path, LONGEST_ID);
        let text = text.map_err(|error| failed(path, &error))?;
        let commit = Commit::parse(String::from_utf8_lossy(&text).trim_end());
        let commit = commit.ok_or_else(|| damaged(path, "it names no commit".to_string()))?;
        put_away.push((name, commit));
    }
    Ok(put_away)
}

/// Whether Git reads every line of such a list, and none is far too long.
fn is_list(file: impl Read) -> io::Result<bool> {
    let mut text = BufReader::new(file);
    let mut line = Vec::new();
    loop {
        line.clear();
        let mut start = text.by_ref().take(LONGEST_FACTS);
        if start.read_until(b'\n', &mut line)? == 0 {
            return Ok(true);
        }
        if !has_facts(&line) || !(line.ends_with(b"\n") || has_end(&mut text)?) {
            return Ok(false);
        }
    }
}

/// Goes to the end of the line. Git leaves out one that was cut off.
fn has_end(text: &mut impl BufRead) -> io::Result<bool> {
    let mut rest = 0;
    while rest <= LONGEST_REST {
        let part = text.fill_buf()?;
        if part.is_empty() {
            return Ok(false);
        }
        let end = part.iter().position(|byte| *byte == b'\n');
        let length = end.map_or(part.len(), |end| end + 1);
        text.consume(length);
        if end.is_some() {
            return Ok(true);
        }
        rest += length;
    }
    Ok(false)
}

/// `<old ID> <new ID> <name> <<address>> <seconds> <zone>`, as Git wants it.
fn has_facts(line: &[u8]) -> bool {
    let line = String::from_utf8_lossy(line);
    let mut parts = line.splitn(3, ' ');
    let has_ids = [parts.next(), parts.next()]
        .into_iter()
        .all(|id| id.and_then(Commit::parse).is_some());
    let time = parts.next().and_then(|rest| rest.split_once('>'));
    let time = time.and_then(|(_, time)| time.strip_prefix(' ')?.split_once(' '));
    has_ids
        && time.is_some_and(|(seconds, zone)| {
            let is_time = seconds.parse::<u64>().is_ok_and(|seconds| seconds > 0);
            let digits = zone.strip_prefix(['+', '-']).and_then(|zone| zone.get(..4));
            is_time && digits.is_some_and(|zone| zone.bytes().all(|byte| byte.is_ascii_digit()))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without the limit, this one would never end.
    #[test]
    fn a_line_without_an_end_is_not_read_forever() {
        let id = "1".repeat(40);
        let start = format!("{id} {id} A <a@example.com> 1798431971 +0100\tcommit: ");
        let endless = start.as_bytes().chain(io::repeat(0));
        assert!(!is_list(endless).expect("read"));
    }

    #[test]
    fn only_lines_that_git_reads_count() {
        let id = "1".repeat(40);
        let good = format!("{id} {id} A B <a@example.com> 1798431971 +0100\tcommit: a\n");
        let long = good.replace('\n', &"x".repeat(9000)) + "\n";
        let bare = good.replace("\tcommit: a", "");
        for list in [String::new(), good.repeat(3), long.repeat(2), bare] {
            assert!(is_list(list.as_bytes()).expect("read"), "{list}");
        }
        let bad = [
            "\0".repeat(300),
            "\n".to_string(),
            good.replacen('1', "x", 1),
            good.replace(&format!(" {id} A"), " A"),
            good.replace('>', ""),
            good.replace("1798431971", "0"),
            good.replace("+0100", "0100"),
            good.replace("+0100", "+01"),
            good.trim_end().to_string(),
            long.trim_end().to_string(),
        ];
        for line in bad {
            let list = good.clone() + &line;
            assert!(!is_list(list.as_bytes()).expect("read"), "{list}");
        }
    }
}
