# Rumby on macOS

[Build overview](../README.md) · [User guide](../../docs/README.md)

The [1.1.1 universal disk image](https://github.com/lecluse-net/rumby/releases/tag/1.1.1) targets Intel and Apple Silicon on macOS 12 or later. Drag Rumby into Applications and install FFmpeg and FFprobe with `brew install ffmpeg`. Instrumental playback also needs ONNX Runtime. The app is signed ad hoc and has no Apple notarization. Window behavior and audio playback still need validation on Mac hardware.

## Build a disk image

Install [Apple’s command line tools](https://developer.apple.com/documentation/xcode/installing-the-command-line-tools) with `xcode-select --install`, then install [stable Rust](https://rustup.rs/). Install FFmpeg and connect an audio output for the playback check. From the repository root, run the following command.

```sh
bash packaging/macos/build.command
```

The script builds for the host architecture, creates the icon, signs the app, verifies the signature, and runs an inspection and playback test with a short silent track. It places the architecture-specific DMG and SHA-256 digest in `dist/`. The deployment target is macOS 12.

For the universal release, run `rustup target add aarch64-apple-darwin x86_64-apple-darwin` and then `UNIVERSAL=1 bash packaging/macos/build.command`. Any bundled tools must also contain both architectures. GitHub Actions checks the signature, both architectures, file inspection and the disk image. The playback test requires an audio device and runs locally.

| Optional variable | Purpose |
| --- | --- |
| `FFMPEG_DIR` | Bundle standalone `ffmpeg` and `ffprobe` binaries and their `LICENSE`. Otherwise Rumby checks the app bundle and common Homebrew paths. |
| `ORT_DIR` | Bundle ONNX Runtime 1.22 or later from a directory containing `lib/libonnxruntime.dylib`, `LICENSE`, and `ThirdPartyNotices.txt`. |
| `CODESIGN_IDENTITY` | Select a signing identity. Public distribution requires a separate notarization step. |

Check the redistribution terms of any bundled binaries before publishing.

## Test checklist

- Scan a folder containing at least two tracks. Check play, pause, resume, seeking, and transition to the next track.
- Select a Core Audio device, then switch back to the default. Try 44.1 kHz and 48 kHz sources. The system mixer can convert rates.
- Resize the mini player, press **F** twice, and confirm the saved width after restarting.
- Open karaoke in a separate window and close it.

In-app keyboard shortcuts are available. Global macOS media keys are not integrated. Settings live under `~/Library/Application Support/rumby` and cache files under `~/Library/Caches/rumby`.
