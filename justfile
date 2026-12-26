# The quality gates. CI runs the same recipes.

set shell := ["bash", "-euo", "pipefail", "-c"]

rust_version := `sed -n 's/^rust-version = "\(.*\)"$/\1/p' Cargo.toml`

coverage_rules := "--fail-under-lines 90 --ignore-filename-regex 'src/main\\.rs$'"
coverage_parts := "target/coverage-parts"
coverage_programs := coverage_parts / "programs.tar.zst"

# List the recipes
default:
    @just --list

# Run every gate that needs no GitHub
check: format lint minimum-rust test dependencies spelling secrets

# Check the format; `cargo fmt` fixes it
format:
    cargo fmt --check

# Run Clippy, with warnings as errors
lint:
    cargo clippy --locked --all-targets -- -D warnings

# Build with the oldest Rust version that Cargo.toml promises
minimum-rust: (need "rustup" "https://rustup.rs")
    cargo +{{ rust_version }} check --locked --all-targets

# Build the program as it is released
release-build:
    cargo build --release --locked

# Nextest leaves out the examples in doc comments, so Cargo runs those, with the
# first part. `slice` deals out the tests one by one, so that each of them is in
# exactly one part.

# Run the tests, or one part of them, such as `just test 2/3`
test part="1/1": (need "cargo-nextest" "cargo install --locked cargo-nextest")
    cargo nextest run --locked --no-tests=fail --partition slice:{{ part }}
    {{ if part =~ '^1/' { "cargo test --doc --locked" } else { "" } }}

# Tests stop the program at some of its steps. This stops it at every one, which
# takes a few minutes.

# Let the program crash at each step of a commit, a merge and an undo
crashes: (need "cargo-nextest" "cargo install --locked cargo-nextest")
    cargo nextest run --locked --no-tests=fail --run-ignored only -E 'test(/git::tests::crashes::/)'

# With `CI` set, the tests for agents fail without a sandbox instead of being
# skipped. This says why before they run.

# Show the version of bubblewrap and run a tiny sandbox
sandbox: (need "bwrap" "the package bubblewrap")
    bwrap --version
    bwrap --unshare-user --unshare-pid --disable-userns --ro-bind / / --proc /proc --dev /dev true \
        || { echo "bubblewrap can't make a sandbox here. On Ubuntu, AppArmor may forbid it: see kernel.apparmor_restrict_unprivileged_userns."; exit 1; }

# Some tests kill the engine, which can leave a half-written profile;
# `--failure-mode all` skips it. Lost data only lowers the coverage.
# Nextest runs each test in a process of its own. In a shared one, a test that
# starts a program holds the locked files of the others for a moment.

# Run the tests and measure how many lines they reach
coverage: (need "cargo-llvm-cov" "cargo install --locked cargo-llvm-cov") (need "cargo-nextest" "cargo install --locked cargo-nextest")
    cargo llvm-cov nextest --locked --no-tests=fail --failure-mode all {{ coverage_rules }}

# CI measures the coverage in parts and joins them. Each test leaves about 5 MB,
# so a part hands over only their sum. The report reads the measured programs
# too, and they are the same in every part, so the first one hands them over.

# Measure one part of the coverage, such as `just coverage-part 2/3`
coverage-part part: (need "cargo-llvm-cov" "cargo install --locked cargo-llvm-cov") (need "cargo-nextest" "cargo install --locked cargo-nextest")
    rm -rf {{ coverage_parts }}
    mkdir -p {{ coverage_parts }}
    cargo llvm-cov clean --workspace --profraw-only
    cargo llvm-cov nextest --locked --no-tests=fail --no-report --partition slice:{{ part }}
    find target/llvm-cov-target -name '*.profraw' > {{ coverage_parts }}/profiles.txt
    "$(rustc --print target-libdir)/../bin/llvm-profdata" merge --sparse --failure-mode=all \
        --input-files={{ coverage_parts }}/profiles.txt --output={{ coverage_parts }}/part-{{ replace(part, "/", "-of-") }}.profraw
    rm {{ coverage_parts }}/profiles.txt
    {{ if part =~ '^1/' { "cargo llvm-cov nextest-archive --locked --archive-file " + coverage_programs } else { "" } }}

# Join the parts in target/coverage-parts and check the coverage of all tests
coverage-report: (need "cargo-llvm-cov" "cargo install --locked cargo-llvm-cov")
    #!/usr/bin/env bash
    set -euo pipefail
    parts=({{ coverage_parts }}/part-*-of-*.profraw)
    total="${parts[0]##*-of-}"
    total="${total%.profraw}"
    [ "${#parts[@]}" = "$total" ] || { echo "Parts of the coverage are missing. Found: ${parts[*]}"; exit 1; }
    mkdir -p target/llvm-cov-target
    cp "${parts[@]}" target/llvm-cov-target/
    cargo llvm-cov report --nextest-archive-file {{ coverage_programs }} {{ coverage_rules }}

# If cargo-machete cannot read a manifest, it only prints that and is content.

# Look for security holes, unsuitable licenses and unused dependencies
dependencies: (need "cargo-deny" "cargo install --locked cargo-deny") (need "cargo-machete" "cargo install --locked cargo-machete")
    cargo deny --locked check
    cargo machete 2>&1 | tee -a /dev/stderr | { ! grep "error when handling" >/dev/null; }

# Check the spelling; `typos --write-changes` fixes it
spelling: (need "typos" "cargo install --locked typos-cli")
    typos

# Gitleaks is content with an empty or shortened history, so both are checked.

# Look for secrets in the whole Git history
secrets: (need "gitleaks" "https://github.com/gitleaks/gitleaks#installing")
    @[ "$(git rev-parse --is-shallow-repository)" = false ] || { echo "This clone lacks older commits. Get them with: git fetch --unshallow"; exit 1; }
    gitleaks git --no-banner --no-color --redact --verbose 2>&1 | tee -a /dev/stderr | grep -E '\b[1-9][0-9]* commits scanned' >/dev/null

[private]
need tool install:
    @command -v {{ tool }} >/dev/null || { echo "{{ tool }} is missing. To install it: {{ install }}"; exit 1; }
