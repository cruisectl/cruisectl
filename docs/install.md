# Install and update

```
curl -fsSL https://github.com/cruisectl/cruisectl/releases/latest/download/install.sh | sh
```

This loads the newest version for your system, compares it with the checksums of the release and puts one file, `cruisectl`, into `~/.local/bin`. It needs no administrator rights and changes nothing else. If your shell doesn't look into that folder yet, it shows the line that you need.

| System | What it needs |
|---|---|
| Linux, `x86_64` or `aarch64` | glibc 2.36 or newer, as in Debian 12 and Ubuntu 24.04. Agents need `bubblewrap` 0.8 or newer. |
| [Windows with WSL 2](windows.md) | the same as Linux |
| [macOS](macos.md) | Apple silicon |

On other systems, such as Alpine or a Mac with an Intel processor, [use Cargo](#with-cargo).

Then run `cruisectl --demo` to try it with made-up data, or [connect Jira and GitHub](setup.md).

## Update

Stop the engine with `cruisectl stop` and run the same command again. The [changelog](../CHANGELOG.md) says what is new. cruisectl never looks for updates by itself. [Updates](reference.md#updates) says what happens if you forget to stop the engine, and how to go back to an older version.

## Another version or folder

Set one of these before `sh`:

```
curl -fsSL https://github.com/cruisectl/cruisectl/releases/latest/download/install.sh | CRUISECTL_VERSION=0.1.0 sh
curl -fsSL https://github.com/cruisectl/cruisectl/releases/latest/download/install.sh | CRUISECTL_FOLDER=/opt/tools sh
```

## Check a download

To look at the script first, [load it](https://github.com/cruisectl/cruisectl/releases/latest/download/install.sh) and read it. It is the file `scripts/install.sh` of this repository.

Each file of a release has a proof that it was built from this repository by GitHub, and not on somebody's computer. To check one from the [page of the release](https://github.com/cruisectl/cruisectl/releases) with the [GitHub CLI](https://cli.github.com):

```
gh attestation verify cruisectl-x86_64-unknown-linux-gnu.tar.gz --repo cruisectl/cruisectl
```

The version for macOS is also signed, and Apple has checked it for known malware.

## With Cargo

You need Git, Rust 1.89 or newer and a C compiler. On macOS, `xcode-select --install` gets the last one. This builds the newest state of `main`, which may not be released yet:

```
cargo install --locked --git https://github.com/cruisectl/cruisectl
```

For a release, add its tag, such as `--tag v0.1.0`.

## With Nix

On Linux, you can try cruisectl without installing it:

```
nix run github:cruisectl/cruisectl -- --demo
```

## Remove it

```
cruisectl stop
rm ~/.local/bin/cruisectl
```

If you built it with Cargo, run `cargo uninstall cruisectl` instead of `rm`. [Data and access](data-and-access.md) says where your data and tokens are, and how to delete them.

## Licenses

cruisectl is under the [Apache License 2.0](../LICENSE). The licenses of the libraries in it are in the file `THIRD-PARTY-LICENSES.txt` in each `.tar.gz` of a release.
