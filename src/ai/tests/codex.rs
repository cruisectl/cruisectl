//! What only Codex has: files of an organization that count more than our options, tools
//! without a list, and a login in several places.

use super::*;

/// Nothing was sent, and the status says why before the user agrees.
async fn refused(fake: &Fake) -> AiError {
    let error = ask(fake).await.expect_err("refused");
    let status = crate::ai::status(&fake.host(), &fake.choice()).await;
    assert_eq!(status.problem.as_ref(), Some(&error));
    assert!(!fake.has("args-1"), "{error}");
    error
}

#[tokio::test]
async fn an_organization_can_not_give_the_tools_back() {
    for (file, text, setting) in [
        ("managed_config.toml", "web_search = \"live\"", "web_search"),
        (
            "managed_config.toml",
            "default_permissions = \":danger-full-access\"",
            "default_permissions",
        ),
        (
            "managed_config.toml",
            "[permissions.story.filesystem]\n\":root\" = \"write\"",
            "permissions",
        ),
        (
            "managed_config.toml",
            "sandbox_mode = \"danger-full-access\"",
            "sandbox_mode",
        ),
        (
            "requirements.toml",
            "allowed_sandbox_modes = [\"danger-full-access\"]",
            "allowed_sandbox_modes",
        ),
        (
            "requirements.toml",
            "[features]\nshell_tool = false\nnew_tool = true",
            "features.new_tool",
        ),
        (
            "config.toml",
            "[mcp_servers.tracker]\ncommand = \"tracker\"",
            "mcp_servers",
        ),
        ("requirements.toml", "features = \"all\"", "features"),
        ("config.toml", "something_new = true", "something_new"),
    ] {
        let fake = Fake::new(Kind::Codex);
        fake.put(&format!("etc/codex/{file}"), text);

        let error = refused(&fake).await;

        let AiError::Organization { setting: found, .. } = &error else {
            panic!("{text}: {error:?}");
        };
        assert_eq!(found.as_deref(), Some(setting));
        let words = error.to_string();
        assert!(words.contains(file) && words.contains(setting), "{words}");
    }
}

#[tokio::test]
async fn what_an_organization_says_but_nobody_can_read_stops_codex() {
    let fake = Fake::new(Kind::Codex);
    fake.put("etc/codex/requirements.toml", "features = [");
    let error = refused(&fake).await;
    assert!(matches!(error, AiError::Settings { .. }), "{error:?}");

    let fake = Fake::new(Kind::Codex);
    fake.put("etc/codex/new.toml", "");
    let error = refused(&fake).await;
    assert!(error.to_string().contains("new.toml"), "{error}");
}

/// They count as much as the files, also if they are only for one user.
#[tokio::test]
async fn a_profile_of_an_organization_stops_codex() {
    for file in ["com.openai.codex.plist", "sam/com.openai.codex.plist"] {
        let fake = Fake::new(Kind::Codex);
        fake.put(&format!("profiles/{file}"), "made up");
        let error = refused(&fake).await;
        assert!(
            matches!(error, AiError::Organization { setting: None, .. }),
            "{error:?}"
        );
        assert!(error.to_string().contains(file), "{error}");
    }

    let fake = Fake::new(Kind::Codex);
    for other in ["com.example.other.plist", "sam/com.example.other.plist"] {
        fake.put(&format!("profiles/{other}"), "made up");
    }
    ask(&fake).await.expect("should answer");
}

/// Then nobody knows whether there is one for Codex.
#[tokio::test]
async fn profiles_that_nobody_can_read_stop_codex() {
    let fake = Fake::new(Kind::Codex);
    fake.put("profiles", "no folder");
    let error = refused(&fake).await;
    assert!(matches!(error, AiError::Settings { .. }), "{error:?}");
}

#[tokio::test]
async fn an_organization_can_choose_the_login_and_forbid_things() {
    let fake = Fake::new(Kind::Codex);
    fake.put(
        "etc/codex/requirements.toml",
        "allowed_sandbox_modes = [\"read-only\"]\n\
         allowed_approval_policies = [\"on-request\"]\n\
         allowed_login_methods = [\"chatgpt\"]\n\
         [features]\nhooks = true\napps = false\n\
         [permissions.filesystem]\ndeny_read = [\"/srv/**\"]\n\
         [[hooks.Stop]]\n",
    );
    fake.put(
        "etc/codex/managed_config.toml",
        "model = \"gpt-6.3\"\nsandbox_mode = \"read-only\"\nweb_search = \"disabled\"\n",
    );

    ask(&fake).await.expect("should answer");

    let status = crate::ai::status(&fake.host(), &fake.choice()).await;
    assert_eq!(status.problem, None);
    let notes = status.notes.join("\n");
    assert!(notes.contains("Hooks that your organization"), "{notes}");
}

/// An organization can also set that in its account, where nobody can look.
#[tokio::test]
async fn codex_has_to_say_that_each_tool_is_off() {
    let tools = Fake::new(Kind::Codex).get("codex/features-list");
    for (from, to) in [
        (
            "shell_tool  under development  false",
            "shell_tool  stable  true",
        ),
        ("view_image  under development  false\n", ""),
        ("goals  under development  false", "goals  stable  maybe"),
    ] {
        let fake = Fake::new(Kind::Codex);
        assert!(tools.contains(from), "{tools}");
        fake.reply("features-list", &tools.replace(from, to));

        let error = refused(&fake).await;

        assert!(matches!(error, AiError::ToolOn { .. }), "{error:?}");
        let tool = from.split(' ').next().expect("a name");
        assert!(error.to_string().contains(tool), "{error}");
    }
    // The user reads about hooks, and may agree.
    let fake = Fake::new(Kind::Codex);
    let hooks = tools.replace("hooks  under development  false", "hooks  stable  true");
    assert_ne!(hooks, tools);
    fake.reply("features-list", &hooks);
    ask(&fake).await.expect("should answer");
}

#[tokio::test]
async fn a_codex_that_does_not_name_its_tools_gets_nothing() {
    let fake = Fake::new(Kind::Codex);
    fake.reply("features-list.code", "1");
    let error = refused(&fake).await;
    let code = Some(1);
    let program = Program::Codex;
    assert_eq!(error, AiError::Failed { program, code });
}

/// It is asked with the same options, or the answer would be about something else.
#[tokio::test]
async fn the_question_about_the_tools_has_the_settings_of_the_run() {
    let fake = Fake::new(Kind::Codex);

    ask(&fake).await.expect("should answer");

    let questions = fake.get("questions");
    let mut questions = questions.lines();
    let asked = questions.find(|line| line.starts_with("features list "));
    let given = fake.get("args-1");
    let given = given.lines().filter(|line| line.starts_with("--config="));
    let expected: Vec<_> = ["features", "list"].into_iter().chain(given).collect();
    assert_eq!(asked, Some(expected.join(" ").as_str()));
}

/// `login status` only knows a login that Codex has saved.
#[tokio::test]
async fn a_key_that_the_user_passes_on_needs_no_login() {
    let mut fake = Fake::new(Kind::Codex);
    fake.reply("login-status.code", "1");
    fake.set_variable("CODEX_API_KEY", "sk-made-up");
    let host = fake.host();
    let mut choice = fake.choice();
    let status = crate::ai::status(&host, &choice).await;
    assert_eq!(status.login, Login::No, "Codex doesn't get it");

    choice.variables = vec!["CODEX_API_KEY".into()];
    let status = crate::ai::status(&host, &choice).await;

    assert_eq!((status.login, status.problem), (Login::Unknown, None));
    let result = run(&host, &choice, &job(), &CancellationToken::new()).await;
    result.expect("should answer");
    assert!(fake.get("env-1").contains("CODEX_API_KEY=sk-made-up\n"));

    // Without a value, it is no key.
    let mut empty = Fake::new(Kind::Codex);
    empty.set_variable("CODEX_API_KEY", "");
    empty.reply("login-status.code", "1");
    let status = crate::ai::status(&empty.host(), &choice).await;
    assert_eq!(status.login, Login::No);
}

/// Otherwise the user logs in and reads again that nobody is logged in.
#[tokio::test]
async fn codex_looks_for_the_login_where_the_user_keeps_it() {
    for (text, option) in [
        ("cli_auth_credentials_store = \"keyring\"", Some("keyring")),
        ("cli_auth_credentials_store = \"auto\"\nx = 1", Some("auto")),
        ("cli_auth_credentials_store = \"no such place\"", None),
        ("cli_auth_credentials_store = 1", None),
        ("model = \"gpt-9\"", None),
    ] {
        let fake = Fake::new(Kind::Codex);
        fake.put(".codex/config.toml", text);

        ask(&fake).await.expect("should answer");
        crate::ai::status(&fake.host(), &fake.choice()).await;

        let option = option.map(|place| format!("--config=cli_auth_credentials_store=\"{place}\""));
        let given = fake.get("args-1");
        let given = given.lines().find(|line| line.contains("credentials"));
        assert_eq!(given, option.as_deref(), "{text}");
        let questions = fake.get("questions");
        let mut questions = questions.lines();
        let asked = questions.find(|line| line.starts_with("login status"));
        let expected = option.map_or("login status".into(), |option| {
            format!("login status {option}")
        });
        assert_eq!(asked, Some(expected.as_str()));
        assert!(!fake.get("args-1").contains("gpt-9"));
    }
}

/// It says the same twice, and only the second one is an end.
#[tokio::test]
async fn an_error_counts_also_without_the_end_of_the_turn() {
    let fake = Fake::new(Kind::Codex);
    let message = "Your access token could not be refreshed.";
    let event = json!({"type": "error", "message": message});
    fake.set("output", &format!("{event}\n"));
    fake.set("code", "1");

    let error = ask(&fake).await.expect_err("failed");

    assert_eq!(error, fake.not_logged_in(Vec::new()));
}
