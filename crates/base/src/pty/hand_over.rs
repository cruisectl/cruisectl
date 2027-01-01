//! Hands open files to another program of ours through a socket.

use std::io::{self, IoSlice, IoSliceMut};
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};

use rustix::io::{FdFlags, fcntl_setfd};
use rustix::net::{
    RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendAncillaryBuffer,
    SendAncillaryMessage, SendFlags, recvmsg, sendmsg,
};

/// One for the proxy, one for a port of this computer, and one for a local model.
const MOST_FILES: usize = 3;
/// No program that starts meanwhile may inherit the files. macOS can't do that in one step.
#[cfg(target_os = "linux")]
const PRIVATE: RecvFlags = RecvFlags::CMSG_CLOEXEC;
#[cfg(not(target_os = "linux"))]
const PRIVATE: RecvFlags = RecvFlags::empty();

/// Sends this byte, with files or without any.
pub(super) fn send(way: &impl AsFd, byte: u8, files: &[BorrowedFd]) -> io::Result<()> {
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(MOST_FILES))];
    let mut control = SendAncillaryBuffer::new(&mut space);
    if !files.is_empty() && !control.push(SendAncillaryMessage::ScmRights(files)) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    sendmsg(
        way,
        &[IoSlice::new(&[byte])],
        &mut control,
        SendFlags::empty(),
    )?;
    Ok(())
}

/// One byte with what came along. `None` if the other end is closed.
pub(super) fn receive(way: &impl AsFd, flags: RecvFlags) -> io::Result<Option<(u8, Vec<OwnedFd>)>> {
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(MOST_FILES))];
    let mut control = RecvAncillaryBuffer::new(&mut space);
    let mut byte = [0];
    let all = &mut [IoSliceMut::new(&mut byte)];
    let count = recvmsg(way, all, &mut control, PRIVATE | flags)?.bytes;
    let files = control.drain().filter_map(|message| match message {
        RecvAncillaryMessage::ScmRights(files) => Some(files),
        _ => None,
    });
    let files: Vec<OwnedFd> = files.flatten().collect();
    for file in &files {
        fcntl_setfd(file, FdFlags::CLOEXEC)?;
    }
    Ok((count > 0).then_some((byte[0], files)))
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::os::unix::net::UnixStream;

    use rustix::io::fcntl_getfd;

    use super::*;

    #[test]
    fn no_other_program_inherits_the_files() {
        let (ours, theirs) = UnixStream::pair().expect("a pair");
        let files = [(); 2].map(|()| File::open("/dev/null").expect("open"));
        let files = files.each_ref().map(AsFd::as_fd);
        send(&theirs, b'a', &files).expect("should send");
        let arrived = receive(&ours, RecvFlags::DONTWAIT).expect("should arrive");
        let (byte, files) = arrived.expect("it is open");
        assert_eq!((byte, files.len()), (b'a', 2));
        for file in files {
            let flags = fcntl_getfd(&file).expect("it is open");
            assert!(flags.contains(FdFlags::CLOEXEC));
        }
    }

    #[test]
    fn a_closed_end_is_told_from_a_byte() {
        let (ours, theirs) = UnixStream::pair().expect("a pair");
        send(&theirs, 0, &[]).expect("should send");
        drop(theirs);
        let arrive = || receive(&ours, RecvFlags::empty()).expect("should be told");
        assert!(matches!(arrive(), Some((0, files)) if files.is_empty()));
        assert!(arrive().is_none());
    }
}
