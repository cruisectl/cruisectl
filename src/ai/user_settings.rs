//! Reads what the user has set up in `OpenCode`: only the provider of the
//! chosen model, and whether there is something that version 1 can't leave out.

use std::cell::RefCell;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use super::address::has_template;
use super::open_code::Release;
use super::place::Form;
use super::{AiError, Environment, LONGEST_HERE, Program, services};
use crate::domain::split_level;

const PROGRAM: Program = Program::OpenCode;
const FILES: [&str; 2] = ["opencode.json", "opencode.jsonc"];

/// Longer than any file of settings.
const MOST: u64 = 1024 * 1024;

/// In milliseconds. Our own limit began earlier, so it is always over first.
const UNTIL_FIRST_WORD: u64 = LONGEST_HERE.as_secs() * 1000;

/// Where `OpenCode` looks for the settings of the user.
fn folder(environment: &Environment) -> PathBuf {
    environment
        .folder("XDG_CONFIG_HOME", ".config")
        .join("opencode")
}

/// What `OpenCode` gets of the user's settings.
pub(super) struct Provider {
    /// One object with the name of its place.
    pub settings: Map<String, Value>,
    /// What the files hold that the settings name as `{file:../key-1}` and so on.
    pub keys: Vec<String>,
}

impl Provider {
    /// Adds what the settings for a model of the Ollama at this port don't say themselves.
    ///
    /// The user's settings keep their form. Beside one of the new form, version 2 forgets the
    /// models that the old one names. `other` is for a provider that they don't name.
    pub fn describe_ollama(&mut self, (provider, model): (&str, &str), port: u16, other: Form) {
        let has = |form: &Form| {
            let place = self.settings.get(form.place());
            place.is_some_and(|place| place.get(provider).is_some())
        };
        let mut forms: Vec<_> = Form::ALL.into_iter().filter(has).collect();
        if forms.is_empty() {
            forms.push(other);
        }
        let own = forms.iter().find_map(|form| {
            let one = self.settings.get(form.place())?.get(provider)?;
            address_for_models(one, *form)
        });
        // The user agreed to exactly the own one, and there can be a login in it.
        let address = own.map_or_else(|| format!("http://127.0.0.1:{port}/v1"), String::from);
        for form in forms {
            let place = self.settings.entry(form.place());
            let one = child(place.or_insert_with(|| json!({})), provider);
            if let Some(one) = one {
                describe(one, model, &address, form);
            }
        }
    }
}

/// The one of the model wins over the one of the provider.
fn address_for_models(one: &Value, form: Form) -> Option<&str> {
    let models = one.get("models").and_then(Value::as_object);
    let models = models.into_iter().flat_map(|models| models.values());
    models.chain([one]).find_map(|one| form.address(one))
}

/// Version 2 asks Ollama for its models, but doesn't wait for the list. Without it, a model is
/// only found if its name, the package and the address are all in the settings.
fn describe(one: &mut Value, model: &str, address: &str, form: Form) {
    if let Some(models) = child(one, "models") {
        child(models, model);
        let models = models.as_object_mut().into_iter().flatten();
        for (_, model) in models.filter(|(_, model)| form.address(model).is_none()) {
            let limits = model.get_mut(form.field()).and_then(Value::as_object_mut);
            limits.map(|limits| limits.remove("baseURL"));
        }
    }
    let has_address = form.address(one).is_some();
    let packages = ["npm", "package", "canonical"];
    let has_package = packages.iter().any(|name| one.get(name).is_some());
    let (name, package) = form.package();
    if let Some(fields) = one.as_object_mut()
        && !has_package
    {
        fields.insert(name.into(), package.into());
    }
    let Some(limits) = child(one, form.field()).and_then(Value::as_object_mut) else {
        return;
    };
    if !has_address {
        limits.insert("baseURL".into(), address.into());
    }
    // `OpenCode` gives up after 5 minutes without a first word and asks again. An Ollama that
    // is busy puts that question at the end of its queue, so it might never be answered. With
    // more patience, only our own limit counts.
    if !limits.get("headerTimeout").is_some_and(is_longer) {
        limits.insert("headerTimeout".into(), UNTIL_FIRST_WORD.into());
    }
}

/// `false` means no limit at all.
fn is_longer(own: &Value) -> bool {
    own == &Value::Bool(false) || own.as_u64().is_some_and(|own| own >= UNTIL_FIRST_WORD)
}

/// A new one if there is none. `None` if the value can't have any.
fn child<'a>(value: &'a mut Value, name: &str) -> Option<&'a mut Value> {
    let fields = value.as_object_mut()?;
    Some(fields.entry(name).or_insert_with(|| json!({})))
}

/// The settings of one provider, and of its models only the chosen one.
/// Addresses are filled in, so that what is checked is also what is used. A key
/// may still be the name of a variable, or of our copy of a file.
pub(super) fn provider(
    environment: &Environment,
    (provider, model): (&str, &str),
    release: Release,
) -> Result<Provider, AiError> {
    let folder = folder(environment);
    let filled = Filled {
        folder: &folder,
        environment,
        keys: RefCell::default(),
    };
    let (first, places): (_, &[&str]) = match release {
        Release::One => (Some("config.json"), &["provider"]),
        Release::Two => (None, &["provider", "providers"]),
    };
    let mut found = Map::new();
    for file in first.into_iter().chain(FILES).map(|name| folder.join(name)) {
        if fs::symlink_metadata(&file).is_err_and(|error| error.kind() == io::ErrorKind::NotFound) {
            continue;
        }
        let text = read_file(PROGRAM, &file)?;
        let settings: Value =
            serde_json::from_str(&plain(&text)).map_err(|_| AiError::Settings {
                program: PROGRAM,
                file,
            })?;
        for place in places {
            if let Some(value) = settings[place].get(provider) {
                let value = filled.value("", &with_one_model(value, model))?;
                let one = Map::from_iter([(provider.to_string(), value)]);
                let before = found.remove(*place).unwrap_or_default();
                found.insert((*place).into(), merged(before, one.into()));
            }
        }
    }
    Ok(Provider {
        settings: found,
        keys: filled.keys.into_inner(),
    })
}

/// The other models could have addresses of their own, and there can be many.
pub(super) fn with_one_model(provider: &Value, model: &str) -> Value {
    let mut provider = provider.clone();
    let models = provider.get_mut("models").and_then(Value::as_object_mut);
    if let Some(models) = models {
        // Version 2 can have a variant at the end, such as `#high`.
        let (short, _) = split_level(model);
        models.retain(|name, _| name == model || name == short);
    }
    provider
}

/// Fails if it isn't a normal file of a normal size.
pub(super) fn read_file(program: Program, file: &Path) -> Result<String, AiError> {
    let is_good = fs::metadata(file).is_ok_and(|data| data.is_file() && data.len() <= MOST);
    let text = is_good.then(|| fs::read_to_string(file).ok()).flatten();
    text.ok_or_else(|| AiError::Settings {
        program,
        file: file.into(),
    })
}

/// A run of version 1 gets another home, so it doesn't read this folder. But the variable for
/// that is in no documentation. A version without it would read the folder again and add to
/// our settings what they don't say, such as another address of the provider, unchecked.
pub(super) fn refuse_home_settings(environment: &Environment) -> Result<(), AiError> {
    let folder = environment.folder("HOME", "").join(".opencode");
    let mut files = FILES.map(|name| folder.join(name)).into_iter();
    match files.find(|file| fs::symlink_metadata(file).is_ok()) {
        Some(file) => Err(AiError::HomeSettings { file }),
        None => Ok(()),
    }
}

/// Version 1 runs every tool file that it finds, whatever its settings say. A run has other
/// folders, but see [`refuse_home_settings`].
pub(super) fn refuse_tool_files(environment: &Environment) -> Result<(), AiError> {
    let folders = [
        folder(environment),
        environment.folder("HOME", "").join(".opencode"),
    ];
    let folders = folders
        .iter()
        .flat_map(|folder| ["tool", "tools"].map(|name| folder.join(name)));
    match folders.into_iter().find(|folder| has_scripts(folder)) {
        Some(folder) => Err(AiError::ToolFiles { folder }),
        None => Ok(()),
    }
}

/// A folder that can't be read counts, since `OpenCode` may be luckier.
fn has_scripts(folder: &Path) -> bool {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) => {
            let is_none = [io::ErrorKind::NotFound, io::ErrorKind::NotADirectory];
            return !is_none.contains(&error.kind());
        }
    };
    entries.into_iter().any(|entry| {
        entry.is_ok_and(|entry| {
            let path = entry.path();
            path.extension()
                .is_some_and(|end| end == "js" || end == "ts")
        })
    })
}

/// The later one wins, field by field.
fn merged(before: Value, after: Value) -> Value {
    match (before, after) {
        (Value::Object(before), Value::Object(after)) => {
            let fields = after.into_iter().fold(before, |mut all, (name, value)| {
                let old = all.remove(&name).unwrap_or_default();
                all.insert(name, merged(old, value));
                all
            });
            fields.into()
        }
        (_, after) => after,
    }
}

/// Replaces what is somewhere else by what is there now.
struct Filled<'a> {
    folder: &'a Path,
    environment: &'a Environment,
    /// See [`Provider::keys`].
    keys: RefCell<Vec<String>>,
}

impl Filled<'_> {
    fn value(&self, key: &str, value: &Value) -> Result<Value, AiError> {
        Ok(match value {
            Value::String(text) => {
                let files = self.files(text)?;
                let mut contents = files.iter().cloned();
                let next = |_: &str| Ok(contents.next().unwrap_or_default());
                let full = self.variables(&replaced(text, "{file:", next)?)?;
                if services::is_place(key, &full) {
                    full.into()
                } else {
                    self.with_copies(text, files)?.into()
                }
            }
            Value::Array(items) => {
                let items = items.iter().map(|item| self.value(key, item));
                items.collect::<Result<_, _>>()?
            }
            Value::Object(fields) => {
                let fields = fields.iter();
                let fields = fields.map(|(key, value)| Ok((key.clone(), self.value(key, value)?)));
                Value::Object(fields.collect::<Result<_, _>>()?)
            }
            _ => value.clone(),
        })
    }

    /// What the files hold that are named as `{file:key.txt}`. Each is only
    /// read once, so it can't change after it was checked.
    fn files(&self, text: &str) -> Result<Vec<String>, AiError> {
        let mut found = Vec::new();
        replaced(text, "{file:", |name| {
            let file = match name.strip_prefix("~/") {
                Some(name) => self.environment.folder("HOME", "").join(name),
                None => self.folder.join(name),
            };
            let text = read_file(PROGRAM, &file)?;
            // The program would fill it in once more.
            if has_template(&text) {
                let program = PROGRAM;
                return Err(AiError::Settings { program, file });
            }
            found.push(text.trim().into());
            Ok(String::new())
        })?;
        Ok(found)
    }

    /// Names our copies instead of the files. In the environment, more
    /// processes could see what they hold. `OpenCode` starts in a folder beside
    /// them.
    fn with_copies(&self, text: &str, files: Vec<String>) -> Result<String, AiError> {
        let mut keys = self.keys.borrow_mut();
        let mut number = keys.len();
        keys.extend(files);
        replaced(text, "{file:", |_| {
            number += 1;
            Ok(format!("{{file:../{}}}", key_file(number)))
        })
    }

    /// Puts a variable in the place of `{env:NAME}`. One that isn't set stays,
    /// so that nobody takes this for an address.
    fn variables(&self, text: &str) -> Result<String, AiError> {
        replaced(text, "{env:", |name| {
            let value = self.environment.get(name).unwrap_or_default();
            let value = value.to_string_lossy();
            // `OpenCode` puts it into the text of its settings, where it could
            // begin another one.
            if value.contains(|c: char| ['"', '\\', '{'].contains(&c) || c.is_control()) {
                return Err(AiError::OddVariable(name.into()));
            }
            Ok(match value.as_ref() {
                "" => format!("{{env:{name}}}"),
                value => value.into(),
            })
        })
    }
}

/// The name of a copy in the folder of the run, counted from 1.
pub(super) fn key_file(number: usize) -> String {
    format!("key-{number}")
}

/// Replaces everything from `start` to the next `}`.
fn replaced(
    text: &str,
    start: &str,
    mut by: impl FnMut(&str) -> Result<String, AiError>,
) -> Result<String, AiError> {
    let mut parts = text.split(start);
    let first = parts.next().unwrap_or_default().to_string();
    parts.try_fold(first, |text, part| {
        Ok(match part.split_once('}') {
            Some((name, rest)) => format!("{text}{}{rest}", by(name)?),
            None => format!("{text}{start}{part}"),
        })
    })
}

/// JSON without the comments and the commas at the end that `OpenCode` allows.
fn plain(text: &str) -> String {
    let mut result = String::new();
    let mut rest = text;
    while let Some(next) = rest.chars().next() {
        let length = match next {
            '"' => string_length(rest),
            '/' if rest.starts_with("//") => {
                rest = &rest[rest.find('\n').unwrap_or(rest.len())..];
                continue;
            }
            '/' if rest.starts_with("/*") => {
                rest = rest[2..].split_once("*/").map_or("", |(_, after)| after);
                continue;
            }
            '}' | ']' => {
                let kept = result.trim_end();
                let kept = kept.strip_suffix(',').unwrap_or(kept).len();
                result.truncate(kept);
                1
            }
            _ => next.len_utf8(),
        };
        result.push_str(&rest[..length]);
        rest = &rest[length..];
    }
    result
}

/// With both quotes. Without a second one, all of the text.
fn string_length(text: &str) -> usize {
    let mut is_escaped = false;
    for (index, c) in text.char_indices().skip(1) {
        match c {
            _ if is_escaped => is_escaped = false,
            '\\' => is_escaped = true,
            '"' => return index + 1,
            _ => {}
        }
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn comments_and_commas_at_the_end_are_left_out() {
        let text = r#"{ // one, }
            "a": "// no \" /* comment */", /* two
            , */ "b": [1, 2, /* three */ ],
            "ä": {"c": ",}",},
        }"#;

        let value: Value = serde_json::from_str(&plain(text)).expect("JSON");

        let expected = json!({"a": "// no \" /* comment */", "b": [1, 2], "ä": {"c": ",}"}});
        assert_eq!(value, expected);
        for broken in ["{\"a", "/*", "\"\\", "/"] {
            plain(broken);
        }
    }

    #[test]
    fn files_are_read_and_addresses_are_filled_in() {
        let folder = tempfile::tempdir().expect("temp dir");
        fs::write(folder.path().join("k"), " key\n").expect("write");
        fs::write(folder.path().join("again"), "{env:K}").expect("write");
        let full = folder.path().join("k").display().to_string();
        let variables = [
            ("K", "a.example"),
            ("HOME", folder.path().to_str().expect("text")),
        ];
        let variables = variables.map(|(name, value)| (name.into(), value.into()));
        let environment = variables.into_iter().collect();
        let filled = Filled {
            folder: folder.path(),
            environment: &environment,
            keys: RefCell::default(),
        };

        let value = json!({"a": [format!("{{file:./k}} {{file:{full}}} {{file:~/k}} {{env:K}}")],
            "url": "{env:K}/{env:NONE}{", "b": "http://{env:K}"});
        let result = filled.value("", &value).expect("readable");

        let expected = json!({"a": ["{file:../key-1} {file:../key-2} {file:../key-3} {env:K}"], "url": "a.example/{env:NONE}{",
            "b": "http://a.example"});
        assert_eq!(result, expected);
        assert_eq!(*filled.keys.borrow(), ["key"; 3]);
        for text in ["{file:none}", "{file:again}", "{file:.}"] {
            assert!(filled.value("", &json!(text)).is_err(), "{text}");
        }
    }
}
