//! Where the program keeps its files if it gets a home folder of its own.

use std::path::Path;

use cruisectl::paths::Folders;

/// `has_runtime` is whether it knows a folder for sockets. A Mac has none.
pub fn folders(home: &Path, has_runtime: bool) -> Folders {
    let is_mac = cfg!(target_os = "macos");
    let (config, data) = if is_mac {
        let both = "Library/Application Support/cruisectl";
        (both, both)
    } else {
        (".config/cruisectl", ".local/share/cruisectl")
    };
    Folders {
        config: home.join(config),
        data: home.join(data),
        runtime: (has_runtime && !is_mac).then(|| home.join("run/cruisectl")),
        temp: home.to_path_buf(),
    }
}
