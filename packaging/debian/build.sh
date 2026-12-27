#!/usr/bin/env bash
set -euo pipefail
project=$(cd -- "$(dirname -- "$0")/../.." && pwd)
version=$(sed -n 's/^version = "\([^"]*\)"/\1/p' "$project/Cargo.toml" | head -1)-1
architecture=$(dpkg --print-architecture)
binary=$1
output=$(realpath -m "${2:-$project/dist}")
scratch=${TMPDIR:-"$HOME/.codex/tmp/assistant"}
[[ -x "$binary" && -d "$scratch" ]]
stage=$(mktemp -d "$scratch/rumby-deb.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT
mkdir -p "$stage/DEBIAN" "$output"
install -Dm755 "$binary" "$stage/usr/bin/rumby"
strip --strip-unneeded "$stage/usr/bin/rumby"
install -Dm644 "$project/packaging/debian/rumby.desktop" "$stage/usr/share/applications/rumby.desktop"
install -Dm644 "$project/assets/rumby.png" "$stage/usr/share/icons/hicolor/256x256/apps/rumby.png"
# Preserve the relative links in the offline documentation.
for doc in LICENSE README.md CHANGELOG.md PLAN.md docs/{README,audio,karaoke,mcp}.md \
    packaging/{README.md,macos/README.md,windows/FFmpeg-source.txt} skills/rumby/SKILL.md \
    assets/rumby.png assets/ambiances/README.md docs/media/{player,disco,rock,jazz}.webp; do
    install -Dm644 "$project/$doc" "$stage/usr/share/doc/rumby/$doc"
done
install -Dm644 "$project/NOTICE.txt" "$stage/usr/share/doc/rumby/copyright"
: "${ORT_DIR:?Indiquer le dossier ONNX Runtime Linux de la même architecture}"
install -Dm644 "$ORT_DIR/lib/libonnxruntime.so" "$stage/usr/lib/rumby/libonnxruntime.so"
install -Dm644 "$ORT_DIR/LICENSE" "$stage/usr/share/doc/rumby/ONNX-LICENSE.txt"
install -Dm644 "$ORT_DIR/ThirdPartyNotices.txt" "$stage/usr/share/doc/rumby/ONNX-ThirdPartyNotices.txt"
glibc=$(objdump -T "$stage/usr/bin/rumby" | sed -n 's/.*(GLIBC_\([0-9.]*\)).*/\1/p' | sort -V | tail -1)
[[ -n "$glibc" ]]
case "$architecture" in
    amd64) readelf -h "$stage/usr/bin/rumby" | awk '/Machine:/ { found = /X86-64/ } END { exit !found }' ;;
    arm64) readelf -h "$stage/usr/bin/rumby" | awk '/Machine:/ { found = /AArch64/ } END { exit !found }' ;;
    *) printf 'Architecture Debian non prévue par ce script : %s\n' "$architecture" >&2; exit 1 ;;
esac
cat > "$stage/DEBIAN/control" <<CONTROL
Package: rumby
Version: $version
Section: sound
Priority: optional
Architecture: $architecture
Maintainer: Rumby <rumby@localhost>
Installed-Size: $(du -sk "$stage/usr" | cut -f1)
Depends: libc6 (>= $glibc), libgcc-s1, libstdc++6, libegl1, libgl1, libwayland-client0, libx11-6, libx11-xcb1, libxcb1, libxcursor1, libxi6, libxkbcommon0, libxkbcommon-x11-0, libxrandr2, curl, ffmpeg, kdialog, pipewire, pipewire-bin, wireplumber
Description: Desktop music player for local folders and personal media servers
 Browse local music, Emby, Jellyfin, Plex and OpenSubsonic libraries.
 Includes PipeWire output, karaoke and an optional local MCP server.
CONTROL
dpkg-deb --root-owner-group --build "$stage" "$output/rumby_${version}_${architecture}.deb"
