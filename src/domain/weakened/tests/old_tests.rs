//! Tests that stay as they are.

use super::*;
use crate::domain::weakened::old_tests::changes_old_tests;

fn changes(path: &str, was: &str, now: &str) -> bool {
    changes_old_tests(&[pair(path, was, now)]).is_some()
}

#[test]
fn an_empty_line_less_is_no_other_test() {
    let was = "#[test]\nfn a() {\n\n    b();\n}\n\nfn b() {}\n\nfn c() {}\n";
    let now = was.replace("}\n\nfn", "}\nfn");
    assert!(!changes("tests/a.rs", was, &now));
    assert!(changes("tests/a.rs", was, &was.replace("{\n\n", "{\n")));
}

#[test]
fn an_attribute_belongs_to_the_code_for_tests() {
    let was = "#![allow(a)]\n#[path = \"b.rs\"]\n#[cfg(test)]\nmod c;\n";
    assert!(changes("src/a.rs", was, &was.replace("b.rs", "d.rs")));
    let now = was.replace("allow(a)", "allow(b)");
    assert!(!changes("src/a.rs", was, &now));
}

#[test]
fn code_for_tests_ends_with_what_is_around_it() {
    let was = "struct A {\n#[cfg(test)]\na: u8 }\nfn b() { 1 }\n";
    assert!(!changes("src/a.rs", was, &was.replace('1', "2")));
    assert!(changes("src/a.rs", was, &was.replace("u8", "u16")));
    let was = "#[cfg(test)]\nfn a() {}\nfn b() { 1; }\n";
    assert!(!changes("src/a.rs", was, &was.replace('1', "2")));
}

#[test]
fn only_a_module_is_for_tests_by_its_name() {
    let was = "fn test() { 1 }\n";
    assert!(!changes("src/a.rs", was, &was.replace('1', "2")));
    let was = "mod a {\n#![cfg(test)]\nfn b() { 1 }\n}\n";
    assert!(changes("src/a.rs", was, &was.replace('1', "2")));
}

/// Its file has no name for tests, so only the test itself tells.
#[test]
fn a_test_between_other_code_counts_too() {
    let was = "export const a = 1;\nit('pays', () => { expect(a).toBe(1); });\n";
    assert!(changes("src/a.js", was, "export const a = 1;\n"));
    assert!(changes("src/a.js", was, &was.replace("toBe(1)", "toBe(2)")));
    assert!(!changes("src/a.js", was, &was.replace("a = 1", "a = 2")));
}

#[test]
fn what_nobody_can_follow_counts_as_changed() {
    assert!(changes("src/a.py", "a = 1\n", "a = \"\"\"b\n"));
    assert!(changes("src/a.rs", "fn a() {}", "fn a() { \"b }"));
}
