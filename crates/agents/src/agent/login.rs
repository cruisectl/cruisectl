//! What is in the file of the login for Claude Code, and what of it a step gets.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

use super::leak::{self, LoginValues};
use super::verdict::Verdict;

/// All of this lies in here.
const PART: &str = "claudeAiOauth";
const ACCESS: &str = "accessToken";
/// Whoever has this one can renew the login.
const SECOND: &str = "refreshToken";

/// The login without all that could renew it. `None` if it can't be read or is no login.
///
/// The service takes each second token only once, and then not even the first one any more. So
/// a step that renewed its copy would end the login for everybody else.
pub(super) fn for_a_step(file: &[u8]) -> Option<Vec<u8>> {
    let mut file: Value = serde_json::from_slice(file).ok()?;
    text(&file, ACCESS)?;
    drop_what_renews(&mut file);
    serde_json::to_vec(&file).ok()
}

fn drop_what_renews(value: &mut Value) {
    match value {
        Value::Array(parts) => parts.iter_mut().for_each(drop_what_renews),
        Value::Object(parts) => {
            parts.retain(|name, _| !name.to_ascii_lowercase().contains("refresh"));
            parts.values_mut().for_each(drop_what_renews);
        }
        _ => {}
    }
}

fn text<'a>(file: &'a Value, name: &str) -> Option<&'a str> {
    let text = file[PART][name].as_str();
    text.filter(|text| !text.is_empty())
}

/// What a program shows its service.
pub(super) fn access(file: &[u8]) -> Option<String> {
    let file: Value = serde_json::from_slice(file).ok()?;
    text(&file, ACCESS).map(Into::into)
}

/// What became of the login of a step that got these access tokens, one after the other. `None`
/// if we can't read it: somebody can be just writing it, or the program can read more than we do.
pub(super) fn judge(file: &[u8], given: &[String]) -> Option<Verdict> {
    if file.trim_ascii().is_empty() {
        return Some(Verdict::Broken);
    }
    let file: Value = serde_json::from_slice(file).ok()?;
    let [access, second] = [ACCESS, SECOND].map(|name| &file[PART][name]);
    // No step gets a second one.
    if !is_nothing(second) {
        return Some(Verdict::Changed);
    }
    Some(match access {
        Value::String(access) if given.contains(access) => Verdict::Ours,
        access if is_nothing(access) => Verdict::Broken,
        // Also a list, which the program may take for the text in it.
        _ => Verdict::Changed,
    })
}

fn is_nothing(token: &Value) -> bool {
    token.is_null() || token == ""
}

/// Whether nothing is left of it that the service takes. Claude Code empties a login that the
/// service doesn't renew any more.
pub(super) fn is_over(file: &[u8]) -> bool {
    access(file).is_none()
}

/// Whether the login ends within this time, or has ended. Without a word about its end,
/// nobody knows, and then it doesn't.
pub(super) fn ends_within(file: &[u8], time: Duration) -> bool {
    let file: Value = serde_json::from_slice(file).unwrap_or_default();
    let Some(end) = file[PART]["expiresAt"].as_u64() else {
        return false;
    };
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.is_ok_and(|now| Duration::from_millis(end) <= now + time)
}

/// The tokens in the file of a step, also if one of them is missing. The rest of the file
/// doesn't count: an agent could put a word there that is in many harmless texts.
pub(super) fn tokens_in(file: &[u8]) -> LoginValues {
    let file: Value = serde_json::from_slice(file).unwrap_or_default();
    let tokens = [ACCESS, SECOND].map(|name| text(&file, name));
    let real = tokens.into_iter().flatten().filter_map(leak::one);
    real.fold(LoginValues::default(), LoginValues::and)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn bytes(part: &Value) -> Vec<u8> {
        json!({ PART: part }).to_string().into_bytes()
    }

    #[test]
    fn a_change_of_either_token_is_noticed() {
        let given = ["a".to_owned(), "b".to_owned()];
        for (part, verdict) in [
            (json!({"accessToken": "a"}), Verdict::Ours),
            (json!({"accessToken": "b", "expiresAt": 1}), Verdict::Ours),
            (
                json!({"accessToken": "b", "refreshToken": null}),
                Verdict::Ours,
            ),
            (json!({"accessToken": "c"}), Verdict::Changed),
            (
                json!({"accessToken": "a", "refreshToken": "r"}),
                Verdict::Changed,
            ),
            (json!({"refreshToken": "r"}), Verdict::Changed),
            (json!({"accessToken": ""}), Verdict::Broken),
            (json!({"accessToken": null}), Verdict::Broken),
            (json!({"accessToken": ["a"]}), Verdict::Changed),
            (
                json!({"accessToken": "a", "refreshToken": ["r"]}),
                Verdict::Changed,
            ),
            (json!(null), Verdict::Broken),
        ] {
            assert_eq!(judge(&bytes(&part), &given), Some(verdict), "{part}");
        }
        assert_eq!(judge(b" \n", &given), Some(Verdict::Broken));
        assert_eq!(judge(b"{", &given), None);
    }

    #[test]
    fn a_file_without_an_access_token_is_no_login() {
        for bad in ["", "{", "{}", r#"{"claudeAiOauth":{"refreshToken":"r"}}"#] {
            assert!(for_a_step(bad.as_bytes()).is_none(), "{bad}");
        }
    }

    #[test]
    fn a_login_ends_only_if_it_says_so() {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).expect("now");
        let minute = Duration::from_secs(60);
        for (end, soon) in [
            (json!(1), true),
            (json!(millis(now + minute)), true),
            (json!(millis(now + 3 * minute)), false),
            (json!("soon"), false),
            (json!(null), false),
        ] {
            let login = bytes(&json!({"accessToken": "a", "expiresAt": end}));
            assert_eq!(ends_within(&login, 2 * minute), soon, "{end}");
        }
        assert!(!ends_within(b"{", minute));
    }

    fn millis(time: Duration) -> u64 {
        u64::try_from(time.as_millis()).expect("fits")
    }
}
