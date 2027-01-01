/// It looks like a login. Built here, so that no scanner for secrets finds one in this repo.
pub fn token() -> String {
    format!("{}{}", "ghp_", "a1B2".repeat(10))
}

/// The first or the last line of a private key: `BEGIN` or `END`.
pub fn key_edge(word: &str) -> String {
    format!("-----{word} {} KEY-----", "PRIVATE")
}
