#!/bin/sh
set -eu
export LC_ALL=C

names() {
    for file in "$1"/*.rs; do
        [ -e "$file" ] || continue
        name=$(basename "$file" .rs)
        [ "$name" = lib ] || echo "$name"
    done
}

public() {
    grep -q '^pub ' "$1/$2.rs"
}

put() {
    if [ ! -f "$1" ] || ! printf '%s' "$2" | cmp -s - "$1"; then
        printf '%s' "$2" >"$1"
    fi
}

globbed() {
    dir=$1
    out=""
    for name in $(names "$dir"); do
        if [ "$name" = testing ]; then
            out="${out}pub mod testing;
"
        else
            out="${out}mod $name;
"
        fi
    done
    uses=""
    for name in $(names "$dir"); do
        if [ "$name" != testing ] && public "$dir" "$name"; then
            uses="${uses}pub use $name::*;
"
        fi
    done
    [ -z "$uses" ] || out="$out
$uses"
    printf '%s' "$out"
}

namespaced() {
    out=""
    for name in $(names "$1"); do
        out="${out}pub mod $name;
"
    done
    printf '%s' "$out"
}

areas() {
    dir=$1
    out=$(globbed "$dir")
    entries=""
    for name in $(names "$dir"); do
        entries="${entries}        $name::AREA.named(\"$name\"),
"
    done
    printf '%s\n\nuse crate::Mount;\n\n/// Every area'"'"'s operations, mounted under `books`.\n#[rustfmt::skip]\npub const BOOKS: Mount = Mount {\n    key: "books",\n    areas: &[\n%s    ],\n};\n' "$out" "$entries"
}

[ -d crates/openbooks-core/src ] && put crates/openbooks-core/src/lib.rs "$(globbed crates/openbooks-core/src)
"
[ -d crates/openbooks-db/src ] && put crates/openbooks-db/src/lib.rs "$(namespaced crates/openbooks-db/src)
"
[ -d crates/openbooks/src/areas ] && put crates/openbooks/src/areas.rs "$(areas crates/openbooks/src/areas)
"
[ -d crates/openbooks/src ] && put crates/openbooks/src/lib.rs "$(globbed crates/openbooks/src)
"
exit 0
