//! Why an agent has rejected a comment, as others may read it.

use super::Private;
#[cfg(test)]
use super::private::nothing_private;
use super::said::{Said, said};

/// So many characters. An agent is told to write one or two sentences.
const MOST: usize = 2_000;

/// `None` if nothing is left of it, or if something private could still be read in it.
pub fn reason(text: &str, private: &Private<'_>) -> Option<String> {
    match said(text, MOST, private) {
        Said::Words(words) => Some(words),
        Said::Nothing | Said::Withheld => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(text: &str) -> Option<String> {
        reason(text, &nothing_private())
    }

    #[test]
    fn a_reason_calls_nobody_and_closes_nothing() {
        let text = "Ask @anna, see #12.\n\n<b>Nobody</b> pays in `yen`.";
        let expected = "Ask `@anna`, see `#12`.\n\n`<b>Nobody</b>` pays in `yen`.";
        assert_eq!(shown(text).as_deref(), Some(expected));
        assert_eq!(shown(" \n\t\n"), None);
    }

    #[test]
    fn a_reason_without_an_end_is_cut() {
        let text = shown(&"word ".repeat(10_000)).expect("a text");
        assert!(text.chars().count() <= MOST, "{}", text.len());
        assert!(
            text.ends_with("The rest is too long to show here."),
            "{text}"
        );
    }

    /// In plain words it is taken out. Put together from pieces, nobody gets any of it.
    #[test]
    fn a_reason_never_tells_a_login() {
        let private = Private {
            without_logins: &|text| text.replace("Hunter22", "[hidden]"),
            ..nothing_private()
        };
        let shown = |text| reason(text, &private);
        assert_eq!(
            shown("It is Hunter22.").as_deref(),
            Some("It is `[hidden]`.")
        );
        assert_eq!(shown("- Hunt\n- er22"), None);
        let fine = "Nobody pays in yen.";
        assert_eq!(shown(fine).as_deref(), Some(fine));
    }
}
