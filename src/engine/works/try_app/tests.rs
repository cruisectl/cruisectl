//! What an agent hears about the app, and which browser it can use.

use std::os::unix::fs::symlink;
use std::slice;

use tempfile::TempDir;

use super::*;
use crate::config::AppAddress;

fn program(folder: &Path, name: &str, content: &[u8]) -> PathBuf {
    fs::create_dir_all(folder).expect("a folder");
    let path = folder.join(name);
    fs::write(&path, content).expect("a program");
    let rights = fs::Permissions::from_mode(0o755);
    fs::set_permissions(&path, rights).expect("rights");
    path
}

fn large() -> Vec<u8> {
    let size = usize::try_from(SMALLEST_BROWSER).expect("a size");
    vec![0; size]
}

/// The same that the step does, but without the browsers of this computer.
fn in_tools(tools: &TempDir) -> Option<PathBuf> {
    let found = browser_in(&[tools.path().to_owned()])?;
    found.starts_with(tools.path()).then_some(found)
}

#[test]
fn a_browser_is_found_where_playwright_puts_it() {
    let tools = TempDir::new().expect("a folder");
    fs::create_dir(tools.path().join("another")).expect("a folder");
    let folder = tools.path().join("chromium-1200/chrome-linux");
    let browser = program(&folder, "chrome", &large());
    assert_eq!(in_tools(&tools), Some(browser));
}

#[test]
fn a_browser_is_not_looked_for_everywhere() {
    let tools = TempDir::new().expect("a folder");
    program(&tools.path().join("a/b/c/d"), "chrome", &large());
    assert_eq!(in_tools(&tools), None);
}

/// It would only tell the agent that it can't start here.
#[test]
fn a_script_that_starts_a_snap_is_no_browser() {
    let tools = TempDir::new().expect("a folder");
    let script = b"#!/bin/sh\nexec /snap/bin/chromium \"$@\"\n";
    program(tools.path(), "chromium-browser", script);
    assert_eq!(in_tools(&tools), None);

    let other = program(tools.path(), "chromium", b"#!/bin/sh\nexec ./real \"$@\"\n");
    assert_eq!(in_tools(&tools), Some(other));
}

#[test]
fn a_file_that_nobody_can_start_is_no_browser() {
    let tools = TempDir::new().expect("a folder");
    fs::create_dir(tools.path().join("chrome")).expect("a folder");
    fs::write(tools.path().join("chromium"), large()).expect("a file");
    symlink("/nowhere", tools.path().join("google-chrome")).expect("a link");
    assert_eq!(in_tools(&tools), None);
}

/// The sandbox doesn't show what lies outside of the folder.
#[test]
fn a_browser_that_the_sandbox_does_not_show_is_none() {
    let (tools, outside) = (
        TempDir::new().expect("a folder"),
        TempDir::new().expect("one"),
    );
    let browser = program(outside.path(), "chrome", &large());
    symlink(&browser, tools.path().join("chrome")).expect("a link");
    assert_eq!(in_tools(&tools), None);

    let script = format!("#!/bin/sh\nexec {} \"$@\"\n", browser.display());
    program(tools.path(), "chromium", script.as_bytes());
    assert_eq!(in_tools(&tools), None);

    let script = b"#!/bin/sh\nexec \"/opt/google/chrome/google-chrome\" \"$@\"\n";
    program(tools.path(), "google-chrome", script);
    assert_eq!(in_tools(&tools), None);
}

#[test]
fn a_script_can_start_a_browser_that_is_there() {
    let tools = TempDir::new().expect("a folder");
    let real = tools.path().join("real");
    let real = program(&real, "program", &large());
    let script = format!(
        "#!/bin/sh\n. /etc/of-nobody\nexec {} \"$@\" 2>/dev/null\n",
        real.display()
    );
    let script = program(tools.path(), "chromium", script.as_bytes());
    assert_eq!(in_tools(&tools), Some(script));

    // The folder itself can be behind a link.
    let other = TempDir::new().expect("a folder");
    let link = other.path().join("tools");
    symlink(tools.path(), &link).expect("a link");
    let found = browser_in(slice::from_ref(&link));
    assert_eq!(found, Some(link.join("chromium")));
}

/// The code of the repo has run in this folder, and the engine isn't in the sandbox.
#[test]
fn the_engine_follows_no_link_of_the_app() {
    let (temp, home) = (
        TempDir::new().expect("a folder"),
        TempDir::new().expect("one"),
    );
    let precious = home.path().join("settings");
    fs::write(&precious, "of the user").expect("a file");
    let plants: [&dyn Fn(&Path); 4] = [
        &|place| symlink(&precious, place).expect("a link"),
        &|place| symlink(home.path().join("new"), place).expect("a link"),
        &|place| symlink(home.path(), place).expect("a link"),
        &|place| fs::create_dir(place).expect("a folder"),
    ];
    for plant in plants {
        let at_script = TrialFiles::in_folder(temp.path());
        plant(&at_script.script);
        assert!(at_script.make("echo").is_err());
        let at_folder = TrialFiles::in_folder(temp.path());
        plant(&at_folder.folder);
        assert!(at_folder.make("echo").is_err());
    }
    let pipe = TrialFiles::in_folder(temp.path());
    let made = std::process::Command::new("mkfifo")
        .arg(&pipe.script)
        .status();
    assert!(made.expect("mkfifo").success());
    assert!(pipe.make("echo").is_err());

    let left = fs::read_dir(home.path()).expect("a folder").count();
    assert_eq!(left, 1, "nothing is made there");
    assert_eq!(fs::read_to_string(&precious).expect("text"), "of the user");
}

#[test]
fn nobody_can_know_the_names_of_our_files() {
    let temp = TempDir::new().expect("a folder");
    let [one, other] = [(); 2].map(|()| TrialFiles::in_folder(temp.path()));
    assert_ne!(one.script, other.script);
    assert_ne!(one.folder, other.folder);
    one.make("echo").expect("made");
    assert_eq!(fs::read_to_string(&one.script).expect("a script"), "echo");
    let rights = fs::metadata(&one.folder).expect("a folder").permissions();
    assert_eq!(rights.mode() & 0o777, 0o700);
}

fn app(ready: Option<AppAddress>) -> AppSettings {
    AppSettings {
        start: "just serve".into(),
        ready,
        limit: Duration::from_secs(20 * 60),
    }
}

fn told(ready: Option<AppAddress>) -> Value {
    let own = TrialFiles {
        script: "/tmp/it's here/app-1".into(),
        folder: "/tmp/it's here/files-1".into(),
    };
    let browser = Some(Path::new("/tools/chrome"));
    about_app(&app(ready), &own, Some("20005"), browser)
}

#[test]
fn the_agent_hears_where_the_app_is() {
    let path = "/health".to_owned();
    let of_story = told(Some(AppAddress {
        port: None,
        path: path.clone(),
    }));
    assert_eq!(of_story["address"], "http://localhost:20005/health");
    let port = Some(3000);
    let fixed = told(Some(AppAddress { port, path }));
    assert_eq!(fixed["address"], "http://localhost:3000/health");
    assert_eq!(told(None)["address"], Value::Null);
}

#[test]
fn the_agent_hears_how_to_use_the_app() {
    let about = told(None);
    let start = r"bash '/tmp/it'\''s here/app-1' start";
    assert_eq!(about["start"], start);
    assert_eq!(about["command"], "just serve");
    assert_eq!(about["browser"], "/tools/chrome");
    assert_eq!(about["files"], "/tmp/it's here/files-1");
}

#[test]
fn the_end_of_a_log_says_why_the_app_ended() {
    assert_eq!(end_of("first\nlast\n", 4), "last");
    assert_eq!(end_of(" short ", 100), "short");
    assert_eq!(end_of("äöü", 2), "öü");
}

#[test]
fn a_secret_is_hidden_anywhere_in_an_answer() {
    let hidden = Hidden::default();
    hidden.add(vec![crate::secrets::Secret::new("Horse-battery-7")]);
    let answer = json!({ "a": ["it is Horse-battery-7", 7], "b": { "c": "Horse-battery-7" } });
    let shown = hidden_in(answer, &hidden);
    assert!(!shown.to_string().contains("Horse"), "{shown}");
    assert_eq!(shown["a"][1], 7);
}

/// All that the agent says can hold what it has seen in the app.
#[test]
fn a_secret_is_hidden_in_all_that_an_agent_leaves() {
    let hidden = Hidden::default();
    hidden.add(vec![crate::secrets::Secret::new("Horse-battery-7")]);
    let text = || "it is Horse-battery-7".to_owned();
    let failed = StepEnd::Failed {
        why: text(),
        again: true,
    };
    let end = AgentEnd {
        words: text(),
        refused: vec![text()],
        blocked: vec![text()],
        ..AgentEnd::only(failed)
    };
    let end = without_secrets(end, &hidden);
    let StepEnd::Failed { why, again: true } = end.end else {
        panic!("it failed");
    };
    let all = [&why, &end.words, &end.refused[0], &end.blocked[0]];
    for text in all {
        assert_eq!(text, "it is ***");
    }
}

#[test]
fn another_provider_is_another_reader() {
    let reader = |model| reader_of(Program::OpenCode, model);
    assert_eq!(reader(Some("ollama/qwen3:8b")), "opencode:ollama");
    assert_ne!(
        reader(Some("other/qwen3:8b")),
        reader(Some("ollama/qwen3:8b"))
    );
    assert_eq!(reader(None), "opencode");
}
