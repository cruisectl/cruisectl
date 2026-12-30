//! How hard a model should think. The settings name it behind the model, as in
//! `gpt-6-sol#high`, and so it goes wherever the model goes.

/// The model as its service calls it, and the level if there is one.
pub fn split_level(model: &str) -> (&str, Option<&str>) {
    match model.split_once('#') {
        Some((name, level)) => (name, Some(level)),
        None => (model, None),
    }
}
