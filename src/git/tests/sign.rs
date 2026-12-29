//! Commits get the signature of the user, but never with a question.

use std::fs;
use std::process::Command;

use super::story::Story;

/// `gpg` as it answers with a key that needs no questions, or that does.
fn sign_with(story: &Story, program: &str) {
    let gpg = story.world.script("bin/gpg", program);
    let settings = format!(
        "[user]\nname = Robin\nemail = robin@example.com\nsigningKey = ABC\n\
         [commit]\ngpgSign = true\n[gpg]\nprogram = {}",
        gpg.display()
    );
    story.world.write("home/settings", &settings);
}

#[tokio::test]
async fn a_commit_is_signed_if_nobody_has_to_answer() {
    let story = Story::new().await;
    let asked = story.world.path("asked").display().to_string();
    let answer = "cat > /dev/null; printf -- '-----BEGIN PGP SIGNATURE-----\\n\\nabc\\n\
        -----END PGP SIGNATURE-----\\n'";
    sign_with(&story, &format!("echo \"$@\" > '{asked}'; {answer}"));
    story.write("new.rs", "new\n");

    let committed = story.try_commit(&story.start).await.expect("commit");

    assert!(!committed.lacks_signature);
    let commit = story.git(&["cat-file", "commit", "HEAD"]);
    assert!(commit.contains("\ngpgsig -----BEGIN PGP SIGNATURE-----\n \n abc\n"));
    assert!(commit.ends_with("\n\nwork"), "{commit}");
    story.git(&["fsck", "--strict"]);
    let words = fs::read_to_string(&asked).expect("asked");
    assert!(words.contains("--batch") && words.contains("--pinentry-mode error"));
    assert!(words.contains("u ABC"), "{words}");
}

#[tokio::test]
async fn a_commit_without_the_signature_says_so() {
    let story = Story::new().await;
    let mut since = story.start.clone();
    for (name, program) in [
        ("needs a passphrase", "exit 2"),
        ("says nothing", "exit 0"),
        ("waits for a touch", "exec sleep 600"),
    ] {
        sign_with(&story, program);
        story.write("new.rs", name);

        let committed = story.try_commit(&since).await.expect(name);

        assert!(committed.lacks_signature, "{name}");
        since = committed.commit.expect(name);
        let commit = story.git(&["cat-file", "commit", since.as_str()]);
        assert!(!commit.contains("gpgsig"), "{name}");
    }
}

/// The general key would tie the address of the repo to a key that isn't meant for it, and a
/// program that the repo names never runs.
#[tokio::test]
async fn a_repo_with_a_key_of_its_own_gets_no_signature_with_another() {
    let answer = "cat > /dev/null; printf -- '-----BEGIN PGP SIGNATURE-----\\n\\nabc\\n\
        -----END PGP SIGNATURE-----\\n'";
    for (name, value, is_signed, lacks) in [
        ("user.name", "Robin", true, false),
        ("user.signingKey", "DEF", false, true),
        ("gpg.program", "{trap}", false, true),
        ("gpg.format", "ssh", false, true),
        ("gpg.ssh.program", "{trap}", false, true),
        ("gpg.ssh.defaultKeyCommand", "{trap}", false, true),
        ("commit.gpgSign", "false", false, false),
        // The same as in the general settings, or only for checking signatures.
        ("user.signingKey", "ABC", true, false),
        ("gpg.format", "openpgp", true, false),
        ("gpg.minTrustLevel", "marginal", true, false),
        ("gpg.ssh.allowedSignersFile", "signers", true, false),
        ("gpg.ssh.revocationFile", "revoked", true, false),
    ] {
        let story = Story::new().await;
        let marker = story.world.path("marker");
        let trap = format!("touch '{}'", marker.display());
        let trap = story.world.script("own/trap", &trap).display().to_string();
        sign_with(&story, answer);
        let value = value.replace("{trap}", &trap);
        story.world.git_in("repo", &["config", name, &value]);
        story.write("new.rs", "new\n");

        let committed = story.try_commit(&story.start).await.expect(name);

        assert_eq!(committed.lacks_signature, lacks, "{name}");
        let commit = story.git(&["cat-file", "commit", "HEAD"]);
        assert_eq!(commit.contains("gpgsig"), is_signed, "{name}");
        assert!(!marker.exists(), "{name}");
    }
}

#[tokio::test]
async fn a_work_folder_with_a_key_of_its_own_gets_no_signature_with_another() {
    for (key, lacks) in [("DEF", true), ("ABC", false)] {
        let story = Story::new().await;
        sign_with(
            &story,
            "cat > /dev/null; echo '-----BEGIN PGP SIGNATURE-----'",
        );
        story.git(&["config", "user.signingKey", key]);
        story.write("new.rs", "new\n");

        let committed = story.try_commit(&story.start).await.expect(key);

        assert_eq!(committed.lacks_signature, lacks, "{key}");
    }
}

/// Only the repo wants it, with the key that the user has for everything.
#[tokio::test]
async fn a_repo_can_ask_for_signatures() {
    let story = Story::new().await;
    sign_with(
        &story,
        "cat > /dev/null; echo '-----BEGIN PGP SIGNATURE-----'",
    );
    let general = story.world.path("home/settings");
    let settings = fs::read_to_string(&general).expect("read");
    let settings = settings.replace("gpgSign = true", "gpgSign = false");
    fs::write(&general, settings).expect("write");
    let wish = ["config", "commit.gpgSign", "true"];
    story.world.git_in("repo", &wish);
    story.write("new.rs", "new\n");

    let committed = story.try_commit(&story.start).await.expect("commit");

    assert!(!committed.lacks_signature);
    let commit = story.git(&["cat-file", "commit", "HEAD"]);
    assert!(commit.contains("gpgsig"), "{commit}");
}

/// With the real program, which would ask for a passphrase in the terminal.
#[tokio::test]
async fn a_key_of_ssh_signs_unless_it_has_a_passphrase() {
    let story = Story::new().await;
    let mut since = story.start.clone();
    for (name, passphrase) in [("open", ""), ("closed", "only a test")] {
        let key = story.world.path(name).display().to_string();
        let words = [
            "-q", "-t", "ed25519", "-C", "", "-N", passphrase, "-f", &key,
        ];
        let made = Command::new("ssh-keygen").args(words).status();
        if !made.is_ok_and(|status| status.success()) {
            assert!(std::env::var_os("CI").is_none(), "CI has to test this");
            eprintln!("SKIPPED: this test needs ssh-keygen");
            return;
        }
        let settings = format!(
            "[user]\nname = Robin\nemail = robin@example.com\nsigningKey = {key}\n\
             [commit]\ngpgSign = true\n[gpg]\nformat = ssh"
        );
        story.world.write("home/settings", &settings);
        story.write("new.rs", name);

        let committed = story.try_commit(&since).await.expect(name);

        assert_eq!(committed.lacks_signature, name == "closed");
        since = committed.commit.expect(name);
        let public = fs::read_to_string(format!("{key}.pub")).expect("read");
        story
            .world
            .write("signers", &format!("robin@example.com {public}"));
        let signers = story.world.path("signers").display().to_string();
        let signers = format!("gpg.ssh.allowedSignersFile={signers}");
        let words = ["-c", &signers, "verify-commit", since.as_str()];
        let checked = story.world.try_git(story.folder.path(), &words);
        assert_eq!(checked.status.success(), name == "open", "{name}");
    }
}
