//! What macOS tells about processes.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use libproc::bsd_info::BSDInfo;
use libproc::file_info::{ListFDs, PIDFDInfo, PIDFDInfoFlavor, ProcFDInfo, ProcFDType, pidfdinfo};
use libproc::proc_pid::{kproc_info_raw, listpidinfo, pidinfo};
use libproc::processes::{ProcFilter, pids_by_type};
use rustix::process::{Pid, getsid};

use super::Process;

/// `SZOMB` of the system: it has ended and only waits to be asked about.
const ENDED: i8 = 5;
/// Files that a process may open while we ask how many it has.
const SPARE: usize = 16;

/// `None` for one that has ended.
pub(super) fn read(id: i32) -> Option<Process> {
    let one = kproc_info_raw(id).ok()?;
    let start = one.kp_proc.p_un;
    let seconds = u64::try_from(start.tv_sec).ok()?;
    let rest = u64::try_from(start.tv_usec).ok()?;
    let session = getsid(Pid::from_raw(id)).ok()?;
    (one.kp_proc.p_stat != ENDED).then_some(Process {
        id,
        parent: one.kp_eproc.e_ppid,
        session: session.as_raw_nonzero().get(),
        start: seconds.checked_mul(1_000_000)?.checked_add(rest)?,
    })
}

pub(super) fn ids() -> Vec<i32> {
    let ids = pids_by_type(ProcFilter::All).unwrap_or_default();
    let ids = ids.into_iter().filter_map(|id| i32::try_from(id).ok());
    // Asked about 0, the system would answer for this program.
    ids.filter(|id| *id > 0).collect()
}

/// macOS keeps the variables of its own programs secret, such as those of its shells.
/// An answer for some of them only would look like one for all.
pub(super) fn has_variable(_id: i32, _wanted: &[u8]) -> bool {
    false
}

pub(super) fn name(id: i32) -> Option<Vec<u8>> {
    let name = kproc_info_raw(id).ok()?.kp_proc.p_comm;
    let name = name.iter().map(|byte| byte.cast_unsigned());
    Some(name.take_while(|byte| *byte != 0).collect())
}

/// See `Process::is_detached`. `nohup` of macOS leaves the input at the terminal, so
/// that one doesn't count.
pub(super) fn is_detached(id: i32, terminal: &Path) -> bool {
    let Ok(one) = kproc_info_raw(id) else {
        return false;
    };
    // Each signal has a bit, and the one for a closed terminal is the first.
    if one.kp_proc.p_sigignore & 1 == 0 {
        return false;
    }
    let Some(files) = files(id) else {
        return false;
    };
    let mut others = files.iter().filter(|file| file.proc_fd != 0);
    !others.any(|file| may_be(id, file, terminal))
}

fn files(id: i32) -> Option<Vec<ProcFDInfo>> {
    let count = pidinfo::<BSDInfo>(id, 0).ok()?.pbi_nfiles;
    let count = usize::try_from(count).ok()?;
    listpidinfo::<ListFDs>(id, count + SPARE).ok()
}

/// A terminal that was closed may have lost its path, so one without a path counts.
fn may_be(id: i32, file: &ProcFDInfo, terminal: &Path) -> bool {
    let is_file = matches!(file.proc_fdtype.into(), ProcFDType::VNode);
    let place = || pidfdinfo::<OpenFile>(id, file.proc_fd);
    is_file && place().map_or(true, |place| place.is_unknown_or(terminal))
}

/// `struct vnode_fdinfowithpath` of the system, which `libproc` doesn't have.
#[repr(C)]
struct OpenFile {
    about: [u64; 22],
    path: [u8; 1024],
}

impl Default for OpenFile {
    fn default() -> Self {
        Self {
            about: [0; 22],
            path: [0; 1024],
        }
    }
}

impl PIDFDInfo for OpenFile {
    fn flavor() -> PIDFDInfoFlavor {
        PIDFDInfoFlavor::VNodePathInfo
    }
}

impl OpenFile {
    fn is_unknown_or(&self, path: &Path) -> bool {
        let own = self.path.split(|byte| *byte == 0).next();
        let own = Path::new(OsStr::from_bytes(own.unwrap_or_default()));
        own.as_os_str().is_empty() || own == path
    }
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::os::fd::AsRawFd;

    use rustix::process::getpid;

    use super::*;

    /// Its shape is written down here by hand, so the system has to agree.
    #[test]
    fn the_path_of_an_open_file_is_found() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().canonicalize().expect("a path").join("file");
        let file = File::create(&path).expect("a file");
        let own = getpid().as_raw_nonzero().get();

        let files = files(own).expect("should list them");
        let is_ours = |one: &&ProcFDInfo| one.proc_fd == file.as_raw_fd();
        let ours = files.iter().find(is_ours).expect("it is open");

        assert!(may_be(own, ours, &path));
        assert!(!may_be(own, ours, Path::new("/dev/ttys001")));
    }
}
