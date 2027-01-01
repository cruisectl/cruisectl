//! Who is at the other end of a connection.

use std::io;

use tokio::net::UnixStream;

/// Whether the other side is a process of this user. The folder keeps others
/// out already; this is the second lock.
pub fn is_mine(stream: &UnixStream) -> bool {
    let peer = stream.peer_cred().map(|peer| peer.uid());
    is_user(peer, rustix::process::getuid().as_raw())
}

fn is_user(peer: io::Result<u32>, user: u32) -> bool {
    peer.is_ok_and(|peer| peer == user)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_same_user_may_connect() {
        let unknown = Err(io::Error::from(io::ErrorKind::Unsupported));

        assert!(is_user(Ok(501), 501));
        assert!(!is_user(Ok(502), 501));
        assert!(!is_user(unknown, 501));
    }
}
