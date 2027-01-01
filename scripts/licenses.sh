#!/usr/bin/env bash
# Prints the licenses of all libraries that are in the program for one system, each with the
# texts that its own package brings, since those name the authors. Ready-made lists such as
# those of cargo-about often have the general text of a license instead.
#
# It also has to run in the Bash 3.2 and with the sed and awk of macOS.
set -euo pipefail
export LC_ALL=C

fail() {
    echo "$1" >&2
    exit 1
}

target=${1:-}
[ -n "$target" ] || fail "Say for which system, such as: just licenses x86_64-unknown-linux-gnu"
cd "$(dirname "$0")/.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# Lines such as `serde 1.0.0|MIT OR Apache-2.0`. A crate of this repository has its path there.
cargo tree --locked --package cruisectl --edges normal,no-proc-macro --target "$target" \
    --prefix none --format '{p}|{l}' >"$work/tree"
sed -n -e '/ (\//d' -e 's/^\([^ ]*\) v\([^ |]*\)[^|]*|\(.*\)$/\1 \2|\3/p' "$work/tree" |
    sed 's/ (\*)$//' | sort -u >"$work/libraries"
[ -s "$work/libraries" ] || fail "Cargo names no libraries for $target."
cargo metadata --locked --format-version 1 --filter-platform "$target" |
    grep -o '"manifest_path":"[^"]*"' | sed -e 's/^"manifest_path":"//' -e 's/\/Cargo\.toml"$//' >"$work/folders"

# Lines such as `<hash of the text>|serde 1.0.0|LICENSE-MIT|/the/folder/LICENSE-MIT`.
while IFS='|' read -r library license; do
    folder=$(grep "/${library/ /-}\$" "$work/folders") || fail "Where is the code of $library?"
    (cd "$folder" && find . -type f \
        \( -iname 'licen[cs]e*' -o -iname 'copying*' -o -iname 'copyright*' \
        -o -iname 'notice*' -o -iname 'unlicense*' -o -ipath '*licen[cs]es/*' \) \
        ! -name '*.rs' ! -name '*.py' ! -name '*.pl' ! -name '*.go' | sed 's/^\.\///' | sort) >"$work/files"
    if [ -s "$work/files" ]; then
        while read -r file; do
            echo "$(git hash-object --no-filters "$folder/$file")|$library|$file|$folder/$file"
        done <"$work/files"
    else
        # Its text is the same for everybody, and names nobody.
        [[ $license =~ ^Apache-2\.0$|^Apache-2\.0( OR |/)[^/\ ]+$|^[^/\ ]+( OR |/)Apache-2\.0$ ]] ||
            fail "$library has no text of its license ($license) in its package."
        echo "$(git hash-object --no-filters LICENSE)|$library|Apache-2.0|$PWD/LICENSE"
    fi
done <"$work/libraries" >"$work/texts"

standard=$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html
[ -f "$standard" ] || fail "Rust has no list of the licenses in its standard library: $standard"

line=$(printf '%080d' 0 | tr 0 -)
{
    echo "cruisectl for $target contains these libraries. Below are their licenses."
    echo
    sed 's/^\([^ ]*\) \([^|]*\)|\(.*\)$/\1 \2, \3, https:\/\/crates.io\/crates\/\1\/\2/' "$work/libraries"
    echo
    echo "It also contains SQLite, which is in the public domain, and the standard library of Rust,"
    echo "whose licenses are at the end."
    # Equal texts come together, in the order of the first library that has them.
    awk -F '|' '!($1 in first) { first[$1] = NR } { print first[$1] "|" $0 }' "$work/texts" |
        sort -t '|' -s -n -k 1,1 >"$work/sorted"
    before='' path=''
    while IFS='|' read -r number _ library file next; do
        if [ "$number" != "$before" ]; then
            [ -z "$path" ] || { echo && cat "$path"; }
            printf '\n%s\n' "$line"
        fi
        echo "$library: $file"
        before=$number path=$next
    done <"$work/sorted"
    echo && cat "$path"
    printf '\n%s\n' "$line"
    sed -e '1,/<body>/d' -e 's/<[^>]*>//g' -e 's/&#34;/"/g' -e "s/&#39;/'/g" \
        -e 's/&#60;/</g' -e 's/&#62;/>/g' -e 's/&#38;/\&/g' "$standard" | cat -s
} >"$work/all"
cat "$work/all"
