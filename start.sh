#!/bin/sh
set -eu

CDPATH='' cd -- "$(dirname -- "$0")"
if ! command -v cargo >/dev/null 2>&1; then
    PATH="$HOME/.cargo/bin:$PATH"
    export PATH
fi
if [ "$#" -eq 0 ]; then
    set -- gui
fi
exec cargo run --release --locked --quiet --features desktop -- "$@"
