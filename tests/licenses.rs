//! `scripts/licenses.sh` with made-up libraries. Cargo takes them from a folder, so nothing
//! comes from the internet.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::TempDir;

const SCRIPT: &str = include_str!("../scripts/licenses.sh");
const LINUX: &str = "x86_64-unknown-linux-gnu";
const MAC: &str = "aarch64-apple-darwin";

const MANIFEST: &str = r#"[package]
name = "cruisectl"
version = "0.1.0"
edition = "2024"

[dependencies]
one = "1"

[target.'cfg(target_os = "macos")'.dependencies]
only-mac = "1"

[dev-dependencies]
only-tests = "1"

[build-dependencies]
only-build = "1"
"#;

/// The program, and beside it the folder with its libraries.
struct World {
    all: TempDir,
}

impl World {
    fn new() -> Self {
        let world = Self {
            all: TempDir::new().expect("temp dir"),
        };
        world.write("code/Cargo.toml", MANIFEST);
        world.write("code/src/main.rs", "fn main() {}");
        world.write("code/LICENSE", "The whole Apache License.\n");
        world.write(
            "code/.cargo/config.toml",
            "[source.crates-io]\nreplace-with = \"made-up\"\n[source.made-up]\ndirectory = \"../libraries\"\n",
        );
        world.library("one", "MIT", "two = \"1\"");
        world.library("two", "MIT OR Apache-2.0", "");
        for name in ["only-mac", "only-tests", "only-build"] {
            world.library(name, "MIT", "");
            world.text(name, "LICENSE", &format!("The license of {name}.\n"));
        }
        world.text("one", "LICENSE", "Copyright by One.\n");
        world.text("two", "LICENSE", "Copyright by Two.\n");
        world
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.all.path().join(name);
        fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
        fs::write(path, text).expect("a file");
    }

    fn library(&self, name: &str, license: &str, needs: &str) {
        let manifest = format!(
            "[package]\nname = \"{name}\"\nversion = \"1.0.0\"\nlicense = \"{license}\"\n\n[dependencies]\n{needs}\n"
        );
        self.text(name, "Cargo.toml", &manifest);
        self.text(name, "src/lib.rs", "");
        self.text(name, ".cargo-checksum.json", "{\"files\":{}}");
    }

    fn text(&self, library: &str, name: &str, text: &str) {
        self.write(&format!("libraries/{library}-1.0.0/{name}"), text);
    }

    fn remove(&self, library: &str, name: &str) {
        let file = format!("libraries/{library}-1.0.0/{name}");
        fs::remove_file(self.all.path().join(file)).expect("the file");
    }

    fn start(&self, program: &Path, args: &[&str]) -> Output {
        let cargo = PathBuf::from(std::env::var_os("CARGO").expect("Cargo runs the tests"));
        let usual = std::env::var_os("PATH").expect("a path");
        let places = cargo.parent().map(Path::to_path_buf).into_iter();
        let places = places.chain(std::env::split_paths(&usual));
        Command::new(program)
            .args(args)
            .current_dir(self.all.path().join("code"))
            .env_clear()
            .env("PATH", std::env::join_paths(places).expect("a path"))
            .env("HOME", self.all.path())
            .env("TMPDIR", self.all.path())
            .output()
            .expect("should run")
    }

    fn licenses(&self, target: &str) -> Output {
        let lock = self.start(Path::new("cargo"), &["generate-lockfile", "--offline"]);
        assert!(lock.status.success(), "{lock:?}");
        self.write("code/scripts/licenses.sh", SCRIPT);
        self.start(Path::new("bash"), &["scripts/licenses.sh", target])
    }

    fn finds(&self, target: &str) -> String {
        let output = self.licenses(target);
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).expect("text")
    }
}

#[test]
fn each_library_of_the_program_brings_its_own_text() {
    let world = World::new();

    let found = world.finds(LINUX);

    for part in [
        "one 1.0.0, MIT, https://crates.io/crates/one/1.0.0\n",
        "two 1.0.0, MIT OR Apache-2.0, https://crates.io/crates/two/1.0.0\n",
        "Copyright by One.",
        "Copyright by Two.",
    ] {
        assert!(found.contains(part), "{part}: {found}");
    }
    assert!(!found.contains("only-"), "{found}");
    assert!(!found.contains("cruisectl 0.1.0"), "{found}");
}

#[test]
fn each_system_has_its_own_list() {
    let found = World::new().finds(MAC);

    assert!(found.contains("The license of only-mac."), "{found}");
    assert!(!found.contains("only-tests"), "{found}");
    assert!(!found.contains("only-build"), "{found}");
}

#[test]
fn a_text_that_several_libraries_share_stands_there_once() {
    let world = World::new();
    world.text("two", "LICENSE", "Copyright by One.\n");

    let found = world.finds(LINUX);

    assert_eq!(found.matches("Copyright by One.").count(), 1, "{found}");
    assert!(
        found.contains("one 1.0.0: LICENSE\ntwo 1.0.0: LICENSE\n"),
        "{found}"
    );
}

#[test]
fn all_texts_of_a_library_are_found() {
    let world = World::new();
    for name in [
        "COPYING",
        "NOTICE.txt",
        "license-mit",
        "src/spin/LICENSE",
        "LICENSES/MIT.txt",
        ".licenses/first/NAME",
    ] {
        world.text("one", name, &format!("Text of {name}.\n"));
    }
    world.text("one", "src/license.rs", "fn no_text() {}\n");

    let found = world.finds(LINUX);

    for name in [
        "COPYING",
        "NOTICE.txt",
        "license-mit",
        "src/spin/LICENSE",
        "LICENSES/MIT.txt",
        ".licenses/first/NAME",
    ] {
        assert!(
            found.contains(&format!("Text of {name}.")),
            "{name}: {found}"
        );
    }
    assert!(!found.contains("no_text"), "{found}");
}

#[test]
fn a_library_without_a_text_stops_it_by_name() {
    for license in [
        "MIT",
        "MIT AND Apache-2.0",
        "Apache-2.0 WITH LLVM-exception",
    ] {
        let world = World::new();
        world.library("two", license, "");
        world.remove("two", "LICENSE");

        let output = world.licenses(LINUX);

        assert!(!output.status.success(), "{license}: {output:?}");
        let reason = String::from_utf8(output.stderr).expect("text");
        assert!(reason.contains("two 1.0.0"), "{license}: {reason}");
        assert_eq!(output.stdout, b"", "{license}");
    }
}

/// Its text is the same for everybody, so cruisectl's own file has it.
#[test]
fn the_apache_license_is_known_without_a_file() {
    for license in [
        "Apache-2.0",
        "MIT OR Apache-2.0",
        "Apache-2.0 OR MIT",
        "MIT/Apache-2.0",
    ] {
        let world = World::new();
        world.library("two", license, "");
        world.remove("two", "LICENSE");

        let found = world.finds(LINUX);

        assert!(
            found.contains("The whole Apache License."),
            "{license}: {found}"
        );
    }
}

#[test]
fn what_cargo_does_not_list_is_named_too() {
    let found = World::new().finds(LINUX);

    assert!(found.contains("SQLite"), "{found}");
    assert!(
        found.contains("The Rust Standard Library is dual-licensed"),
        "{found}"
    );
    for left_over in ["<p>", "<h1", "&#", "&lt;"] {
        assert!(!found.contains(left_over), "{left_over}");
    }
}

#[test]
fn a_system_has_to_be_named() {
    let output = World::new().licenses("");

    assert!(!output.status.success());
    let reason = String::from_utf8(output.stderr).expect("text");
    assert!(reason.contains(LINUX), "{reason}");
}
