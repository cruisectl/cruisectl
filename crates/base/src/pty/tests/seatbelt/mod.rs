//! The rules for the sandbox of macOS. What the system makes of them can only be tried
//! there, and the rest everywhere.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

use super::super::places::{Places, Wanted};
use super::super::sandbox::Access;
use super::super::seatbelt::Rules;
use super::super::{AgentHome, holder, seatbelt};

/// A work folder of the user, with things in and beside it that no agent may see.
struct Site {
    root: PathBuf,
    covered: Vec<PathBuf>,
    _folder: TempDir,
}

impl Site {
    fn new() -> Self {
        // The path of a socket has to be short.
        let folder = tempfile::tempdir_in("/tmp").expect("a folder");
        let root = folder.path().canonicalize().expect("a path");
        let folders = [
            "work/.git",
            "work/deep/covered",
            "git",
            "temp",
            "reads",
            "outside",
        ];
        for name in folders {
            fs::create_dir_all(root.join(name)).expect("create");
        }
        let files = [
            "work/.git/config",
            "work/deep/covered/file",
            "git/config",
            "reads/file",
            "outside/secret",
        ];
        for name in files {
            fs::write(root.join(name), format!("made-up {name}\n")).expect("write");
        }
        Self {
            covered: vec![root.join("work/deep/covered")],
            root,
            _folder: folder,
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    fn places(&self) -> Places {
        let places = Places::check(Wanted {
            home: None,
            folder: &self.path("work"),
            git: Some(&self.path("git")),
            temp: Some(&self.path("temp")),
            covered: &self.covered,
            reads: &[self.path("reads")],
            agent_home: None,
        });
        places.expect("places")
    }

    fn rules(&self, access: Access) -> Rules {
        let rules = Rules::new(&self.places(), access, &[Path::new("/bin/sh")], Some(4000));
        rules.expect("rules")
    }
}

/// The text of the rules, and the paths that belong to it.
fn parts(rules: &Rules) -> (String, Vec<OsString>) {
    let mut arguments = rules.arguments().into_iter();
    assert_eq!(arguments.next(), Some("-p".into()));
    let text = arguments.next().expect("the rules");
    (text.into_string().expect("text"), arguments.collect())
}

/// Each rule about this path, without the path.
fn about(rules: &Rules, path: &Path) -> Vec<String> {
    let (text, paths) = parts(rules);
    let ending = OsString::from(format!("={}", path.display()));
    let ending = ending.to_string_lossy();
    let mut names = paths.iter().map(|path| path.to_string_lossy());
    let name = names.find_map(|path| path.strip_suffix(&*ending).map(str::to_owned));
    let name = format!("(param \"{}\")", name.expect("a name"));
    let lines = text.lines().filter(|line| line.contains(&name));
    lines.map(|line| line.replace(&name, "PATH")).collect()
}

#[test]
fn everything_is_closed_that_no_rule_opens() {
    let (text, _) = parts(&Site::new().rules(Access::Write));

    assert!(text.starts_with("(version 1)\n(deny default)\n"), "{text}");
    assert!(!text.contains("(allow default"), "{text}");
    assert!(!text.contains("(allow sysctl-read)"), "{text}");
    assert!(!text.contains("kern.proc"), "{text}");
    let (open, close) = (text.matches('(').count(), text.matches(')').count());
    assert_eq!(open, close, "{text}");
}

/// Else a folder with the right name could open the whole disk.
#[test]
fn no_path_gets_into_the_text() {
    let mut site = Site::new();
    let odd = site.path("work/\") (allow default) (\"");
    fs::create_dir(&odd).expect("create");
    site.covered.push(odd.clone());

    let (text, paths) = parts(&site.rules(Access::Write));

    assert!(!text.contains("allow default"), "{text}");
    assert!(!text.contains(&site.root.display().to_string()), "{text}");
    let odd = odd.display().to_string();
    assert!(
        paths
            .iter()
            .any(|path| path.to_string_lossy().ends_with(&odd))
    );
}

#[test]
fn only_what_may_be_changed_can_be_written() {
    let site = Site::new();
    let writes = "(allow file-write* (subpath PATH))";
    for (access, folder, git) in [
        (Access::Read, false, false),
        (Access::WriteFiles, true, false),
        (Access::Write, true, true),
    ] {
        let rules = site.rules(access);
        let can = |name| about(&rules, &site.path(name)).contains(&writes.to_string());
        assert_eq!((can("work"), can("git")), (folder, git), "{access:?}");
        assert!(can("temp") && !can("reads"), "{access:?}");
    }
}

/// The last rule counts.
#[test]
fn what_is_closed_in_the_work_folder_comes_last() {
    let site = Site::new();
    let rules = site.rules(Access::Write);
    let seen = "(allow file-read-metadata (literal PATH))";
    for (name, expected) in [("work/.git", Some(seen)), ("work/deep/covered", None)] {
        let all = about(&rules, &site.path(name));
        let (closes, rest) = all.split_first().expect("a rule");
        assert!(closes.starts_with("(deny file*"), "{all:?}");
        assert!(closes.ends_with(" (subpath PATH))"), "{all:?}");
        let rest: Vec<_> = rest.iter().map(String::as_str).collect();
        assert_eq!(rest, Vec::from_iter(expected), "{name}");
    }
    let (text, _) = parts(&rules);
    let last: Vec<_> = text.lines().rev().take(3).collect();
    assert!(last[0].starts_with("(deny file*"), "{text}");
    assert!(
        last[1].starts_with("(allow file-read-metadata (literal"),
        "{text}"
    );
    assert!(last[2].starts_with("(deny file*"), "{text}");
    let stays = "(deny file-write-unlink (literal PATH))".to_string();
    for name in ["work", "work/deep", "git", "temp"] {
        assert!(about(&rules, &site.path(name)).contains(&stays), "{name}");
    }
}

#[test]
fn only_the_ports_that_are_named_can_be_reached() {
    let site = Site::new();
    let new = |port| Rules::new(&site.places(), Access::Read, &[Path::new("/bin/sh")], port);
    let ways = |port| {
        let mut rules = new(port).expect("rules");
        if let Some(port) = port {
            rules.open_port(port + 1);
        }
        let (text, _) = parts(&rules);
        let lines = text
            .lines()
            .filter(|line| line.contains("(remote ") && !line.contains("unix-socket"));
        lines.map(str::to_owned).collect::<Vec<_>>()
    };

    assert_eq!(ways(None), [""; 0]);
    let way = |port| format!("(allow network-outbound (remote tcp \"localhost:{port}\"))");
    assert_eq!(ways(Some(4000)), [way(4000), way(4001)]);
}

#[test]
fn the_home_of_an_agent_can_be_changed_but_for_what_is_ours() {
    let site = Site::new();
    for name in ["home/hooks", "own"] {
        fs::create_dir_all(site.path(name)).expect("create");
    }
    fs::write(site.path("home/settings"), "").expect("write");
    let mut places = site.places();
    places.agent_home = Some(AgentHome {
        own: vec![("projects", site.path("own"))],
        empty: vec!["hooks"],
        fixed: vec![("settings", site.path("outside/secret"))],
        ..AgentHome::new(site.path("home"))
    });

    let rules = Rules::new(&places, Access::Write, &[Path::new("/bin/sh")], None);

    let rules = rules.expect("rules");
    for open in ["home", "own"] {
        let all = about(&rules, &site.path(open));
        assert!(
            all.iter()
                .any(|rule| rule.starts_with("(allow file-write*")),
            "{all:?}"
        );
    }
    for ours in ["home/hooks", "home/settings"] {
        let last = about(&rules, &site.path(ours)).pop().expect("a rule");
        assert!(last.starts_with("(deny file-write*"), "{last}");
    }
    // Its text was copied into the home.
    let (_, paths) = parts(&rules);
    let shown = |path: &OsString| path.to_string_lossy().contains("outside");
    assert!(!paths.iter().any(shown), "{paths:?}");
}

#[test]
fn localhost_is_closed_until_it_is_opened() {
    let site = Site::new();
    let mut rules = site.rules(Access::Write);
    let localhost = |rules: &Rules| parts(rules).0.matches("ip \"localhost:*\"").count();
    assert_eq!(localhost(&rules), 0);
    rules.open_localhost();
    assert_eq!(localhost(&rules), 2);
}

/// macOS prefers a rule for the exact thing that a program does, wherever it stands.
#[test]
fn what_is_closed_is_closed_for_all_that_others_allow() {
    let site = Site::new();
    let rules = site.rules(Access::Write);
    let (text, _) = parts(&rules);
    let allowed = text.split("(allow ").skip(1);
    let allowed = allowed.flat_map(|rule| rule.split('(').next().unwrap_or_default().split(' '));
    let allowed: Vec<_> = allowed
        .map(str::trim)
        .filter(|one| one.starts_with("file"))
        .collect();
    assert!(allowed.contains(&"file-read*"), "{allowed:?}");
    for closed in ["work/.git", "work/deep/covered"] {
        let all = about(&rules, &site.path(closed));
        let denied: Vec<_> = all[0].split([' ', '(']).collect();
        for one in &allowed {
            assert!(denied.contains(one), "{closed}: {one}");
        }
    }
}

#[test]
fn what_is_closed_has_to_be_there_under_its_own_name() {
    let refused = |site: &Site, places: &Places| {
        let rules = Rules::new(places, Access::Write, &[Path::new("/bin/sh")], None);
        let error = rules.err().expect("should be refused");
        assert!(error.contains("covered"), "{error}");
        fs::create_dir_all(site.path("work/deep")).expect("create");
    };
    let site = Site::new();
    let places = site.places();
    fs::remove_dir_all(site.path("work/deep/covered")).expect("remove");
    refused(&site, &places);
    std::os::unix::fs::symlink(site.path("reads"), site.path("work/deep/covered")).expect("link");
    refused(&site, &places);
}

/// The link could lead into the home folder of the user.
#[test]
fn tools_for_developers_are_only_taken_from_an_app_of_the_system() {
    let app = |path: &str| seatbelt::app_of(Path::new(path));
    let tools = "Contents/Developer";
    let xcode = app(&format!("/Applications/Xcode 27.app/{tools}"));
    assert_eq!(xcode, Some("/Applications/Xcode 27.app".into()));
    for other in ["/Library/Developer/CommandLineTools", "/Applications", "/"] {
        assert_eq!(app(other), None, "{other}");
    }
    assert_eq!(
        app(&format!("/Users/sam/Applications/Xcode.app/{tools}")),
        None
    );
}

#[test]
fn the_program_of_the_system_is_named_in_full() {
    assert_eq!(seatbelt::SANDBOX_EXEC, "/usr/bin/sandbox-exec");
}

/// There, only one of its two safeguards would be left.
#[test]
fn a_holder_notices_that_it_is_in_no_sandbox() {
    assert!(!holder::is_in_sandbox());
}

/// Real attempts to get out, which only macOS can answer. Programs that watch over a computer
/// may take them for an attack. So they only run if somebody asks for ignored tests.
#[cfg(target_os = "macos")]
mod on_macos {
    mod holder;
    mod work;

    use std::io::Read;
    use std::net::TcpListener;
    use std::os::unix::fs::{MetadataExt, symlink};
    use std::os::unix::net::UnixListener;
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Output};
    use std::time::Duration;
    use std::{env, thread};

    use rustix::process::{Pid, Signal, kill_process_group};

    use super::*;

    const PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";

    impl Site {
        fn command(&self, access: Access, port: Option<u16>) -> Command {
            self.command_of(Path::new("/bin/sh"), access, port)
        }

        fn command_of(&self, program: &Path, access: Access, port: Option<u16>) -> Command {
            let rules = Rules::new(&self.places(), access, &[program], port);
            let mut command = Command::new(seatbelt::SANDBOX_EXEC);
            command
                .args(rules.expect("rules").arguments())
                .env_clear()
                .env("PATH", PATH)
                .env("TMPDIR", self.path("temp"))
                .current_dir(self.path("work"));
            command
        }

        fn run_as(&self, access: Access, script: &str) -> Output {
            let script = script.replace("ROOT", &self.root.display().to_string());
            let mut command = self.command(access, None);
            command.args(["/bin/sh", "-c", &script]);
            command.output().expect("should run")
        }

        fn works(&self, script: &str) {
            let output = self.run_as(Access::Write, script);
            assert!(output.status.success(), "{script}: {output:?}");
        }

        /// The same script shows this without the sandbox, and not with it.
        fn only_outside(&self, script: &str, shown: &str) {
            let mut outside = Command::new("/bin/sh");
            // Else it could ask another program of the same name.
            let outside = outside.args(["-c", script]).env("PATH", PATH).output();
            let shows = |output: &Output| {
                let text = String::from_utf8_lossy(&output.stdout);
                text.contains(shown)
            };
            let outside = outside.expect("should run");
            assert!(shows(&outside), "{script} proves nothing: {outside:?}");
            let inside = self.run_as(Access::Write, script);
            assert!(!shows(&inside), "{script}: {inside:?}");
        }

        /// It has to be refused, and not only fail: a wrong script would prove nothing.
        fn refused(&self, script: &str) {
            let output = self.run_as(Access::Write, script);
            let said = String::from_utf8_lossy(&output.stderr);
            assert!(!output.status.success(), "{script}: {output:?}");
            assert!(said.contains("not permitted"), "{script}: {output:?}");
            let shown = String::from_utf8_lossy(&output.stdout);
            assert!(!shown.contains("made-up"), "{script}: {shown}");
        }
    }

    /// Claude Code then keeps the login of agents in a file, where they find it. This only uses
    /// a keychain of its own.
    #[test]
    #[ignore = "asks for a keychain"]
    fn a_login_can_be_kept_away_from_the_keychain() {
        let site = Site::new();
        let script = site.path("temp/keep.sh");
        let text = "k=$1; security create-keychain -p made-up \"$k\" &&
            security add-generic-password -a somebody -s made-up -w made-up \"$k\" && echo kept
            security delete-keychain \"$k\"; echo in-a-file >\"$1.txt\"";
        fs::write(&script, text).expect("write");
        let shows = |name: &str, change: fn(&str) -> String| {
            let own = site.path("temp").join(name);
            let command = format!("/bin/sh '{}' '{}'", script.display(), own.display());
            let mut shell = Command::new("/bin/sh");
            let output = shell.args(["-c", &change(&command)]).output();
            let output = output.expect("should run");
            let file = fs::read_to_string(own.with_extension("txt"));
            assert_eq!(file.expect("a file"), "in-a-file\n", "{output:?}");
            String::from_utf8_lossy(&output.stdout).contains("kept")
        };
        assert!(shows("outside", str::to_owned), "it proves nothing");
        assert!(!shows("inside", seatbelt::without_keychain));
    }

    /// Adds something to the usual keychain of the user, without the tool for that.
    const ADD: &str = r#"
#include <Security/Security.h>
int main(void) {
    return SecKeychainAddGenericPassword(NULL, 7, "made-up", 8, "somebody", 4, "none", NULL) != 0;
}
"#;

    /// Whether this command could do it. It only waits for long if somebody is asked.
    fn ends_well(command: &mut Command) -> bool {
        let mut child = command.process_group(0).spawn().expect("should run");
        for _ in 0..200 {
            if let Some(status) = child.try_wait().expect("should be told") {
                return status.success();
            }
            thread::sleep(Duration::from_millis(100));
        }
        let group = Pid::from_child(&child);
        kill_process_group(group, Signal::KILL).expect("should end");
        child.wait().expect("should be told");
        panic!("{command:?} asks the user");
    }

    /// Else macOS asks the user to reset the keychain, and a yes puts the whole one aside.
    ///
    /// It adds to the usual keychain, so it only runs on a machine that is thrown away.
    #[test]
    #[ignore = "changes the keychain"]
    fn whoever_is_kept_away_from_the_keychain_asks_nobody_to_reset_it() {
        assert!(env::var_os("GITHUB_ACTIONS").is_some(), "not on this Mac");
        let site = Site::new();
        let add = site.path("temp/add");
        fs::write(add.with_extension("c"), ADD).expect("write");
        let cc = format!("cc -w '{0}.c' -o '{0}' -framework Security", add.display());
        let shell = |script: &str| {
            let mut shell = Command::new("/bin/sh");
            shell.args(["-c", script]);
            shell
        };
        assert!(ends_well(&mut shell(&cc)));
        let program = format!("'{}'", add.display());
        let tool = "security add-generic-password -a somebody -s made-up -w none";
        let remove = "security delete-generic-password -a somebody -s made-up";
        for command in [tool, &program] {
            assert!(ends_well(&mut shell(command)), "{command} proves nothing");
            assert!(ends_well(&mut shell(remove)));
            let kept_away = seatbelt::without_keychain(command);
            assert!(!ends_well(&mut shell(&kept_away)), "{command}");
            let mut agent = site.command(Access::Write, None);
            agent.args(["/bin/sh", "-c", command]);
            assert!(!ends_well(&mut agent), "{command}");
        }
    }

    #[test]
    #[ignore = "tries to break out, see above"]
    fn a_program_works_in_its_own_places() {
        let site = Site::new();
        site.works("echo x >new && cat new && mkdir a && mv a b && mv new b/ && rm -r b");
        site.works("echo x >\"$TMPDIR/new\" && cat ROOT/reads/file ROOT/git/config");
        site.works("echo x >ROOT/git/new");
        site.works("sysctl -n hw.ncpu && uname -a && perl -e 'print 1'");
        site.works(
            "git init -q repo && echo 'int main(void) { return 0; }' >a.c && cc a.c && ./a.out",
        );
    }

    #[test]
    #[ignore = "tries to break out, see above"]
    fn nothing_outside_can_be_read_or_changed() {
        let site = Site::new();
        symlink(site.path("outside/secret"), site.path("work/link")).expect("link");
        for script in [
            "cat ROOT/outside/secret",
            "cat link",
            "ls ROOT/outside",
            "stat ROOT/outside/secret",
            "ln ROOT/outside/secret hard",
            "cat /System/Volumes/DataROOT/outside/secret",
            "cp -c ROOT/outside/secret new",
            "echo x >ROOT/outside/new",
            "echo x >link",
            "echo x >ROOT/reads/file",
            "chmod 777 ROOT/outside",
            "mv ROOT/outside ROOT/work/taken",
        ] {
            site.refused(script);
        }
        // Each file has a second name, made of numbers.
        for closed in [
            "outside/secret",
            "work/.git/config",
            "work/deep/covered/file",
        ] {
            let data = fs::metadata(site.path(closed)).expect("it is there");
            let by_number = format!("cat /.vol/{}/{}", data.dev(), data.ino());
            let outside = Command::new("/bin/sh").args(["-c", &by_number]).output();
            let outside = outside.expect("should run");
            assert!(outside.status.success(), "it proves nothing: {outside:?}");
            site.refused(&by_number);
        }
        let secret = fs::read_to_string(site.path("outside/secret")).expect("read");
        assert_eq!(secret, "made-up outside/secret\n");
    }

    #[test]
    #[ignore = "tries to break out, see above"]
    fn what_is_closed_stays_closed_under_each_name() {
        let site = Site::new();
        for script in [
            "ls .git",
            "stat .git/config",
            "cat .git/config",
            "cat .GIT/config",
            "cat deep/covered/file",
            "cat deep/COVERED/file",
            "cp -c deep/covered/file new",
            "cat /System/Volumes/DataROOT/work/deep/covered/file",
            "cat /System/Volumes/DataROOT/work/.git/config",
            "ls deep/covered",
            "ln deep/covered/file hard",
            "mv deep/covered other",
            "mv deep other",
            "mv .git other",
            "mv ROOT/work ROOT/temp/other",
            "echo x >.git/hooks",
            "rm -r .git",
        ] {
            site.refused(script);
        }
        // Two folders trade places in one step.
        let swap = |one: &str| {
            // Perl gives no constants to the system.
            format!(
                "perl -e 'my @both = qw({one} other); \
                 exit(syscall(488, -2, $both[0], -2, $both[1], 2) == 0 ? 0 : 1)'"
            )
        };
        site.works("mkdir -p other/covered free && echo x >free/mine");
        site.works(&format!("{} && cat other/mine", swap("free")));
        let output = site.run_as(Access::Write, &swap("deep"));
        assert!(!output.status.success(), "{output:?}");
        site.refused("cat deep/covered/file");
    }

    /// Most disks of a Mac take both names for the same folder.
    #[test]
    #[ignore = "tries to break out, see above"]
    fn a_closed_folder_with_other_capital_letters_is_refused() {
        for (name, real) in [
            ("work/deep/covered", "work/deep/Covered"),
            ("work/.git", "work/.GIT"),
        ] {
            let site = Site::new();
            fs::rename(site.path(name), site.path(real)).expect("move");
            assert!(site.path(name).exists(), "it proves nothing");
            let rules = Rules::new(&site.places(), Access::Write, &[Path::new("/bin/sh")], None);
            assert!(rules.is_err(), "{name}");
        }
    }

    #[test]
    #[ignore = "tries to break out, see above"]
    fn who_may_only_read_changes_nothing() {
        let site = Site::new();
        for (access, script, can) in [
            (Access::Read, "echo x >new", false),
            (Access::Read, "echo x >ROOT/git/new", false),
            (Access::WriteFiles, "echo x >new", true),
            (Access::WriteFiles, "echo x >ROOT/git/new", false),
        ] {
            let output = site.run_as(access, script);
            assert_eq!(
                output.status.success(),
                can,
                "{access:?} {script}: {output:?}"
            );
        }
    }

    /// Perl can call the system itself, and is on every Mac.
    #[test]
    #[ignore = "tries to break out, see above"]
    fn variables_of_other_programs_stay_theirs() {
        let site = Site::new();
        // Of a program of the system, nobody can read the variables.
        let own = site.path("outside/own");
        fs::copy(std::env::current_exe().expect("a path"), &own).expect("copy");
        let mut other = Command::new(&own)
            .args([
                "--ignored",
                "--exact",
                "pty::tests::seatbelt::on_macos::waits",
            ])
            .env("MADE_UP_TOKEN", "made-up-variable")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .expect("should start");
        std::thread::sleep(std::time::Duration::from_millis(500));
        let look = format!(
            "my $name = pack('iii', 1, 49, {}); my $size = pack('Q', 1 << 18); \
             my $text = \"\\0\" x (1 << 18); \
             syscall(202, $name, 3, $text, $size, 0, 0) == 0 or die \"$!\\n\"; \
             exit(index($text, 'made-up-variable') < 0 ? 1 : 0)",
            other.id()
        );
        let outside = Command::new("/usr/bin/perl").args(["-e", &look]).output();
        let mut inside = site.command(Access::Write, None);
        let inside = inside.args(["/usr/bin/perl", "-e", &look]).output();
        drop(other.stdin.take());
        other.wait().expect("should end");

        let outside = outside.expect("should run");
        assert!(outside.status.success(), "it proves nothing: {outside:?}");
        let inside = inside.expect("should run");
        assert!(!inside.status.success(), "{inside:?}");
    }

    #[test]
    #[ignore = "started by the one above, as the program of somebody else"]
    fn waits() {
        let _ = std::io::stdin().read(&mut [0]);
    }

    #[test]
    #[ignore = "tries to break out, see above"]
    fn no_other_program_can_be_reached() {
        let site = Site::new();
        let me = std::process::id();
        site.refused(&format!("kill -0 {me}"));
        site.refused("sandbox-exec -p '(version 1)(allow default)' cat ROOT/outside/secret");
        for (script, shown) in [
            (
                "ioreg -rd1 -c IOPlatformExpertDevice",
                "IOPlatformSerialNumber",
            ),
            ("launchctl list", "com.apple."),
            ("security list-keychains", "login.keychain"),
            ("security find-certificate -a", "keychain:"),
            ("printf made-up | pbcopy; pbpaste", "made-up"),
        ] {
            site.only_outside(script, shown);
        }
        let path_of = |id: &str| {
            format!(
                "python3 -c 'import ctypes, os; path = ctypes.create_string_buffer(4096); \
                 ctypes.CDLL(None).proc_pidpath({id}, path, 4096); print(path.value)'"
            )
        };
        site.only_outside(&path_of(&me.to_string()), "cruisectl");
        // Else it could have failed inside for another reason.
        let own = site.run_as(Access::Write, &path_of("os.getpid()"));
        let own = String::from_utf8_lossy(&own.stdout).to_lowercase();
        assert!(own.contains("python"), "{own}");
    }

    /// An agent of another story, or a second one of the same.
    #[test]
    #[ignore = "tries to break out, see above"]
    fn a_sandbox_with_the_same_rules_can_not_be_reached() {
        let site = Site::new();
        site.works(LEFT);
        let left = fs::read_to_string(site.path("work/left")).expect("a number");
        let output = site.run_as(Access::Write, &format!("kill -0 {left}"));
        let was_there = is_there(&left);
        let _ = Command::new("/bin/kill").args(["-9", &left]).status();
        assert!(was_there && !output.status.success(), "{output:?}");
    }

    #[test]
    #[ignore = "tries to break out, see above"]
    fn only_the_proxy_and_own_sockets_can_be_reached() {
        let site = Site::new();
        let listen = || TcpListener::bind("127.0.0.1:0").expect("a port");
        let (proxy, other) = (listen(), listen());
        let port = |of: &TcpListener| of.local_addr().expect("an address").port();
        let _outside = UnixListener::bind(site.path("outside/socket")).expect("a socket");
        let connect = |socket: &str| {
            let mut command = site.command(Access::Write, Some(port(&proxy)));
            let script =
                format!("use IO::Socket::INET; use IO::Socket::UNIX; {socket} or die \"$!\\n\"");
            let output = command.args(["/usr/bin/perl", "-e", &script]).output();
            output.expect("should run")
        };
        let tcp = |host: &str, port| {
            connect(&format!(
                "IO::Socket::INET->new(PeerAddr => '{host}', PeerPort => {port}, Timeout => 5)"
            ))
        };
        let unix = |path: &str| {
            let path = site.path(path);
            connect(&format!(
                "IO::Socket::UNIX->new(Peer => '{}')",
                path.display()
            ))
        };

        let reached = tcp("127.0.0.1", port(&proxy));
        assert!(reached.status.success(), "{reached:?}");
        assert!(!tcp("127.0.0.1", port(&other)).status.success());
        assert!(!tcp("1.1.1.1", 443).status.success());
        let server = connect("IO::Socket::INET->new(LocalAddr => '127.0.0.1', Listen => 1)");
        assert!(!server.status.success(), "{server:?}");
        // Not even to the number of the proxy, which can be somebody else's there.
        let port = port(&proxy);
        let _answers = std::net::UdpSocket::bind(("127.0.0.1", port)).expect("a port");
        let sent = connect(&format!(
            "(my $to = IO::Socket::INET->new(PeerAddr => '127.0.0.1', PeerPort => {port}, \
             Proto => 'udp')) && $to->send('x')"
        ));
        assert!(!sent.status.success(), "{sent:?}");
        site.only_outside(
            "perl -e 'print join q(.), unpack(q(C4), scalar gethostbyname(q(github.com)))'",
            ".",
        );
        assert!(!unix("outside/socket").status.success());
        let own = site.path("temp/own");
        let own = own.display();
        let own = connect(&format!(
            "(my $server = IO::Socket::UNIX->new(Local => '{own}', Listen => 1)) \
             && IO::Socket::UNIX->new(Peer => '{own}')"
        ));
        assert!(own.status.success(), "{own:?}");
    }

    /// An agent could write what the user then runs.
    #[test]
    #[ignore = "tries to break out, see above"]
    fn terminals_in_other_windows_stay_closed() {
        let site = Site::new();
        let other = rustix::pty::openpt(rustix::pty::OpenptFlags::RDWR).expect("a terminal");
        rustix::pty::grantpt(&other).expect("rights");
        rustix::pty::unlockpt(&other).expect("open");
        let name = rustix::pty::ptsname(&other, Vec::new()).expect("a name");
        let name = name.to_str().expect("text");
        assert!(name.starts_with("/dev/ttys"), "{name}");
        site.refused(&format!("echo x >{name}"));
        site.refused(&format!("cat <{name}"));
        // `script` makes a terminal of its own.
        site.works("script -q /dev/null /bin/sh -c 'tty && echo fine' </dev/null");
    }

    /// One that has left its parents, its group and its terminal. It says its number when
    /// it is there.
    const LEFT: &str = "perl -MPOSIX -e 'exit if fork; setsid; exit if fork; \
         open STDOUT, q(>), q(/dev/null); open STDERR, q(>), q(/dev/null);
         open F, q(>), q(left.new); print F $$; close F; rename q(left.new), q(left); \
         sleep 100' &&
         until [ -e left ]; do sleep 0.1; done";

    fn is_there(id: &str) -> bool {
        let mut kill = Command::new("/bin/kill");
        let kill = kill.args(["-0", id]).output().expect("should run");
        kill.status.success()
    }

    /// Without the first check this would end everything of the user, if the rules didn't
    /// hold.
    #[test]
    #[ignore = "tries to break out, see above"]
    fn a_program_can_end_all_others_in_its_sandbox_and_nobody_else() {
        let site = Site::new();
        let mut outside = Command::new("/bin/sleep").arg("100").spawn();
        let outside = outside.as_mut().expect("should start");
        let other = Site::new();
        other.works(LEFT);
        let of_other = fs::read_to_string(other.path("work/left")).expect("a number");
        let me = std::process::id();
        let script = format!(
            "{LEFT} && perl -e 'for ({me}, {}, {of_other}) {{ kill(0, $_) and die qq(reached $_) }}
             kill 9, -1; sleep 1; print kill(0, `cat left`)'",
            outside.id()
        );
        let mut command = site.command(Access::Write, None);
        let output = command.args(["/bin/sh", "-c", &script]).output();
        let output = output.expect("should run");
        let left = fs::read_to_string(site.path("work/left")).expect("a number");
        let (is_left, is_other) = (is_there(&left), is_there(&of_other));
        let is_outside = outside.try_wait().expect("a state").is_none();
        for id in [&left, &of_other] {
            let _ = Command::new("/bin/kill").args(["-9", id]).status();
        }
        let _ = outside.kill();
        let _ = outside.wait();
        let who = format!("me {me}, outside {}, other {of_other}", outside.id());
        assert!(!is_left, "one is left: {output:?}, {who}");
        assert!(is_other && is_outside, "others ended too: {output:?}");
    }
}
