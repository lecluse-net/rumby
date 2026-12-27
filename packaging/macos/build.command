#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/../.."
if [[ $(uname -s) != Darwin ]]; then
    echo "La création du DMG nécessite macOS." >&2
    exit 1
fi
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
export MACOSX_DEPLOYMENT_TARGET=12.0
export TMPDIR="$HOME/.codex/tmp/assistant"
mkdir -p "$TMPDIR" dist
xcrun --sdk macosx --show-sdk-path >/dev/null
command -v cargo >/dev/null || { echo "Installez Rust avec rustup." >&2; exit 1; }
version=$(awk -F '"' '/^version = /{print $2;exit}' Cargo.toml)
arch=$(uname -m)
case "$arch" in
    arm64) target=aarch64-apple-darwin ;;
    x86_64) target=x86_64-apple-darwin ;;
    *) echo "Architecture inconnue $arch" >&2; exit 1 ;;
esac
targets=("$target")
architectures=("$arch")
if [[ ${UNIVERSAL:-0} == 1 ]]; then
    targets=(aarch64-apple-darwin x86_64-apple-darwin)
    architectures=(arm64 x86_64)
    arch=universal
fi
stage=$(mktemp -d "$TMPDIR/rumby-mac.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT
contents="$stage/image/Rumby.app/Contents"
bin="$contents/MacOS"
resources="$contents/Resources"
mkdir -p "$bin" "$resources" "$stage/Rumby.iconset"
cp LICENSE NOTICE.txt "$resources/"
sed "s/VERSION/$version/g" packaging/macos/Info.plist > "$contents/Info.plist"
plutil -lint "$contents/Info.plist"
for size in 16 32 128 256 512; do
    icon="$stage/Rumby.iconset/icon_${size}x${size}"
    sips -z "$size" "$size" assets/rumby.png --out "$icon.png" >/dev/null
    double=$((size * 2))
    sips -z "$double" "$double" assets/rumby.png --out "$icon@2x.png" >/dev/null
done
iconutil -c icns "$stage/Rumby.iconset" -o "$resources/Rumby.icns"

# Extra tools must be relocatable. Never copy a Homebrew executable by itself.
sign() {
    if [[ -n ${CODESIGN_IDENTITY:-} ]]; then
        codesign --force --timestamp --options runtime --sign "$CODESIGN_IDENTITY" "$1"
    else
        codesign --force --sign - "$1"
    fi
}
embed() {
    lipo "$1" -verify_arch "${architectures[@]}"
    if otool -L "$1" | tail -n +2 | grep -Eq '^[[:space:]]+/(opt|usr/local|Users)/'; then
        echo "Dépendance externe dans $1" >&2
        exit 1
    fi
    install -m 755 "$1" "$2"
    sign "$2"
}
if [[ -n ${FFMPEG_DIR:-} ]]; then
    for tool in ffmpeg ffprobe; do embed "$FFMPEG_DIR/$tool" "$bin/$tool"; done
    cp "$FFMPEG_DIR/LICENSE" "$resources/FFmpeg-LICENSE"
else
    for tool in ffmpeg ffprobe; do
        command -v "$tool" >/dev/null || { echo "Installez FFmpeg avec brew install ffmpeg." >&2; exit 1; }
    done
    echo "Ce paquet utilise FFmpeg installé sur le Mac." | tee "$stage/image/FFmpeg.txt"
fi
if [[ -n ${ORT_DIR:-} ]]; then
    mkdir -p "$contents/Frameworks"
    embed "$ORT_DIR/lib/libonnxruntime.dylib" "$contents/Frameworks/libonnxruntime.dylib"
    cp "$ORT_DIR/LICENSE" "$resources/ONNX-LICENSE"
    cp "$ORT_DIR/ThirdPartyNotices.txt" "$resources/ONNX-ThirdPartyNotices.txt"
fi
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
executables=()
for target in "${targets[@]}"; do
    cargo build --release --locked --features desktop --target "$target"
    executables+=("$CARGO_TARGET_DIR/$target/release/rumby")
done
if [[ $arch == universal ]]; then
    lipo -create "${executables[@]}" -output "$bin/rumby"
    chmod 755 "$bin/rumby"
else
    install -m 755 "${executables[0]}" "$bin/rumby"
fi
lipo "$bin/rumby" -verify_arch "${architectures[@]}"
sign "$stage/image/Rumby.app"
codesign --verify --deep --strict "$stage/image/Rumby.app"
# Smoke test the signed executable, FFprobe, decoding and the default audio device.
"${FFMPEG_DIR:-$(dirname "$(command -v ffmpeg)")}/ffmpeg" -v error -f lavfi -i anullsrc=r=44100:cl=stereo -t 0.3 "$stage/check.wav"
"$bin/rumby" file "$stage/check.wav" --inspect
if [[ ${GITHUB_ACTIONS:-} != true ]]; then
    "$bin/rumby" file "$stage/check.wav" --events
fi
ln -s /Applications "$stage/image/Applications"
name="Rumby-$version-macos-$arch.dmg"
hdiutil create -volname Rumby -srcfolder "$stage/image" -format UDZO "$stage/$name"
hdiutil verify "$stage/$name"
mv "$stage/$name" "dist/$name"
(cd dist && shasum -a 256 "$name" > "$name.sha256")
echo "Paquet disponible dans $PWD/dist/$name"
