//! `App` puts the parts of the window together. Without a limit, it becomes the place for
//! everything, since from there each part can be reached.

use std::fs;
use std::path::{Path, PathBuf};

use proc_macro2::{Delimiter, Spacing, TokenStream, TokenTree};

/// Only ever lower these, best with the change that made it possible.
const MOST_FUNCTIONS: usize = 812;
const MOST_FIELDS: usize = 64;

const INSTEAD: &str = "Give what is new in the window a type of its own, see \"Something new in the \
    window\" in docs/architecture.md. If it has to be in `App`, move something else out of it, and \
    don't raise the limit";

fn is_word(token: &TokenTree, word: &str) -> bool {
    matches!(token, TokenTree::Ident(name) if name == word)
}

fn ends_head(token: &TokenTree) -> bool {
    match token {
        TokenTree::Group(group) => group.delimiter() == Delimiter::Brace,
        TokenTree::Punct(sign) => sign.as_char() == ';',
        _ => false,
    }
}

/// What stands in the braces of each `impl App` or `struct App` in this code, also with a path
/// before the name.
fn blocks_of_app(code: TokenStream, kind: &str) -> Vec<TokenStream> {
    let code: Vec<_> = code.into_iter().collect();
    let starts = (0..code.len()).filter(|&place| is_word(&code[place], kind));
    let blocks = starts.filter_map(|start| {
        let rest = &code[start + 1..];
        let end = rest.iter().position(ends_head)?;
        let (head, rest) = rest.split_at(end);
        let is_trait = head.iter().any(|token| is_word(token, "for"));
        let is_app = !is_trait && is_word(head.last()?, "App");
        match rest.first()? {
            TokenTree::Group(block) if is_app => Some(block.stream()),
            _ => None,
        }
    });
    blocks.collect()
}

fn functions(block: TokenStream) -> usize {
    let is_fn = |token: &TokenTree| matches!(token, TokenTree::Ident(word) if word == "fn");
    block.into_iter().filter(is_fn).count()
}

/// Each has one colon by itself. Those of a path come in twos.
fn fields(block: TokenStream) -> usize {
    let tokens: Vec<_> = block.into_iter().collect();
    let names = tokens.windows(2).filter(|tokens| match tokens {
        [TokenTree::Ident(_), TokenTree::Punct(sign)] => {
            sign.as_char() == ':' && sign.spacing() == Spacing::Alone
        }
        _ => false,
    });
    names.count()
}

fn files_in(folder: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(folder).expect("a folder of the window");
    let paths = entries.map(|entry| entry.expect("a file of the window").path());
    let files = paths.flat_map(|path| {
        if path.is_dir() {
            files_in(&path)
        } else if path.extension().is_some_and(|kind| kind == "rs") {
            vec![path]
        } else {
            Vec::new()
        }
    });
    files.collect()
}

fn count(kind: &str, count: fn(TokenStream) -> usize) -> usize {
    let window = Path::new(env!("CARGO_MANIFEST_DIR")).join("crates/window/src/ui");
    let blocks = files_in(&window).into_iter().flat_map(|file| {
        let code = fs::read_to_string(&file).expect("the code");
        let code = code.parse();
        let code = code.unwrap_or_else(|error| panic!("{}: {error}", file.display()));
        blocks_of_app(code, kind)
    });
    blocks.map(count).sum()
}

#[test]
fn app_gets_no_more_functions() {
    let functions = count("impl", functions);
    assert!(functions > 0, "`impl App` is gone from the window");
    assert!(
        functions <= MOST_FUNCTIONS,
        "`App` has {functions} functions, and {MOST_FUNCTIONS} is the limit. {INSTEAD}."
    );
}

#[test]
fn app_gets_no_more_fields() {
    let fields = count("struct", fields);
    assert!(fields > 0, "`struct App` is gone from the window");
    assert!(
        fields <= MOST_FIELDS,
        "`App` has {fields} fields, and {MOST_FIELDS} is the limit. {INSTEAD}."
    );
}

#[test]
fn only_what_belongs_to_app_counts() {
    let code = "
        pub struct App { pub a: Vec<b::C>, #[doc = \"d: e\"] f: fn(g: H) -> I }
        struct Other { a: B }
        struct Unit;
        impl App {
            pub(super) fn one(&self) { let inner = |x: u8| x; fn within() {} }
            const fn two() {}
        }
        impl Other { fn three() {} }
        impl Clone for App { fn clone(&self) -> Self { todo!() } }
        impl App { async fn four() {} }
        impl super::App { fn five() {} fn six() {} fn seven() {} }
        impl crate::ui::app::App { fn eight() {} }
    ";
    let counts = |kind: &str, count: fn(TokenStream) -> usize| -> Vec<usize> {
        let blocks = blocks_of_app(code.parse().expect("code"), kind);
        blocks.into_iter().map(count).collect()
    };
    assert_eq!(counts("impl", functions), [2, 1, 3, 1]);
    assert_eq!(counts("struct", fields), [2]);
}
