//! The secrets that must not get into a log or any other text.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::{Secret, redact};

/// What is blacked out, such as in the log. Clones share the same list, so that a token
/// which turns up later can be added before anyone uses it.
#[derive(Clone, Debug, Default)]
pub struct Hidden(Arc<Mutex<Vec<Secret>>>);

impl Hidden {
    /// Nothing is ever taken away, since an old token may still be valid.
    pub fn add(&self, forms: Vec<Secret>) {
        let mut hidden = self.list();
        for form in forms {
            if hidden.iter().all(|known| known.expose() != form.expose()) {
                hidden.push(form);
            }
        }
    }

    pub fn redact(&self, text: &str) -> String {
        redact(text, &self.list())
    }

    fn list(&self) -> MutexGuard<'_, Vec<Secret>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_is_kept_only_once() {
        let hidden = Hidden::default();
        hidden.add(vec![Secret::new("abc123")]);

        hidden
            .clone()
            .add(vec![Secret::new("new-one"), Secret::new("abc123")]);

        assert_eq!(hidden.list().len(), 2);
        assert_eq!(hidden.redact("abc123, new-one"), "***, ***");
    }
}
