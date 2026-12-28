//! What a merge may lack of the main branch, because the user has agreed to that.

use crate::domain::work::LeftOut;

/// How many files are named.
const MOST_NAMED: usize = 10;

/// `None` if nothing is left out. `named` makes a path harmless for where the text goes.
/// cruisectl only compares lines, so it doesn't say that something is missing for sure.
pub fn left_out(files: &[LeftOut], named: impl Fn(&str) -> String) -> Option<String> {
    // Several merges can have left out something of the same file.
    let mut names: Vec<&str> = Vec::new();
    for file in files {
        if !names.contains(&file.name.as_str()) {
            names.push(&file.name);
        }
    }
    let more = names.len().saturating_sub(MOST_NAMED);
    let mut names: Vec<String> = names
        .into_iter()
        .take(MOST_NAMED)
        .map(|name| named(name))
        .collect();
    if more > 0 {
        names.push(format!("{more} more"));
    }
    let (last, first) = names.split_last()?;
    let names = if first.is_empty() {
        last.clone()
    } else {
        format!("{} and {last}", first.join(", "))
    };
    let lines: usize = files.iter().filter_map(|file| file.lines).sum();
    let is_all = files.iter().all(|file| file.lines.is_some());
    let lines = match lines {
        0 => "some of its changes".into(),
        1 => "1 line of its changes".into(),
        _ => format!("{lines} lines of its changes"),
    };
    let more = if is_all || lines.starts_with("some") {
        ""
    } else {
        "at least "
    };
    Some(format!(
        "When the main branch was merged here, {more}{lines} may have been left out, in {names}."
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, lines: Option<usize>) -> LeftOut {
        LeftOut {
            name: name.into(),
            lines,
        }
    }

    fn text(files: &[LeftOut]) -> String {
        left_out(files, |name| format!("`{name}`")).expect("a text")
    }

    #[test]
    fn it_says_how_many_lines_of_which_files() {
        assert_eq!(left_out(&[], ToString::to_string), None);
        assert_eq!(
            text(&[file("a.rs", Some(1))]),
            "When the main branch was merged here, 1 line of its changes may have been left out, \
             in `a.rs`."
        );
        let all = [
            file("a.rs", Some(1)),
            file("b.rs", Some(4)),
            file("c.rs", Some(2)),
        ];
        let end = "7 lines of its changes may have been left out, in `a.rs`, `b.rs` and `c.rs`.";
        assert!(text(&all).ends_with(&format!(", {end}")), "{}", text(&all));
    }

    /// Such as a picture. Nobody may take that for no loss.
    #[test]
    fn what_has_no_number_of_lines_is_named_too() {
        let picture = file("a.png", None);
        let alone = text(std::slice::from_ref(&picture));
        let some = "here, some of its changes may have been left out, in `a.png`.";
        assert!(alone.ends_with(some), "{alone}");
        let both = text(&[file("b.rs", Some(2)), picture]);
        let some = "here, at least 2 lines of its changes may have been left out, in `b.rs` and \
             `a.png`.";
        assert!(both.ends_with(some), "{both}");
    }

    #[test]
    fn a_file_is_named_once_and_only_so_many_are() {
        let twice = text(&[file("a.rs", Some(1)), file("a.rs", Some(2))]);
        assert!(
            twice.contains("3 lines") && twice.ends_with(" in `a.rs`."),
            "{twice}"
        );

        let many = (0..MOST_NAMED + 2).map(|number| file(&format!("f{number}"), Some(1)));
        let many = text(&many.collect::<Vec<_>>());
        assert!(many.contains("12 lines"), "{many}");
        assert!(many.ends_with(", `f9` and 2 more."), "{many}");
    }
}
