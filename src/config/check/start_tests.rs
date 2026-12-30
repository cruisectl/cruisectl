use std::time::Duration;

use crate::config::tests::{home, one, problems, repo};
use crate::config::{AppAddress, AppSettings, Config};

const ADDRESS: &str = "\"ready\" must be an address of the app on localhost with its port, like \
    \"http://localhost:$CRUISECTL_PORT/health\".";

fn app(rest: &str) -> Option<AppSettings> {
    let home = home();
    let config = Config::parse(&repo(rest), Some(home.path())).expect("should load");
    config.repos[0].app.clone()
}

fn ready(address: &str) -> AppAddress {
    let app = app(&format!("start = \"serve\"\nready = \"{address}\""));
    app.and_then(|app| app.ready).expect("an address")
}

#[test]
fn without_a_command_no_app_is_tried() {
    assert_eq!(app(""), None);
    assert_eq!(app("try_minutes = 5"), None);
}

#[test]
fn an_app_can_be_started() {
    let set = app("start = \"npm start\"").expect("an app");
    assert_eq!(set.start, "npm start");
    assert_eq!(set.ready, None);
    assert_eq!(set.limit, Duration::from_secs(20 * 60));
    let set = app("start = \"npm start\"\ntry_minutes = 120").expect("an app");
    assert_eq!(set.limit, Duration::from_secs(120 * 60));
}

#[test]
fn an_address_has_the_port_of_the_story_or_its_own() {
    let address = |port: Option<u16>, path: &str| AppAddress {
        port,
        path: path.into(),
    };
    for (written, meant) in [
        ("http://localhost:$CRUISECTL_PORT", address(None, "/")),
        (
            "http://localhost:${CRUISECTL_PORT}/health?all=1",
            address(None, "/health?all=1"),
        ),
        ("http://localhost:3000/", address(Some(3000), "/")),
        ("http://localhost:65535/a", address(Some(65535), "/a")),
        ("http://localhost:1024/a", address(Some(1024), "/a")),
    ] {
        assert_eq!(ready(written), meant, "{written}");
    }
}

#[test]
fn an_address_outside_is_refused() {
    for wrong in [
        "",
        "/health",
        "localhost:3000",
        "https://localhost:3000",
        "http://example.com:3000/",
        "http://localhost.example.com:3000/",
        "http://localhost/",
        "http://localhost:/",
        "http://localhost:+3000/",
        "http://localhost:0/",
        "http://localhost:80/",
        "http://localhost:65536/",
        "http://localhost:3000@example.com/",
        "http://user@localhost:3000/",
        "http://localhost:$PORT/",
        "http://localhost:$CRUISECTL_PORTS/",
        "http://localhost:${CRUISECTL_PORT/",
        "http://localhost:3000?a",
        "http://localhost:3000/$CRUISECTL_STORY",
        "http://localhost:3000/a b",
        "http://localhost:3000/a\\r\\nHost: b",
        "http://localhost:3000/\\u00e4",
        "http://localhost:3000/#top",
    ] {
        let text = repo(&format!("start = \"serve\"\nready = \"{wrong}\""));
        assert_eq!(problems(&text), one(4, ADDRESS), "{wrong}");
    }
}

/// These ports lead out of the sandbox, so somebody else would answer.
#[test]
fn an_address_is_not_the_one_of_something_else() {
    let text = repo("start = \"serve\"\nready = \"http://localhost:5432/\"\nlocal_port = 5432");
    let message = "\"ready\" can't have the port of \"local_port\", because your computer answers \
                   there and not the app. Let the app use another one.";
    assert_eq!(problems(&text), one(4, message));
    let text = repo("start = \"serve\"\nready = \"http://localhost:61217/\"");
    let message = "\"ready\" can't have the port 61217, which cruisectl needs itself. Let the app \
                   use another one.";
    assert_eq!(problems(&text), one(4, message));
}

#[test]
fn a_wrong_start_is_explained() {
    let empty = "\"start\" has no command. Write one, like \"npm run dev\", or take the line out.";
    assert_eq!(problems(&repo("start = \" \"")), one(3, empty));
    let no_text = "\"start\" must be text in quotes.";
    assert_eq!(problems(&repo("start = true")), one(3, no_text));
    let alone = "\"ready\" needs \"start\", the command that starts the app.";
    let address = "ready = \"http://localhost:3000/\"";
    assert_eq!(problems(&repo(address)), one(3, alone));
    // One mistake is said once.
    let both = format!("start = \"\"\n{address}");
    assert_eq!(problems(&repo(&both)), one(3, empty));
    let limit = "\"try_minutes\" must be a whole number from 5 to 120.";
    for wrong in ["4", "121", "\"5\""] {
        let text = repo(&format!("start = \"serve\"\ntry_minutes = {wrong}"));
        assert_eq!(problems(&text), one(4, limit));
    }
}
