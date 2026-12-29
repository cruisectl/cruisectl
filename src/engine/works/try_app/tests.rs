//! What an agent hears about the app, and which browser it can use.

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

fn in_tools(tools: &TempDir) -> Option<PathBuf> {
    browser_below(tools.path(), DEEPEST)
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
    std::os::unix::fs::symlink("/nowhere", tools.path().join("google-chrome")).expect("a link");
    assert_eq!(in_tools(&tools), None);
}

fn app(ready: Option<AppAddress>) -> AppSettings {
    AppSettings {
        start: "just serve".into(),
        ready,
        limit: Duration::from_secs(20 * 60),
    }
}

fn told(ready: Option<AppAddress>) -> Value {
    let temp = Path::new("/tmp/it's here");
    let browser = Some(Path::new("/tools/chrome"));
    let left = Duration::from_secs(8 * 60 + 59);
    about_app(&app(ready), temp, Some("20005"), browser, left)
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
    let start = r"bash '/tmp/it'\''s here/app' start";
    assert_eq!(about["start"], start);
    assert_eq!(about["command"], "just serve");
    assert_eq!(about["browser"], "/tools/chrome");
    assert_eq!(about["files"], "/tmp/it's here/files");
    assert_eq!(about["minutes"], 8, "never more than there are");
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
