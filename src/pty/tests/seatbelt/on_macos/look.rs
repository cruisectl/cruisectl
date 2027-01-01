//! Only a look, never merged.

use std::fmt::Write as _;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::*;

const LOGIN: &str =
    "(global-name \"com.apple.SecurityServer\") (global-name-prefix \"com.apple.securityd\")";

/// What it says, and whether it had to be ended.
fn run(command: &mut Command, seconds: u64) -> String {
    let out = tempfile::NamedTempFile::new().expect("file");
    let again = || out.reopen().expect("file");
    command
        .stdin(Stdio::null())
        .stdout(again())
        .stderr(again())
        .process_group(0);
    let start = Instant::now();
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => return format!("no start: {error}"),
    };
    let end = loop {
        if let Some(status) = child.try_wait().expect("wait") {
            break status.to_string();
        }
        if start.elapsed() > Duration::from_secs(seconds) {
            let agent = Command::new("/bin/sh")
                .args([
                    "-c",
                    "ps -axo pid,user,command | grep -iE 'SecurityAgent|authd' | grep -v grep",
                ])
                .output();
            let agent = String::from_utf8_lossy(&agent.expect("ps").stdout).into_owned();
            let _ = Command::new("/bin/kill")
                .args(["-9", &format!("-{}", child.id())])
                .status();
            let _ = child.wait();
            break format!("HANGS, ended after {seconds} s; seen: {agent}");
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let said = fs::read_to_string(out.path()).unwrap_or_default();
    format!(
        "{end} in {:?}\n    {}",
        start.elapsed(),
        said.trim().replace('\n', "\n    ")
    )
}

fn sh(script: &str) -> Command {
    let mut command = Command::new("/bin/sh");
    command.args(["-c", script]);
    command
}

#[test]
#[ignore = "only a look"]
fn look_at_the_keychain() {
    assert!(std::env::var_os("GITHUB_ACTIONS").is_some(), "only there");
    let site = Site::new();
    let dir = site.path("temp");
    let d = dir.display().to_string();
    fs::write(dir.join("add.c"), r#"
#include <Security/Security.h>
#include <stdio.h>
int main(int n, char **v) {
  OSStatus s = SecKeychainAddGenericPassword(NULL, 7, "made-up", (UInt32)strlen(v[1]), v[1], 7, "made-up", NULL);
  printf("old way %d\n", (int)s); fflush(stdout);
  CFStringRef name = CFStringCreateWithCString(NULL, v[1], kCFStringEncodingUTF8);
  CFDataRef data = CFDataCreate(NULL, (const UInt8*)"made-up", 7);
  const void *k[] = {kSecClass, kSecAttrService, kSecAttrAccount, kSecValueData};
  const void *w[] = {kSecClassGenericPassword, name, name, data};
  CFDictionaryRef q = CFDictionaryCreate(NULL, k, w, 4, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
  printf("new way %d\n", (int)SecItemAdd(q, NULL));
  return 0; }
"#).expect("write");
    let mut told = String::new();
    let mut say = |name: &str, text: String| writeln!(told, "== {name}\n  {text}").expect("say");
    say(
        "cc",
        run(
            &mut sh(&format!(
                "cd '{d}' && cc -w add.c -o add -framework Security -framework CoreFoundation"
            )),
            90,
        ),
    );
    say(
        "fetch",
        run(
            &mut sh(&format!(
                "cd '{d}' && curl -sfL https://registry.npmjs.org/@anthropic-ai/claude-code-darwin-arm64/-/claude-code-darwin-arm64-2.1.352.tgz | tar xz && ls -l package && package/claude --version"
            )),
            200,
        ),
    );
    let state = "security default-keychain; security list-keychains; ls ~/Library/Keychains";
    say("before", run(&mut sh(state), 20));
    let authd = "(global-name \"com.apple.authd\")";
    let no_tool = "(deny process-exec (literal \"/usr/bin/security\"))";
    let all = [
        ("nothing", String::new()),
        (
            "authd and no tool",
            format!("(deny mach-lookup {LOGIN} {authd}){no_tool}"),
        ),
        ("authd", format!("(deny mach-lookup {LOGIN} {authd})")),
        ("no tool", format!("(deny mach-lookup {LOGIN}){no_tool}")),
        ("as now", format!("(deny mach-lookup {LOGIN})")),
    ];
    for (index, (name, rules)) in all.iter().enumerate() {
        let with = |script: &str| {
            let script = format!("cd '{d}'; {script}");
            if rules.is_empty() {
                return sh(&script);
            }
            let mut command = Command::new("/usr/bin/sandbox-exec");
            command.args([
                "-p",
                &format!("(version 1)(allow default){rules}"),
                "/bin/sh",
                "-c",
                &script,
            ]);
            command
        };
        say(
            &format!("{name}: tool"),
            run(
                &mut with(&format!(
                    "security add-generic-password -a somebody -s made-up-{index} -w made-up"
                )),
                15,
            ),
        );
        say(
            &format!("{name}: in the program"),
            run(&mut with(&format!("./add made-up-in-{index}")), 15),
        );
        let home = format!("{d}/c{index}");
        fs::create_dir(&home).expect("folder");
        let claude = format!(
            "CLAUDE_CONFIG_DIR='{home}' CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1 MCP_CLIENT_SECRET=made-up-secret package/claude mcp add --scope user --transport http --client-id made-up --client-secret --callback-port 8123 madeup http://127.0.0.1:9/mcp"
        );
        say(&format!("{name}: claude"), run(&mut with(&claude), 40));
        say(
            &format!("{name}: its files"),
            run(
                &mut sh(&format!(
                    "ls -la '{home}'; cat '{home}/.credentials.json'; security dump-keychain | grep -i 'svce.*claude'"
                )),
                20,
            ),
        );
        let login = format!(
            "CLAUDE_CONFIG_DIR='{home}' CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1 package/claude auth status"
        );
        say(&format!("{name}: status"), run(&mut with(&login), 20));
        say(&format!("{name}: after"), run(&mut sh(state), 20));
    }
    for script in [
        "security add-generic-password -a somebody -s made-up-agent -w made-up",
        "\"$TMPDIR/add\" made-up-agent-in",
    ] {
        let mut command = site.command(Access::Write, None);
        command.args(["/bin/sh", "-c", script]);
        say(&format!("agent: {script}"), run(&mut command, 15));
    }
    say("after", run(&mut sh(state), 20));
    panic!("\n{told}");
}
