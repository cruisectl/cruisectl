//! What the sandbox needs of a program whose tests start a real one.

use crate::pty::played_helper;

#[test]
#[ignore = "only for the sandbox"]
fn plays_the_network_helper() {
    played_helper::play_network();
}

#[test]
#[ignore = "only for the sandbox"]
fn plays_the_sockets_helper() {
    played_helper::play_sockets();
}

#[test]
#[ignore = "only for the sandbox"]
fn plays_the_holder() {
    played_helper::play_holder();
}
