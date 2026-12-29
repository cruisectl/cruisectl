use super::*;

fn found(line: &str) -> Vec<String> {
    let values = values_of(line);
    values.iter().map(|one| one.expose().to_owned()).collect()
}

#[test]
fn a_password_is_found_in_every_usual_line() {
    let word = "Horse-battery-7";
    for line in [
        "APP_WORD=Horse-battery-7",
        "export APP_WORD='Horse-battery-7'",
        "  \"word\": \"Horse-battery-7\",",
        "- Horse-battery-7",
        "- word: Horse-battery-7",
        r#"{"user": "robin", "password": "Horse-battery-7"}"#,
        r#"login = { user = "robin", password = "Horse-battery-7" }"#,
        "DB=postgres://me:Horse-battery-7@localhost/shop",
    ] {
        assert_eq!(found(line), [word], "{line}");
    }
    assert_eq!(
        found("MIIEvQIBADANBgkqhkiG9w0=="),
        ["MIIEvQIBADANBgkqhkiG9w0=="]
    );
}

#[test]
fn a_comment_does_not_hide_the_password_before_it() {
    let both = ["Horse-battery-7", "Horse-battery-7 # for tests"];
    assert_eq!(found("WORD=Horse-battery-7 # for tests"), both);
}

/// They look like a word, a number or a path.
#[test]
fn the_name_says_that_a_value_is_a_secret() {
    for (line, value) in [
        ("PASSWORD=correcthorsebattery", "correcthorsebattery"),
        ("db.passwd: correcthorse", "correcthorse"),
        ("PIN=48213377", "48213377"),
        ("API_KEYS=/9j4AAQSkZJRgABAQ", "/9j4AAQSkZJRgABAQ"),
        ("appSecret=changemenow", "changemenow"),
        (r#"{"pin": "48213377"}"#, "48213377"),
        ("PIN=4821", "4821"),
        ("DB_PASS=ab12x", "ab12x"),
        ("SMTP_PASS: hunter", "hunter"),
        ("ADMIN_PASSWORDS=hunter", "hunter"),
    ] {
        assert_eq!(found(line), [value], "{line}");
    }
}

/// As programs name a database. The whole text counts too, since it looks like no word.
#[test]
fn the_password_in_a_text_with_several_values_is_found() {
    for text in [
        "Server=db;User=sa;Password=Horse-battery-7",
        "Server=db;Password='Horse-battery-7';User=sa",
        "host=db user=me password=Horse-battery-7",
    ] {
        for line in [format!("DB=\"{text}\""), format!("DB={text}"), text.into()] {
            let found = found(&line);
            assert!(
                found.contains(&"Horse-battery-7".into()),
                "{line}: {found:?}"
            );
            assert!(
                !found.iter().any(|one| one == "db" || one == "sa"),
                "{found:?}"
            );
        }
    }
}

#[test]
fn a_secret_in_an_address_is_found() {
    for (line, value) in [
        ("DB=postgres://me:Horse/7@localhost/shop", "Horse/7"),
        ("REPO=https://ghx_77aaBB@example.com/a", "ghx_77aaBB"),
        (
            "HOOK=https://hooks.example.com/T0/B1/Xy7Secret9Key",
            "Xy7Secret9Key",
        ),
        (
            "URL=https://example.com/a?token=correcthorse",
            "correcthorse",
        ),
    ] {
        assert_eq!(found(line), [value], "{line}");
    }
}

#[test]
fn a_secret_behind_an_address_is_found() {
    for (text, value) in [
        (
            "jdbc:sqlserver://db:1433;user=sa;password=Horse-battery-7",
            "Horse-battery-7",
        ),
        (
            "Endpoint=sb://shop.example.com/;SharedAccessKeyName=Root;SharedAccessKey=Xy7Secret9Key=",
            "Xy7Secret9Key=",
        ),
    ] {
        for line in [
            format!("BUS=\"{text}\""),
            format!("BUS={text}"),
            text.into(),
        ] {
            let found = found(&line);
            assert!(found.contains(&value.into()), "{line}: {found:?}");
            assert!(
                !found.iter().any(|one| one == "sa" || one == "Root"),
                "{found:?}"
            );
        }
    }
}

/// Without these, no step could say what it is about.
#[test]
fn what_everybody_may_read_stays() {
    for line in [
        "URL=http://localhost:3000/pay",
        "PACKAGES=http://localhost:48731/@shop/pay",
        "LOGIN=https://auth.example.com/login?next=payments",
        "PAGE=http://localhost:3000/token/new?mode=development",
        "DB=postgres://auth-db/shop?sslmode=disable",
        "HOST=localhost:3000",
        "MODE=development",
        "PORT=300000",
        "FOLDER=/var/lib/Shop7",
        "SHORT=ab7",
        "PASSWORD=password",
        // Hiding these would hide usual words everywhere.
        "DB_PASS=root",
        "PIN=482",
        "PINNED=development",
        "# WORD=Horse-battery-7",
        "// WORD=Horse-battery-7",
        "{",
        "",
    ] {
        assert_eq!(found(line), [""; 0], "{line}");
    }
}
