//! How a change of labels goes along with what others changed meanwhile.

use serde_json::{Value, json};

/// The labels of now with what the user added and without what the user removed. All others
/// stay. `has` says whether some labels have this one, since not every service tells capital
/// letters apart.
pub fn with_labels(
    [before, after, now]: [&Value; 3],
    has: impl Fn(&Value, &Value) -> bool,
) -> Value {
    let kept = list(now).filter(|label| !has(before, label) || has(after, label));
    let added = list(after).filter(|label| !has(before, label) && !has(now, label));
    json!(kept.chain(added).collect::<Vec<_>>())
}

pub fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn has(labels: &Value, label: &Value) -> bool {
        list(labels).any(|one| one == label)
    }

    #[test]
    fn labels_of_others_stay() {
        let cases = [
            // The user adds one, and somebody else did too.
            (
                ["a"].as_slice(),
                ["a", "b"].as_slice(),
                ["a", "c"].as_slice(),
                ["a", "c", "b"].as_slice(),
            ),
            // The user removes one, and somebody else has added one.
            (&["a", "b"], &["a"], &["a", "b", "c"], &["a", "c"]),
            // Both have added the same.
            (&[], &["a"], &["a"], &["a"]),
            // Somebody else has removed one that the user left alone.
            (&["a", "b"], &["a", "b", "c"], &["a"], &["a", "c"]),
        ];
        for (before, after, now, then) in cases {
            let [before, after, now] = [before, after, now].map(|labels| json!(labels));
            let found = with_labels([&before, &after, &now], has);
            assert_eq!(found, json!(then), "{before} {after} {now}");
        }
    }

    #[test]
    fn no_labels_are_an_empty_list() {
        let none = Value::Null;
        assert_eq!(with_labels([&none, &none, &none], has), json!([]));
    }
}
