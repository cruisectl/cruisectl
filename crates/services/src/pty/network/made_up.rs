//! What programs in the sandbox ask the network for, for tests.

use super::hello::made_up::hello;

/// The one listed host, and an address on the internet that nobody here uses.
pub const HOST: &str = "api.example.com";

/// Asks the proxy for this host in bash, says hello to the other one, and shows what
/// comes back.
pub fn ask(host: &str, named: &str) -> String {
    let bytes = hello(named).into_iter();
    let bytes: String = bytes.map(|byte| format!("\\x{byte:02x}")).collect();
    format!(
        "exec 9<>/dev/tcp/127.0.0.1/${{HTTPS_PROXY##*:}}
         printf 'CONNECT {host}:443 HTTP/1.1\\r\\n\\r\\n{bytes}' >&9
         head -n 3 <&9 | tr -d '\\r'; exec 9<&-"
    )
}
