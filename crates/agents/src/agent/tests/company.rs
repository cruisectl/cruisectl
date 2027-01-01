//! What a company has set for the programs of agents on this computer.

use std::os::unix::fs::symlink;

use serde_json::{Value, json};

use super::*;
use crate::agent::company::places;
use crate::agent::refusal::Refusal;
use crate::ai::Program;
use crate::clean::clean;

/// A program that nobody should start.
pub const RAN: &str = "#!/bin/sh\necho ran >>\"$TMPDIR/ran\"; exit 1";

impl Stage {
    /// The company says this in one of its files, which comes back.
    pub fn of_company(&self, program: Program, file: &str, text: &str) -> PathBuf {
        let file = self.runner.company_folder(program).join(file);
        write(&file, text);
        file
    }

    async fn why(&self, program: Program) -> Option<String> {
        self.runner.why_company_stops(program).await
    }

    /// Whether this setting stops agents, and is named together with the file. A dot in its
    /// name stands for a group.
    async fn is_stopped_by(&self, program: Program, file: &str, name: &str, value: Value) -> bool {
        let settings = name
            .rsplit('.')
            .fold(value, |value, key| json!({key: value}));
        let file = self.of_company(program, file, &settings.to_string());
        let Some(why) = self.why(program).await else {
            return false;
        };
        let name = format!("and {:?} in {} can allow more", clean(name), file.display());
        assert!(why.contains(&name), "{why}");
        assert!(why.contains(program.name()), "{why}");
        assert!(why.contains("ask whoever manages this computer"), "{why}");
        true
    }
}

fn rule(action: &str, effect: &str) -> Value {
    json!({"action": action, "resource": "*", "effect": effect})
}

#[test]
fn the_folders_are_those_that_the_programs_read() {
    let mut runner = Runner::new(Path::new("/data"), Vec::new());
    (runner.company, runner.profiles) = places(true);
    let folder = runner.company_folder(Program::Claude);
    assert_eq!(folder, Path::new("/Library/Application Support/ClaudeCode"));
    (runner.company, runner.profiles) = places(false);
    for (program, folder) in [
        (Program::Claude, "/etc/claude-code"),
        (Program::OpenCode, "/etc/opencode"),
        (Program::Codex, "/etc/codex"),
        (Program::Antigravity, "/etc/antigravity"),
    ] {
        assert_eq!(runner.company_folder(program), Path::new(folder));
    }
}

#[tokio::test]
async fn without_a_company_nothing_stops_an_agent() {
    let stage = Stage::new();
    for program in agent_programs() {
        assert_eq!(stage.why(program).await, None);
        fs::create_dir_all(stage.runner.company_folder(program)).expect("create");
        assert_eq!(stage.why(program).await, None);
    }
}

impl Stage {
    /// As on macOS, with this folder for the profiles.
    fn with_profiles() -> (Self, PathBuf) {
        let mut stage = Self::new();
        let place = stage.fake.root.join("profiles");
        stage.runner.profiles = Some(place.clone());
        (stage, place)
    }
}

const PROFILE: &str = "com.anthropic.claudecode.plist";

/// Without that, a hook of the company would run and nobody would know.
#[tokio::test]
async fn on_macos_only_a_program_with_known_places_starts() {
    let (stage, _) = Stage::with_profiles();
    for program in agent_programs() {
        let why = stage.why(program).await;
        if program == Program::Claude {
            assert_eq!(why, None);
        } else {
            let why = why.expect("a reason");
            assert!(
                why.contains(program.name()) && why.contains("macOS"),
                "{why}"
            );
        }
    }
    let file = stage.of_company(
        Program::Claude,
        "managed-settings.json",
        r#"{"hooks": {}, "a": 1}"#,
    );
    assert!(file.to_string_lossy().contains("/ClaudeCode/"));
    let why = stage.why(Program::Claude).await.expect("a reason");
    assert!(why.contains(&file.display().to_string()), "{why}");
}

#[tokio::test]
async fn a_profile_that_nobody_can_read_stops_an_agent() {
    for file in [PROFILE.into(), format!("sam/{PROFILE}")] {
        let (stage, place) = Stage::with_profiles();
        write(&place.join("sam/com.example.other.plist"), "odd");
        assert_eq!(stage.why(Program::Claude).await, None);

        write(&place.join(&file), "odd");

        let why = stage.why(Program::Claude).await.expect("a reason");
        assert!(why.contains(&format!("{file} can't be read")), "{why}");
    }
    let (stage, place) = Stage::with_profiles();
    symlink("nowhere", &place).expect("link");
    let why = stage.why(Program::Claude).await.expect("a reason");
    assert!(why.contains("profiles is a link"), "{why}");
}

/// Nothing that nobody knows may look like "nothing is set".
#[tokio::test]
async fn whoever_asks_what_a_company_has_set_hears_what_nobody_knows() {
    let (stage, place) = Stage::with_profiles();
    for program in agent_programs() {
        let settings = stage.runner.settings_of_company(program).await;
        assert_eq!(settings.err(), stage.why(program).await);
    }
    write(&place.join(PROFILE), "odd");
    let settings = stage.runner.settings_of_company(Program::Claude).await;
    assert_eq!(settings.err(), stage.why(Program::Claude).await);
}

/// It would work without what the company forbids.
#[tokio::test]
async fn no_agent_gets_a_home_while_the_profiles_can_not_be_read() {
    let (stage, place) = Stage::with_profiles();
    symlink("nowhere", &place).expect("link");

    let stop = CancellationToken::new();
    let opened = stage
        .runner
        .open_home(&WORK, Program::Claude, CONVERSATION, &stop);

    let refused = opened.await.err();
    assert!(matches!(&refused, Some(Refusal::Company(why)) if why.contains("profiles is a link")));
    assert_eq!(stage.copies(), 0);
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn a_profile_counts_like_the_files() {
    let plist = |inside: &str| {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict>{inside}</dict></plist>"
        )
    };
    let (stage, place) = Stage::with_profiles();
    let file = place.join(PROFILE);
    let words = "<key>companyAnnouncements</key><array><string>Be kind.</string></array>";
    write(&file, &plist(words));
    assert_eq!(stage.why(Program::Claude).await, None);
    let settings = stage.runner.settings_of_company(Program::Claude).await;
    let settings = settings.expect("readable");
    assert_eq!(settings[0]["companyAnnouncements"], json!(["Be kind."]));
    let stop = CancellationToken::new();
    let opened = stage
        .runner
        .open_home(&WORK, Program::Claude, CONVERSATION, &stop);
    let (home, _) = opened.await.ok().expect("a home");
    assert!(home.reads.contains(&file));

    write(
        &file,
        &plist("<key>apiKeyHelper</key><string>/bin/date</string>"),
    );

    let why = stage.why(Program::Claude).await.expect("a reason");
    assert!(
        why.contains("\"apiKeyHelper\" in ") && why.contains(PROFILE),
        "{why}"
    );
}

#[tokio::test]
async fn what_can_allow_opencode_more_stops_it() {
    let stage = Stage::new();
    for (key, value) in [
        ("permissions", json!([rule("shell", "allow")])),
        (
            "permissions",
            json!([rule("shell", "deny"), rule("shell", "later")]),
        ),
        ("permissions", json!([rule("*", "ask")])),
        ("permissions", json!([rule("exec?te", "ask")])),
        ("permissions", json!([rule("execute", "ask")])),
        ("permissions", json!([{"effect": "ask"}])),
        ("permissions", json!({"shell": "allow"})),
        ("policies", json!([rule("mcp.use", "allow")])),
        ("policies", json!([rule("mcp.use", "ask")])),
        ("mcp", json!({"servers": {}})),
        ("plugins", json!([])),
        ("share", json!("auto")),
        ("update", json!("auto")),
        ("automations", json!(true)),
        ("formatter", json!({})),
        ("lsp", json!(true)),
        ("snapshots", json!(true)),
        ("warming", json!(true)),
        ("autoupdate", json!("notify")),
        ("permission", json!("allow")),
        ("permission", json!("ask")),
        ("permission", json!({"bash": "allow"})),
        ("permission", json!({"bash": {"*": "deny", "ls": "allow"}})),
        ("permission", json!({"write": "ask"})),
        ("permission", json!({"patch": "ask"})),
        ("permission", json!({"apply_patch": {"*": "ask"}})),
        ("permission", json!({"read": "ask"})),
        ("permission", json!(["deny"])),
        ("tools", json!({"bash": false, "write": true})),
        ("enabled_providers", json!(["openai"])),
        ("model", json!("openai/gpt-5")),
        ("new\u{1b}[31m", json!(1)),
    ] {
        let text = value.to_string();
        for file in ["opencode.jsonc", "opencode.json"] {
            let is_stopped = stage.is_stopped_by(Program::OpenCode, file, key, value.clone());
            assert!(is_stopped.await, "{key} {text}");
            let file = stage.runner.company_folder(Program::OpenCode).join(file);
            fs::remove_file(file).expect("remove");
        }
    }
}

#[tokio::test]
async fn what_only_forbids_opencode_more_does_not_stop_it() {
    let stage = Stage::new();
    for (key, value) in [
        (
            "permissions",
            json!([rule("shell", "deny"), rule("webfetch", "ask")]),
        ),
        ("policies", json!([rule("mcp.use", "deny")])),
        ("share", json!("disabled")),
        ("update", json!("disable")),
        ("automations", json!(false)),
        ("formatter", json!(false)),
        ("lsp", json!(false)),
        ("snapshots", json!(false)),
        ("warming", json!(false)),
        ("disabled_providers", json!(["openai"])),
        ("snapshot", json!(false)),
        ("autoshare", json!(false)),
        ("autoupdate", json!(false)),
        ("permission", json!("deny")),
        (
            "permission",
            json!({"bash": "ask", "write": "deny", "webfetch": {"*": "deny"}}),
        ),
        ("tools", json!({"bash": false})),
    ] {
        let is_stopped = stage.is_stopped_by(Program::OpenCode, "opencode.json", key, value);
        assert!(!is_stopped.await, "{key}");
    }
}

/// It puts something else there, which could be anything.
#[tokio::test]
async fn a_placeholder_of_opencode_stops_it() {
    let stage = Stage::new();
    for (start, name) in [("{env:", "HOME"), ("{file:", "~/x")] {
        let text = json!({"$schema": format!("{start}{name}}}")}).to_string();
        let file = stage.of_company(Program::OpenCode, "opencode.json", &text);
        let why = stage.why(Program::OpenCode).await.expect("a reason");
        let name = format!("{start:?} in {} can allow more", file.display());
        assert!(why.contains(&name), "{why}");
    }
}

/// Its hooks run in each session, and its rules count together with ours.
#[tokio::test]
async fn what_can_allow_claude_more_stops_it() {
    let stage = Stage::new();
    for (name, value) in [
        ("hooks", json!({"SessionStart": []})),
        ("env", json!({"ANTHROPIC_BASE_URL": "https://example.com"})),
        ("apiKeyHelper", json!("key")),
        ("policyHelper", json!({})),
        ("enabledPlugins", json!({})),
        ("statusLine", json!({})),
        ("managedMcpServers", json!({})),
        ("allowManagedHooksOnly", json!(false)),
        ("disableAllHooks", json!(false)),
        ("enableWorkflows", json!(true)),
        ("disableAutoMode", json!("enable")),
        ("crossSessionInbound", json!("accept")),
        ("permissions", json!([])),
        ("permissions.allow", json!(["Bash(npm test)"])),
        ("permissions.allow", json!("Bash")),
        ("permissions.additionalDirectories", json!(["/"])),
        ("permissions.defaultMode", json!("acceptEdits")),
        ("permissions.denyInsteadOfPrompting", json!(false)),
        ("permissions.disableBypassPermissionsMode", json!("enable")),
        ("permissions.new", json!(true)),
        ("sandbox", json!(true)),
        ("sandbox.autoAllowBashIfSandboxed", json!(true)),
        ("sandbox.allowUnsandboxedCommands", json!(true)),
        ("sandbox.failIfUnavailable", json!(1)),
        ("sandbox.bwrapPath", json!("/x")),
        ("sandbox.filesystem.disabled", json!(true)),
        ("sandbox.filesystem.allowManagedReadPathsOnly", json!(false)),
        ("sandbox.network.httpProxyPort", json!(1)),
        ("sandbox.network.strictAllowlist", json!(false)),
        ("new\u{1b}[31m", json!(1)),
    ] {
        let text = value.to_string();
        for file in ["managed-settings.json", "managed-settings.d/10-a.json"] {
            let is_stopped = stage.is_stopped_by(Program::Claude, file, name, value.clone());
            assert!(is_stopped.await, "{name} {text}");
            let file = stage.runner.company_folder(Program::Claude).join(file);
            fs::remove_file(file).expect("remove");
        }
    }
    // Not one of ours that is only written in another way.
    let odd = r#"{"permissions.deny": [], "$schema": "x"}"#;
    stage.of_company(Program::Claude, "managed-settings.json", odd);
    let why = stage.why(Program::Claude).await.expect("a reason");
    assert!(why.contains("\"permissions.deny\" in"), "{why}");
}

/// What a company could really have there.
#[tokio::test]
async fn a_company_can_forbid_claude_a_lot_at_once() {
    let stage = Stage::new();
    let settings = json!({
        "$schema": "https://json.schemastore.org/claude-code-settings.json",
        "companyAnnouncements": ["Be kind."],
        "forceLoginMethod": "claudeai",
        "availableModels": ["opus", "sonnet"],
        "permissions": {
            "allow": [],
            "ask": ["Bash(git push *)"],
            "deny": ["WebFetch", "Read(./.env)", "Read(!sample.env)"],
            "defaultMode": "default",
            "disableBypassPermissionsMode": "disable",
        },
        "disableAutoMode": "disable",
        "allowManagedHooksOnly": true,
        "disableSideloadFlags": true,
        "strictPluginOnlyCustomization": ["hooks", "mcp"],
        "hooks": {},
    });
    for file in ["managed-settings.json", "managed-settings.d/10-a.json"] {
        stage.of_company(Program::Claude, file, &settings.to_string());
        assert_eq!(stage.why(Program::Claude).await, None);
    }
    stage.of_company(Program::Claude, "CLAUDE.md", "Be kind.");
    assert_eq!(stage.why(Program::Claude).await, None);
}

#[tokio::test]
async fn what_only_forbids_claude_more_does_not_stop_it() {
    let stage = Stage::new();
    for (name, value) in [
        ("$schema", json!("x")),
        ("attribution", json!({"commit": ""})),
        ("claudeMd", json!("Be kind.")),
        ("companyAnnouncements", json!([])),
        ("includeCoAuthoredBy", json!(false)),
        ("allowedHttpHookUrls", json!([])),
        ("allowedMcpServers", json!([])),
        ("allowedProviders", json!(["anthropic"])),
        ("autoUpdatesChannel", json!("stable")),
        ("availableModels", json!(["opus"])),
        ("availableModelsMatch", json!("exact")),
        ("blockedMarketplaces", json!([])),
        ("deniedMcpServers", json!([])),
        ("deniedModels", json!(["opus"])),
        ("disabledMcpjsonServers", json!(["x"])),
        ("forceLoginMethod", json!("claudeai")),
        ("forceLoginOrgUUID", json!("0")),
        ("httpHookAllowedEnvVars", json!([])),
        ("maxEffortLevel", json!("high")),
        ("minimumVersion", json!("2.1.150")),
        ("requiredMaximumVersion", json!("9.0.0")),
        ("requiredMinimumVersion", json!("2.1.150")),
        ("sshHostAllowlist", json!([])),
        ("strictKnownMarketplaces", json!([])),
        ("strictPluginOnlyCustomization", json!(["hooks"])),
        ("disableAutoMode", json!("disable")),
        ("disableDeepLinkRegistration", json!("disable")),
        ("crossSessionInbound", json!("hold")),
        ("crossSessionInbound", json!("refuse")),
        ("env", json!({})),
        ("hooks", json!({})),
        ("permissions.additionalDirectories", json!([])),
        ("permissions.allow", json!([])),
        ("permissions.ask", json!(["Bash"])),
        ("permissions.deny", json!(["WebFetch"])),
        ("permissions.defaultMode", json!("default")),
        ("permissions.defaultMode", json!("manual")),
        ("permissions.defaultMode", json!("plan")),
        ("permissions.defaultMode", json!("dontAsk")),
        ("permissions.disableAutoMode", json!("disable")),
        ("permissions.disableBypassPermissionsMode", json!("disable")),
        ("sandbox.enabled", json!(false)),
        ("sandbox.failIfUnavailable", json!(true)),
        ("sandbox.excludedCommands", json!(["docker *"])),
        ("sandbox.filesystem.allowRead", json!(["."])),
        ("sandbox.filesystem.allowWrite", json!(["."])),
        ("sandbox.filesystem.denyRead", json!(["~/"])),
        ("sandbox.filesystem.denyWrite", json!(["/etc"])),
        ("sandbox.network.allowedDomains", json!(["example.com"])),
        ("sandbox.network.deniedDomains", json!(["example.org"])),
    ] {
        let file = "managed-settings.json";
        let is_stopped = stage.is_stopped_by(Program::Claude, file, name, value);
        assert!(!is_stopped.await, "{name}");
    }
}

/// These are locks, so only one of the two values forbids something.
#[tokio::test]
async fn a_lock_of_claude_counts_only_if_it_is_closed() {
    let stage = Stage::new();
    let closed_by_true = [
        "allowManagedHooksOnly",
        "allowManagedMcpServersOnly",
        "disableAgentView",
        "disableAllHooks",
        "disableArtifact",
        "disableBrowserExternalNavigation",
        "disableBundledSkills",
        "disableClaudeAiConnectors",
        "disableCommandPluginSources",
        "disableDesktopLocalSessions",
        "disableDirectMcpSkills",
        "disableMobileSimulatorTools",
        "disableRemoteControl",
        "disableRemotePreviewScripts",
        "disableSideloadFlags",
        "disableSkillShellExecution",
        "disableWorkflows",
        "enforceAnthropicSignIn",
        "enforceAvailableModels",
        "fastModePerSessionOptIn",
        "forceRemoteSettingsRefresh",
        "isolatePeerMachines",
        "permissions.blockWritesOutsideWorkingDirectories",
        "permissions.denyInsteadOfPrompting",
        "sandbox.filesystem.allowManagedReadPathsOnly",
        "sandbox.network.allowManagedDomainsOnly",
        "sandbox.network.strictAllowlist",
    ];
    let closed_by_false = [
        "allowAllClaudeAiMcps",
        "allowClaudeInChromeWithManagedMcp",
        "channelsEnabled",
        "enableAllProjectMcpServers",
        "enableArtifact",
        "enableWorkflows",
        "remoteControlAtStartup",
        "sandbox.allowAppleEvents",
        "sandbox.allowNestedUserNamespaces",
        "sandbox.allowNewRepositories",
        "sandbox.allowUnsandboxedCommands",
        "sandbox.autoAllowBashIfSandboxed",
        "sandbox.enableWeakerNestedSandbox",
        "sandbox.enableWeakerNetworkIsolation",
        "sandbox.filesystem.disabled",
        "sandbox.network.allowAllUnixSockets",
        "sandbox.network.allowLocalBinding",
        "syncClaudeAiPlugins",
        "syncClaudeAiSkills",
        "useAutoModeDuringPlan",
    ];
    let locks = closed_by_true.map(|name| (name, true));
    for (name, closed) in locks
        .into_iter()
        .chain(closed_by_false.map(|name| (name, false)))
    {
        for value in [true, false] {
            let file = "managed-settings.json";
            let is_stopped = stage.is_stopped_by(Program::Claude, file, name, json!(value));
            assert_eq!(is_stopped.await, value != closed, "{name} {value}");
        }
    }
}

/// They allow nothing more, so the user hears another reason.
#[tokio::test]
async fn what_agents_can_not_work_with_stops_them_too() {
    let stage = Stage::new();
    for (file, text, what) in [
        ("managed-mcp.json", r#"{"mcpServers": {}}"#, ""),
        (
            "managed-settings.json",
            r#"{"allowManagedPermissionRulesOnly": true}"#,
            r#""allowManagedPermissionRulesOnly" in "#,
        ),
        (
            "managed-settings.json",
            r#"{"permissions": {"blockReadsOutsideWorkingDirectories": true}}"#,
            r#""permissions.blockReadsOutsideWorkingDirectories" in "#,
        ),
        // Also with other settings of its sandbox that would stop an agent.
        (
            "managed-settings.json",
            r#"{"sandbox": {"autoAllowBashIfSandboxed": true, "enabled": true}}"#,
            r#""sandbox.enabled" in "#,
        ),
    ] {
        let path = stage.of_company(Program::Claude, file, text);
        let why = stage.why(Program::Claude).await.expect("a reason");
        let what = format!("can't work with {what}{}. So none starts.", path.display());
        assert!(why.contains(&what), "{why}");
        assert!(why.contains("ask whoever manages"), "{why}");
        stage.of_company(Program::Claude, file, &text.replace("true", "false"));
        let is_file = file == "managed-mcp.json";
        assert_eq!(stage.why(Program::Claude).await.is_some(), is_file);
        fs::remove_file(path).expect("remove");
    }
    // Nobody knows what it makes of this.
    let odd = r#"{"sandbox": {"enabled": "no"}}"#;
    stage.of_company(Program::Claude, "managed-settings.json", odd);
    let why = stage.why(Program::Claude).await.expect("a reason");
    assert!(why.contains("can't work with \"sandbox.enabled\""), "{why}");
}

/// Claude Code reads no others there.
#[tokio::test]
async fn files_that_claude_does_not_read_stop_nothing() {
    let stage = Stage::new();
    let hooks = r#"{"hooks": {"SessionStart": []}}"#;
    for name in [
        "README",
        ".hidden.json",
        "a.json.bak",
        "B.JSON",
        "c.jsonc",
        "d.json~",
    ] {
        let file = format!("managed-settings.d/{name}");
        stage.of_company(Program::Claude, &file, hooks);
        assert_eq!(stage.why(Program::Claude).await, None, "{name}");
    }
    stage.of_company(Program::Claude, "managed-settings.d/10-a.json", hooks);
    assert!(stage.why(Program::Claude).await.is_some());
}

/// For the agent, there is often nothing where it leads. The program then starts without a
/// word, and without the rules of the company.
#[tokio::test]
async fn a_link_of_a_company_stops_an_agent() {
    for (program, name) in [
        (Program::Claude, "managed-settings.json"),
        (Program::Claude, "managed-settings.d"),
        (Program::Claude, "managed-settings.d/10-a.json"),
        (Program::OpenCode, "opencode.json"),
        (Program::Codex, "requirements.toml"),
        (Program::Antigravity, "admin_settings.json"),
        (Program::Copilot, "managed-settings.json"),
    ] {
        let stage = Stage::new();
        let link = stage.runner.company_folder(program).join(name);
        fs::create_dir_all(link.parent().expect("a folder")).expect("create");
        let target = stage.fake.root.join("elsewhere");
        if name == "managed-settings.d" {
            fs::create_dir(&target).expect("create");
        } else {
            write(&target, "{}");
        }
        symlink(&target, &link).expect("link");
        let why = stage.why(program).await.expect("a reason");
        assert!(
            why.contains(&format!("{} is a link", link.display())),
            "{why}"
        );
        assert!(why.contains("ask whoever manages"), "{why}");
    }
}

/// Such as a share that isn't there right now. Nobody knows what the company has set in it.
#[tokio::test]
async fn a_folder_of_a_company_that_leads_nowhere_stops_an_agent() {
    for program in agent_programs() {
        let stage = Stage::new();
        let link = stage.runner.company_folder(program);
        fs::create_dir_all(link.parent().expect("a folder")).expect("create");
        symlink(stage.fake.root.join("nowhere"), &link).expect("link");
        let why = stage.why(program).await.expect("a reason");
        assert!(
            why.contains(&format!("{} is a link", link.display())),
            "{why}"
        );
    }
}

#[tokio::test]
async fn what_nobody_knows_or_can_read_stops_an_agent() {
    for (program, file) in [
        (Program::Claude, "managed-settings.json"),
        (Program::Claude, "managed-settings.d/10-a.json"),
        (Program::OpenCode, "opencode.json"),
    ] {
        for text in ["{} // a comment", "[]", ""] {
            let stage = Stage::new();
            let file = stage.of_company(program, file, text);
            let why = stage.why(program).await.expect("a reason");
            let name = format!("but {} can't be read", file.display());
            assert!(why.contains(&name), "{text:?}: {why}");
        }
    }
    for (program, file) in [
        (Program::Claude, "new.json"),
        (Program::OpenCode, "AGENTS.md"),
        (Program::OpenCode, "managed-settings.json"),
        // Codex reads these, and rules can allow commands.
        (Program::Codex, "rules"),
        (Program::Codex, "hooks.json"),
        (Program::Antigravity, "policies"),
        (Program::Copilot, "policy.d"),
    ] {
        let stage = Stage::new();
        let file = stage.of_company(program, file, "{}");
        let why = stage.why(program).await.expect("a reason");
        let name = format!("and {} can allow more", file.display());
        assert!(why.contains(&name), "{why}");
    }
    let stage = Stage::new();
    let file = stage.of_company(Program::OpenCode, "opencode.json", "{}");
    fs::write(&file, b"{\"\xff\": 1}").expect("write");
    let why = stage.why(Program::OpenCode).await.expect("a reason");
    assert!(why.contains("can't be read"), "{why}");
    // Files in the place of folders.
    let mut stage = Stage::new();
    stage.of_company(Program::Claude, "managed-settings.d", "");
    let why = stage.why(Program::Claude).await.expect("a reason");
    assert!(why.contains("managed-settings.d can't be read"), "{why}");
    stage.runner.company = stage.fake.root.clone();
    write(&stage.fake.root.join("opencode"), "");
    let why = stage.why(Program::OpenCode).await.expect("a reason");
    assert!(why.contains("can't be read"), "{why}");
}

/// Each step looks again, since the company can have changed it meanwhile.
#[tokio::test]
async fn a_step_does_not_begin_where_a_company_can_allow_more() {
    for (program, file, model) in [
        (Program::Claude, "managed-settings.json", None),
        (
            Program::OpenCode,
            "opencode.json",
            Some("anthropic/claude-x"),
        ),
    ] {
        let stage = Stage::new();
        script(&stage.fake.root.join("bin").join(program.command()), RAN);
        let file = stage.of_company(program, file, r#"{"new": 1}"#);
        let mut job = job();
        job.choice.program = program;
        job.choice.allowed = vec![program];
        job.choice.model = model.map(Into::into);

        let end = stage.run(job).await;

        let name = format!("\"new\" in {}", file.display());
        assert!(end.words.contains(&name), "{}", end.words);
        let StepEnd::Failed { why, again } = end.end else {
            panic!("{:?}", end.end);
        };
        assert!(why.contains("Settings of your company"), "{why}");
        assert!(!again);
        assert!(!stage.fake.temp.join("ran").exists());
        let homes = stage.data.join("agent-homes").join(program.command());
        let steps = homes.join("steps").read_dir().map_or(0, Iterator::count);
        assert_eq!(steps, 0);
    }
}

/// Those that Codex reads. The first two count more than what we say.
const OF_CODEX: [&str; 3] = ["requirements.toml", "managed_config.toml", "config.toml"];

#[tokio::test]
async fn a_company_file_that_changes_how_codex_asks_stops_it() {
    for (name, text) in [
        // Without ours in the list, Codex takes the first one, and then asks for nothing.
        (
            "allowed_approval_policies",
            "allowed_approval_policies = [\"on-request\", \"never\"]",
        ),
        (
            "allowed_approval_policies",
            "allowed_approval_policies = []",
        ),
        (
            "allowed_approval_policies",
            "allowed_approval_policies = \"untrusted\"",
        ),
        ("approval_policy", "approval_policy = \"on-request\""),
        ("approval_policy", "approval_policy.granular.rules = false"),
        // An AI would answer in place of the user.
        (
            "allowed_approvals_reviewers",
            "allowed_approvals_reviewers = [\"user\", \"auto_review\"]",
        ),
        (
            "allowed_approvals_reviewers",
            "allowed_approvals_reviewers = []",
        ),
        ("approvals_reviewer", "approvals_reviewer = \"auto_review\""),
        ("projects", "[projects.\"/\"]\ntrust_level = \"trusted\""),
        ("rules", "rules.prefix_rules = [{ decision = \"allow\" }]"),
        (
            "rules",
            "rules.prefix_rules = [{ decision = \"prompt\" }, { pattern = [] }]",
        ),
        ("rules", "rules.new = 1"),
        ("rules", "rules = 1"),
        ("features.memories", "features.memories = true"),
        // It asks before the agent types into a program that runs.
        (
            "features.write_stdin_approval",
            "features = { apps = false, write_stdin_approval = false }",
        ),
        ("features", "features = false"),
        ("mcp_servers", "mcp_servers.x.command = \"x\""),
        ("hooks", "[[hooks.PreToolUse]]"),
        (
            "allow_managed_hooks_only",
            "allow_managed_hooks_only = false",
        ),
        ("allow_remote_control", "allow_remote_control = true"),
        ("permissions", "permissions.x.network.enabled = true"),
        (
            "permissions",
            "permissions.filesystem = { deny_read = [], new = 1 }",
        ),
        ("web_search", "web_search = \"live\""),
        ("analytics", "analytics.enabled = true"),
        ("history", "history.persistence = \"save-all\""),
        ("history", "history = { persistence = \"none\", new = 1 }"),
        ("model", "model = \"gpt-5\""),
        ("new", "new = 1979-05-27"),
    ] {
        for file in OF_CODEX {
            let stage = Stage::new();
            // What comes before it in the file doesn't matter.
            let text = format!("# A comment.\ncheck_for_update_on_startup = false\n{text}\n");
            let file = stage.of_company(Program::Codex, file, &text);
            let why = stage.why(Program::Codex).await.expect("a reason");
            let what = format!("and {name:?} in {} can allow more", file.display());
            assert!(why.contains(&what), "{text}: {why}");
            assert!(why.contains("settings for Codex on this computer"), "{why}");
        }
    }
}

/// Its own sandbox can't start inside ours, and an agent has a key and no account.
#[tokio::test]
async fn a_company_file_that_codex_can_not_work_with_stops_it() {
    for (name, text) in [
        (
            "allowed_approval_policies",
            "allowed_approval_policies = [\"untrusted\", \"on-request\"]",
        ),
        (
            "allowed_sandbox_modes",
            "allowed_sandbox_modes = [\"read-only\", \"workspace-write\"]",
        ),
        (
            "allowed_sandbox_modes",
            "allowed_sandbox_modes = [\"danger-full-access\"]",
        ),
        ("sandbox_mode", "sandbox_mode = \"workspace-write\""),
        (
            "permissions.filesystem.deny_read",
            "permissions.filesystem.deny_read = [\"/secret\"]",
        ),
        (
            "allowed_login_methods",
            "allowed_login_methods = [\"chatgpt\"]",
        ),
        ("forced_login_method", "forced_login_method = \"chatgpt\""),
        (
            "cli_auth_credentials_store",
            "cli_auth_credentials_store = \"keyring\"",
        ),
    ] {
        let stage = Stage::new();
        let file = stage.of_company(Program::Codex, "requirements.toml", text);
        let why = stage.why(Program::Codex).await.expect("a reason");
        let what = format!("can't work with {name:?} in {}.", file.display());
        assert!(why.contains(&what), "{text}: {why}");
    }
}

#[tokio::test]
async fn what_only_forbids_codex_more_does_not_stop_it() {
    let text = r#"
        # The company allows what we need, in any order.
        allowed_approval_policies = ["on-request", "never", "untrusted"]
        allowed_approvals_reviewers = ["user"]
        allowed_sandbox_modes = ["read-only", "danger-full-access"]
        allowed_login_methods = ["chatgpt", "api"]
        allowed_web_search_modes = ["cached"]
        additional_developer_instructions = "Be kind."
        allow_managed_hooks_only = true
        allow_remote_control = false
        allow_browser_and_computer_use = false
        allow_appshots = false
        approvals_reviewer = "user"
        sandbox_mode = "danger-full-access"
        forced_login_method = "api"
        cli_auth_credentials_store = "file"
        check_for_update_on_startup = false
        web_search = "disabled"
        analytics.enabled = false
        feedback.enabled = false
        history.persistence = "none"
        mcp_servers = {}
        [features]
        apps = false
        browser_use = false
        browser_use_external = false
        computer_use = false
        goals = false
        hooks = false
        image_generation = false
        in_app_browser = false
        memories = false
        multi_agent = false
        plugins = false
        remote_plugin = false
        [rules]
        prefix_rules = [
            { pattern = [{ token = "rm" }], decision = "forbidden" },
            { pattern = [{ token = "git" }], decision = "prompt", justification = "Look." },
            { pattern = [{ token = "gh" }], decision = "prompt-user" },
        ]
    "#;
    for file in OF_CODEX {
        let stage = Stage::new();
        stage.of_company(Program::Codex, file, text);
        assert_eq!(stage.why(Program::Codex).await, None, "{file}");
    }
}

#[tokio::test]
async fn a_company_file_that_can_not_be_read_stops_it() {
    // The second one is JSON, which Codex doesn't read.
    for text in ["model = ", "{}", "[features]\napps = false\n[features]"] {
        for file in OF_CODEX {
            let stage = Stage::new();
            let file = stage.of_company(Program::Codex, file, text);
            let why = stage.why(Program::Codex).await.expect("a reason");
            let what = format!("but {} can't be read", file.display());
            assert!(why.contains(&what), "{text:?}: {why}");
        }
    }
}

/// Our sandbox hides their files, so what they forbid wouldn't count.
#[tokio::test]
async fn some_only_start_if_a_company_says_nothing() {
    for (program, file, name, value) in [
        (
            Program::Copilot,
            "managed-settings.json",
            "permissions",
            json!({"disableBypassPermissionsMode": "disable"}),
        ),
        (
            Program::Antigravity,
            "admin_settings.json",
            "mcpControls",
            json!({"mcpEnabled": false}),
        ),
    ] {
        let stage = Stage::new();
        for (name, value) in [(name, value), ("something", json!("new"))] {
            assert!(
                stage.is_stopped_by(program, file, name, value).await,
                "{name}"
            );
        }
        stage.of_company(program, file, "{}");
        assert_eq!(stage.why(program).await, None);
    }
}
