//! An older version after an update, with the command that it shows.

use std::fs;

use cruisectl::paths::Profile;
use cruisectl::store::Store;
use rusqlite::Connection;

use super::world::*;

#[tokio::test]
async fn the_command_that_an_older_version_shows_lets_it_start_again() {
    let world = World::new(&Profile::default());
    world.paths.create_dirs().expect("folders");
    let database = &world.paths.database;
    drop(Store::open(database).expect("a database"));
    let copy = format!("{}.before-v999", database.display());
    fs::copy(database, copy).expect("copy");
    let newer = Connection::open(database).expect("open");
    newer
        .pragma_update(None, "user_version", 999)
        .expect("as after an update");
    drop(newer);

    let error = world.try_connect().await.expect_err("too new").to_string();

    let command = error
        .lines()
        .find(|line| line.trim().starts_with("test -e "));
    let command = command.unwrap_or_else(|| panic!("no command: {error}"));
    let status = std::process::Command::new("sh")
        .args(["-c", command])
        .status();
    assert!(status.expect("a shell").success(), "{command}");
    world.connect().await;
}
