//! Shells of the user near the work folders of agents.

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;

use uuid::Uuid;

use super::stage::*;
use crate::domain::Shell;
use crate::git::variables_for_shell;
use crate::terminal::Colors;

const BESIDE: &str = "An agent works in this folder.";

/// Whether Git in a shell that starts there is told to be careful.
async fn shell_in(stage: &Stage, folder: &Path) -> bool {
    variables_in(stage, folder).await.contains("core.fsmonitor")
}

/// What a shell that starts there gets.
async fn variables_in(stage: &Stage, folder: &Path) -> String {
    fs::create_dir_all(folder).expect("folder");
    let shell = stage.dir.path().join("shell");
    fs::write(&shell, "#!/bin/sh\nenv > seen\n").expect("write");
    fs::set_permissions(&shell, fs::Permissions::from_mode(0o755)).expect("chmod");
    let env = vec![
        ("SHELL".into(), shell.display().to_string()),
        ("PATH".into(), "/usr/bin:/bin".into()),
    ];
    let started = stage
        .engine
        .start_shell_with(env, folder.into(), SIZE, Colors::default());
    let id = started.await.expect("starts");
    stage
        .until(|now| {
            let mut shells = now.shells.iter();
            shells.any(|x| x.id == id && x.state.is_over())
        })
        .await;
    let seen = fs::read_to_string(folder.join("seen")).expect("should tell");
    assert!(seen.contains("PATH="), "{seen}");
    seen
}

/// No session tells of an agent there: only the last ones are kept.
#[tokio::test]
async fn a_shell_in_an_old_agents_folder_is_still_careful() {
    let stage = Stage::new().await;
    let work = stage.dir.path().join("work");
    let around = stage.dir.path().join("around");

    assert!(!shell_in(&stage, stage.dir.path()).await, "none was made");
    assert!(shell_in(&stage, &work.join("shop/pay/feat")).await);
    assert!(shell_in(&stage, &work).await);
    assert!(shell_in(&stage, stage.dir.path()).await, "it is around it");
    assert!(!shell_in(&stage, &around).await);
}

/// Whoever opened a shell first wants to know it as well.
#[tokio::test]
async fn the_warning_is_there_exactly_as_long_as_the_agent() {
    let stage = Stage::new().await;
    let folder = stage.fake.folder.clone();
    let open = async |folder: &Path| {
        fs::create_dir_all(folder).expect("folder");
        let env = vec![("SHELL".into(), "/bin/sh".into())];
        let colors = Colors::default();
        let shell = stage
            .engine
            .start_shell_with(env, folder.into(), SIZE, colors);
        shell.await.expect("starts")
    };
    let is_warned = |id: Uuid| {
        let now = stage.snapshot();
        let shell = now.shells.iter().find(|x| x.id == id).expect("a shell");
        shell.notes.iter().any(|note| note.starts_with(BESIDE))
    };
    let early = open(&folder).await;
    assert!(!is_warned(early));

    let session = stage.start().await;
    let late = open(&folder.join("src")).await;
    let other = open(&stage.dir.path().join("api")).await;
    assert!(is_warned(early) && is_warned(late) && !is_warned(other));

    // Nothing can be done in it any more.
    stage.engine.terminals().stop(late).expect("runs");
    let is_over = |x: &Shell| x.id == late && x.state.is_over();
    stage.until(|now| now.shells.iter().any(is_over)).await;
    assert!(is_warned(early) && !is_warned(late));

    stage.engine.terminals().stop(session).expect("runs");
    stage.until_put_away(session).await;
    assert!(!is_warned(early) && !is_warned(late));
}

#[tokio::test]
async fn a_place_of_work_folders_that_can_not_be_read_counts_as_full() {
    let stage = Stage::new().await;
    fs::write(stage.dir.path().join("work"), "no folder").expect("write");
    assert!(shell_in(&stage, stage.dir.path()).await);
}

#[tokio::test]
async fn a_shell_in_a_work_folder_has_the_name_and_port_of_the_story() {
    let stage = Stage::new().await;
    let folder = stage.dir.path().join("work/shop/pay/feat~PAY-142");
    fs::create_dir_all(folder.join(".git")).expect("create");
    let own = variables_for_shell(&stage.dir.path().join("work"), &folder).await;
    assert_eq!(own.lacks, None);
    let own = own.variables;
    assert_eq!(own.len(), 2);

    for inside in [folder.clone(), folder.join("src")] {
        let seen = variables_in(&stage, &inside).await;
        for (name, value) in &own {
            assert!(seen.contains(&format!("{name}={value}\n")), "{seen}");
        }
    }
    let seen = variables_in(&stage, &stage.dir.path().join("elsewhere")).await;
    assert!(!seen.contains("CRUISECTL_"), "{seen}");

    // Without its port, a shell is still of use, and never takes the name of nobody.
    assert_eq!(notes_of(&stage), [""; 0]);
    let file = folder.join(".git/cruisectl-port");
    fs::remove_file(&file).expect("remove");
    fs::create_dir(&file).expect("create");
    let seen = variables_in(&stage, &folder).await;
    let (name, value) = &own[0];
    assert!(seen.contains(&format!("{name}={value}\n")), "{seen}");
    assert!(!seen.contains("CRUISECTL_PORT"), "{seen}");
    let port = format!(
        "This shell lacks $CRUISECTL_PORT: Could not use {}: ",
        file.display()
    );
    let end = ". Once that is solved, open a new shell.";
    let notes = notes_of(&stage);
    assert_eq!(notes.len(), 1);
    assert!(notes[0].starts_with(&port), "{notes:?}");
    assert!(notes[0].ends_with(end), "{notes:?}");

    // Nobody can say whether this one is a work folder.
    let unclear = folder.with_file_name("unclear");
    fs::create_dir(&unclear).expect("create");
    symlink(".git", unclear.join(".git")).expect("a link to itself");
    let seen = variables_in(&stage, &unclear).await;
    assert!(!seen.contains("CRUISECTL_"), "{seen}");
    let both = "This shell lacks $CRUISECTL_STORY and $CRUISECTL_PORT: Could not use ";
    let notes = notes_of(&stage);
    let note = notes.iter().find(|note| note.starts_with(both));
    assert!(note.is_some_and(|note| note.ends_with(end)), "{notes:?}");
}

/// Of all shells, also those that are over.
fn notes_of(stage: &Stage) -> Vec<String> {
    let shells = stage.snapshot().shells.clone();
    shells
        .iter()
        .flat_map(|shell| shell.notes.clone())
        .collect()
}
