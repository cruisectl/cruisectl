//! What macOS tells about processes.

use std::ffi::OsStr;
use std::io::{self, ErrorKind};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use libproc::bsd_info::BSDInfo;
use libproc::file_info::{ListFDs, PIDFDInfo, PIDFDInfoFlavor, ProcFDInfo, ProcFDType, pidfdinfo};
use libproc::pid_rusage::{RUsageInfoV0, pidrusage};
use libproc::proc_pid::{PIDInfo, PidInfoFlavor, kproc_info_raw, listpidinfo, pidinfo};
use libproc::processes::{ProcFilter, pids_by_type};
use rustix::process::{Pid, getpid, getsid};

use super::Process;

/// `SZOMB` of the system: it has ended and only waits to be asked about.
const ENDED: i8 = 5;
/// Files that a process may open while we ask how many it has.
const SPARE: usize = 16;

/// In bytes, as the system shows it to the user. What it has compressed or moved to the disk
/// counts too. What a program has copied but not touched since can be missing.
pub fn memory_of(id: Pid) -> Option<u64> {
    let used = pidrusage::<RUsageInfoV0>(id.as_raw_nonzero().get()).ok()?;
    Some(used.ri_phys_footprint)
}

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
    all().unwrap_or_default()
}

/// The numbers of all programs. They must hold the one of this program, else the system hasn't
/// told all.
pub fn all() -> io::Result<Vec<i32>> {
    let ids = pids_by_type(ProcFilter::All)?;
    let ids = ids.into_iter().filter_map(|id| i32::try_from(id).ok());
    // Asked about 0, the system would answer for this program.
    let ids: Vec<_> = ids.filter(|id| *id > 0).collect();
    if ids.contains(&getpid().as_raw_nonzero().get()) {
        Ok(ids)
    } else {
        Err(io::Error::other(
            "the system doesn't tell which programs run",
        ))
    }
}

/// Like `read`, but it also works in a sandbox, and tells if the system refuses it. `None` for
/// one that has ended.
pub fn look_at(id: i32) -> io::Result<Option<Process>> {
    let one = match pidinfo::<BSDInfo>(id, 0) {
        Ok(one) => one,
        // The library has no other way to say that.
        Err(why) if why.contains("errno = 1,") => return Err(ErrorKind::PermissionDenied.into()),
        Err(_) => return Ok(None),
    };
    let session = getsid(Pid::from_raw(id)).map_or(0, |id| id.as_raw_nonzero().get());
    let micros = one.pbi_start_tvsec.saturating_mul(1_000_000);
    Ok(Some(Process {
        id,
        parent: one.pbi_ppid.cast_signed(),
        session,
        start: micros.saturating_add(one.pbi_start_tvusec),
    }))
}

/// The programs of this user that work in this folder, which has to be without links. Those of
/// others can't be looked at.
pub fn programs_in(folder: &Path) -> io::Result<Vec<i32>> {
    let is_there = |id: &i32| {
        let places = pidinfo::<Places>(*id, 0);
        places.is_ok_and(|places| path_in(&places.own.path).starts_with(folder))
    };
    Ok(all()?.into_iter().filter(is_there).collect())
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

/// A path of the system ends with a zero.
fn path_in(bytes: &[u8]) -> &Path {
    let path = bytes.split(|byte| *byte == 0).next();
    Path::new(OsStr::from_bytes(path.unwrap_or_default()))
}

/// `struct proc_vnodepathinfo` of the system, which `libproc` doesn't have.
#[repr(C)]
struct Places {
    own: Place,
    _root: Place,
}

/// `struct vnode_info_path` of the system.
#[repr(C)]
struct Place {
    about: [u64; 19],
    path: [u8; 1024],
}

impl PIDInfo for Places {
    fn flavor() -> PidInfoFlavor {
        PidInfoFlavor::VNodePathInfo
    }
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
        let own = path_in(&self.path);
        own.as_os_str().is_empty() || own == path
    }
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::os::fd::AsRawFd;

    use rustix::process::getpid;

    use super::*;

    /// The shape of this answer is written down here by hand too.
    #[test]
    fn the_folder_of_a_program_is_found() {
        let own = std::env::current_dir().expect("a folder");
        let own = own.canonicalize().expect("a path");
        let programs = programs_in(&own).expect("should list them");
        assert!(programs.contains(&getpid().as_raw_nonzero().get()));
    }

    #[test]
    fn the_memory_of_a_program_is_found() {
        let much = std::hint::black_box(vec![1_u8; 50 << 20]);
        let used = memory_of(getpid()).expect("should be told");
        assert!(used > 50 << 20 && used < 1 << 40, "{used}, {}", much.len());
    }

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
