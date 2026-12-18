#!/usr/bin/env bash
set -euo pipefail
project=$(cd -- "$(dirname -- "$0")/../.." && pwd)
target=x86_64-pc-windows-gnu
ffmpeg=$(realpath "$1")
output=$(realpath -m "${2:-$project/dist}")
version=$(sed -n 's/^version = "\([^"]*\)"/\1/p' "$project/Cargo.toml" | head -1)
target_dir=$(realpath -m "${CARGO_TARGET_DIR:-$project/target}")
test -f "$ffmpeg/bin/ffmpeg.exe"
test -f "$ffmpeg/bin/ffprobe.exe"
test -f "$ffmpeg/LICENSE"
test -f "$ffmpeg/README.txt"
if ! LC_ALL=C strings "$ffmpeg/bin/ffmpeg.exe" | grep -E -- '(^|[[:space:]])--enable-libsoxr([[:space:]]|$)' >/dev/null; then
    printf '%s\n' 'FFmpeg doit inclure libsoxr. Utilise une archive Windows x64 « release full ».' >&2
    exit 1
fi
export TMPDIR="${TMPDIR:-$HOME/.codex/tmp/assistant}"
stage=$(mktemp -d "$TMPDIR/rumby-windows.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT
installer="Rumby-$version-windows-x64-setup.exe"
mkdir -p "$output"
cargo build --manifest-path "$project/Cargo.toml" --target-dir "$target_dir" \
    --release --locked --features desktop --target "$target"
makensis "-DVERSION=$version" "-DRUMBY_BIN=$target_dir/$target/release/rumby.exe" \
    "-DORT_DIR=${ORT_DIR:?Indiquer le dossier ONNX Runtime Windows x64}" "-DFFMPEG_DIR=$ffmpeg" "-DOUTPUT=$stage/$installer" \
    "$project/packaging/windows/rumby.nsi"
mv -- "$stage/$installer" "$output/$installer"
