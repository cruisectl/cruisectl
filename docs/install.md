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

All of them need Git 2.34 or newer for your repos. On macOS, `xcode-select --install` gets it.

On other systems, such as Alpine or a Mac with an Intel processor, [use Cargo](#with-cargo).

Then run `cruisectl --demo` to try it with made-up data, or [connect Jira and GitHub](setup.md).

## Update

Stop the engine with `cruisectl stop` and run the same command again. The [changelog](../CHANGELOG.md) says what is new. cruisectl never looks for updates by itself. [Updates](reference.md#updates) says what happens if you forget to stop the engine, and how to go back to an older version.

## Another version or folder

Set one of these before `sh`:

```
curl -fsSL https://github.com/cruisectl/cruisectl/releases/latest/download/install.sh | CRUISECTL_VERSION=0.1.0 sh
curl -fsSL https://github.com/cruisectl/cruisectl/releases/latest/download/install.sh | CRUISECTL_FOLDER=~/tools sh
```

If you chose another folder, name it again when you update. Otherwise, a second cruisectl lands in `~/.local/bin`.

## Check a download

To look at the script first, [load it](https://github.com/cruisectl/cruisectl/releases/latest/download/install.sh) and read it. It is the file `scripts/install.sh` of this repository.

Each `.tar.gz` of a release and `install.sh` have a proof that they were built from this repository by GitHub, and not on somebody's computer. To check a file from the [page of the release](https://github.com/cruisectl/cruisectl/releases) with the [GitHub CLI](https://cli.github.com):

```
gh attestation verify cruisectl-x86_64-unknown-linux-gnu.tar.gz --repo cruisectl/cruisectl
```

The version for macOS is also signed, and Apple has checked it for known malware.

## With Homebrew

On a Mac with Apple silicon and on Linux, [Homebrew](https://brew.sh) can install the same files and update them together with your other programs:

```
brew install cruisectl/tap/cruisectl
```

A new version can take some hours to get there. To update only cruisectl, run `cruisectl stop` and then `brew upgrade cruisectl/tap/cruisectl`. If you already installed cruisectl in another way, such as with the command above or with Cargo, [remove it](#remove-it) first. Otherwise, your shell may start the older one. On Linux, take `bubblewrap` from your system and not from Homebrew, because some systems only let their own one work.

## With Cargo

You need Git, Rust 1.89 or newer and a C compiler. On macOS, `xcode-select --install` gets Git and the compiler. This builds the newest state of `main`, which may not be released yet:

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

If your data and tokens should go too, [delete them first](data-and-access.md#how-to-delete-everything), because that needs the program. Then run:

```
cruisectl stop
rm ~/.local/bin/cruisectl
```

If you chose another folder, remove `cruisectl` from there. If you have it from Homebrew or Cargo, run `brew uninstall cruisectl/tap/cruisectl` or `cargo uninstall cruisectl` instead of `rm`.

## Licenses

cruisectl is under the [Apache License 2.0](../LICENSE). The licenses of the libraries in it are in the file `THIRD-PARTY-LICENSES.txt` in each `.tar.gz` of a release.
