//! The system that cruisectl runs on.

use std::fmt;
use std::fs;
use std::io;
use std::path::PathBuf;

use super::{Harmless, Part, Sources, Words};
use crate::ai::Version;

pub(super) const TITLE: &str = "System";

/// The `ID` in `/etc/os-release` and the name.
const SYSTEMS: [(&str, &str); 30] = [
    ("almalinux", "AlmaLinux"),
    ("alpine", "Alpine Linux"),
    ("arch", "Arch Linux"),
    ("archarm", "Arch Linux ARM"),
    ("cachyos", "CachyOS"),
    ("centos", "CentOS"),
    ("debian", "Debian"),
    ("deepin", "Deepin"),
    ("elementary", "elementary OS"),
    ("endeavouros", "EndeavourOS"),
    ("fedora", "Fedora"),
    ("gentoo", "Gentoo"),
    ("kali", "Kali Linux"),
    ("linuxmint", "Linux Mint"),
    ("manjaro", "Manjaro"),
    ("neon", "KDE neon"),
    ("nixos", "NixOS"),
    ("nobara", "Nobara Linux"),
    ("ol", "Oracle Linux"),
    ("opensuse-leap", "openSUSE Leap"),
    ("opensuse-tumbleweed", "openSUSE Tumbleweed"),
    ("parrot", "Parrot Security"),
    ("pop", "Pop!_OS"),
    ("raspbian", "Raspberry Pi OS"),
    ("rhel", "Red Hat Enterprise Linux"),
    ("rocky", "Rocky Linux"),
    ("steamos", "SteamOS"),
    ("ubuntu", "Ubuntu"),
    ("void", "Void Linux"),
    ("zorin", "Zorin OS"),
];
const PROXIES: [&str; 6] = [
    "HTTPS_PROXY",
    "https_proxy",
    "HTTP_PROXY",
    "http_proxy",
    "ALL_PROXY",
    "all_proxy",
];

pub(super) fn part(sources: &Sources) -> Part {
    let mut part = Part::new(TITLE);
    let system = first_of(&sources.system);
    part.say(
        "System",
        system.map_or_else(Words::unread, |text| name(&text)),
    );
    let kernel = fs::read_to_string(&sources.kernel).map_err(|error| error.kind());
    let (version, is_wsl) = match &kernel {
        Ok(text) => (
            Version::find(text).map_or("not known".into(), |version| Words::of(&[&version])),
            Words::yes_or_no(text.to_ascii_lowercase().contains("microsoft")),
        ),
        Err(error) => (Words::unread(*error), Words::unread(*error)),
    };
    part.say("Kernel", version);
    part.say("WSL", is_wsl);
    part.say("Processor", std::env::consts::ARCH);
    let mut proxies = PROXIES.iter().filter_map(|name| (sources.variables)(name));
    let has_proxy = proxies.any(|proxy| !proxy.is_empty());
    part.say("Proxy in the environment", Words::yes_or_no(has_proxy));
    part
}

/// The first file that is there.
fn first_of(files: &[PathBuf]) -> Result<String, io::ErrorKind> {
    let mut why = io::ErrorKind::NotFound;
    for file in files {
        match fs::read_to_string(file) {
            Ok(text) => return Ok(text),
            Err(error) => why = error.kind(),
        }
    }
    Err(why)
}

fn name(text: &str) -> Words {
    let value = |name: &str| {
        let mut lines = text.lines();
        let value = lines.find_map(|line| line.strip_prefix(name)?.strip_prefix('='));
        value.map(|value| value.trim().trim_matches(['"', '\'']))
    };
    let id = value("ID").unwrap_or_default();
    let Some((_, name)) = SYSTEMS.iter().find(|(known, _)| *known == id) else {
        return "another one".into();
    };
    match value("VERSION_ID").and_then(Release::read) {
        Some(release) => Words::of(&[name, &" ", &release]),
        None => (*name).into(),
    }
}

/// Such as 24.04. Nothing but a few numbers.
struct Release(String);

impl Release {
    fn read(text: &str) -> Option<Self> {
        let is_short = |number: &str| {
            (1..=4).contains(&number.len()) && number.bytes().all(|byte| byte.is_ascii_digit())
        };
        let is_release = text.split('.').count() <= 3 && text.split('.').all(is_short);
        is_release.then(|| Self(text.into()))
    }
}

impl fmt::Display for Release {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Harmless for Release {}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::super::tests::sources_with;
    use super::*;

    fn lines(system: &str, kernel: &str, variables: &[(&str, &str)]) -> Vec<String> {
        let folder = TempDir::new().expect("temp dir");
        let mut sources = sources_with(variables);
        sources.system = vec!["/missing".into(), folder.path().join("os-release")];
        sources.kernel = folder.path().join("osrelease");
        fs::write(&sources.system[1], system).expect("write");
        fs::write(&sources.kernel, kernel).expect("write");
        let part = part(&sources);
        part.lines.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn a_known_system_is_named_with_its_version() {
        let system = "NAME=\"Ubuntu\"\nVERSION_ID=\"24.04\"\nID=ubuntu\n";
        let processor = format!("Processor: {}", std::env::consts::ARCH);
        assert_eq!(
            lines(system, "6.8.0-45-generic\n", &[]),
            [
                "System: Ubuntu 24.04",
                "Kernel: 6.8.0",
                "WSL: no",
                &processor,
                "Proxy in the environment: no",
            ]
        );
        let wsl = "5.15.153.1-microsoft-standard-WSL2";
        let lines = lines("ID='arch'\n", wsl, &[("https_proxy", "http://secret")]);
        assert_eq!(lines[0], "System: Arch Linux");
        assert_eq!(lines[1], "Kernel: 5.15.153");
        assert_eq!(lines[2], "WSL: yes");
        assert_eq!(lines[4], "Proxy in the environment: yes");
    }

    #[test]
    fn a_name_that_we_do_not_know_is_not_shown() {
        let system = "ID=secret\nID_LIKE=debian\nVERSION_ID=1.2\n";
        let lines = lines(system, "secret", &[]);
        assert_eq!(lines[0], "System: another one");
        assert_eq!(lines[1], "Kernel: not known");
    }

    #[test]
    fn only_numbers_are_a_version() {
        for version in ["secret", "24.secret", "1.2.3.4", "12345", "", "."] {
            let lines = lines(&format!("ID=debian\nVERSION_ID={version}\n"), "", &[]);
            assert_eq!(lines[0], "System: Debian", "{version}");
        }
    }

    #[test]
    fn files_that_can_not_be_read_are_said() {
        let folder = TempDir::new().expect("temp dir");
        let mut sources = sources_with(&[]);
        sources.system = vec!["/missing".into(), folder.path().into()];
        sources.kernel = folder.path().into();

        let part = part(&sources);

        let lines: Vec<_> = part.lines.iter().map(ToString::to_string).collect();
        let expected = ["System", "Kernel", "WSL"];
        let expected = expected.map(|name| format!("{name}: couldn't be read: is a directory"));
        assert_eq!(lines[..3], expected);
    }

    #[test]
    fn each_system_is_found_by_its_id() {
        for (id, version, expected) in [
            ("deepin", "23", "Deepin 23"),
            ("neon", "24.04", "KDE neon 24.04"),
            ("nobara", "41", "Nobara Linux 41"),
            ("parrot", "6.2", "Parrot Security 6.2"),
            ("steamos", "3.6.20", "SteamOS 3.6.20"),
            ("zorin", "17", "Zorin OS 17"),
        ] {
            let lines = lines(&format!("ID={id}\nVERSION_ID=\"{version}\"\n"), "", &[]);
            assert_eq!(lines[0], format!("System: {expected}"));
        }
    }

    #[test]
    fn the_systems_are_in_the_order_of_their_ids() {
        assert!(SYSTEMS.is_sorted_by_key(|(id, _)| id));
    }
}
