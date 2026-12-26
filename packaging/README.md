# Build and test Rumby

[Project home](../README.md) · [Install a release](../docs/README.md#installation) · [macOS packaging](macos/README.md)

Run these commands from the repository root. Use a current stable Rust toolchain with Cargo. The manifest declares Rust 1.88 for the core package. Desktop dependencies can require newer Rust. For reproducible release builds, use Rust 1.97.1 or later and the committed lockfile.

## Desktop build

Install FFmpeg and FFprobe for playback, curl for remote requests, and a working graphics stack. Linux also uses PipeWire tools, WirePlumber, and KDialog. On Debian, the development environment can be prepared with the following packages in addition to Rust.

```sh
sudo apt install build-essential pkg-config libgl1 libegl1 libxkbcommon0 libxkbcommon-x11-0 \
  libwayland-client0 libx11-xcb1 libxcursor1 libxi6 libxrandr2 \
  pipewire pipewire-bin wireplumber kdialog ffmpeg curl
cargo build --release --locked --features desktop
./target/release/rumby gui
```

For a development build, run `cargo run --locked --features desktop -- gui`. For the command-line player alone, omit the desktop feature. See the [audio reference](../docs/audio.md) for inspection commands.

## Tests

```sh
cargo fmt --all -- --check
cargo test --release --locked --features desktop
```

The standard suite includes loopback HTTP tests. The following command also exercises FFmpeg, the SQLite folder index, and the media relay. Use an existing writable scratch directory. The test for the full vocal separation model is excluded because it needs a separate audio fixture and runtime.

```sh
mkdir -p "$HOME/.codex/tmp/assistant"
export TMPDIR="$HOME/.codex/tmp/assistant"
export RUMBY_TEST_SCRATCH="$TMPDIR"
cargo test --release --locked --features desktop -- --include-ignored --skip desktop::instrumental::real_model
```

To run the model test separately, set `RUMBY_TEST_SONG` to an audio file you can use and provide ONNX Runtime. The model may download on first use.

## Debian package

Build on Debian 13 for compatibility with its glibc. Install `dpkg-dev` and GNU Binutils. The script uses `dpkg-deb`, `strip`, `objdump`, and `readelf`. It checks the binary architecture and derives the minimum glibc version from the executable.

```sh
export ORT_DIR=/path/to/onnxruntime-linux-x64-1.22.0
cargo build --release --locked --features desktop
packaging/debian/build.sh target/release/rumby
```

The package is written to `dist/`. The script takes the binary as its first argument and an optional output directory as its second. For container builds, set `CARGO_TARGET_DIR` and `TMPDIR` to writable locations and pass the corresponding binary path.

## Windows x64 from Linux

Install MinGW-w64, NSIS, and GNU Binutils. Extract a Windows x64 **release full** archive from [Gyan’s FFmpeg builds](https://www.gyan.dev/ffmpeg/builds/). The supplied directory must contain `bin/ffmpeg.exe`, `bin/ffprobe.exe`, `LICENSE`, and `README.txt`. The packaging script checks for libsoxr support.

```sh
export ORT_DIR=/path/to/onnxruntime-win-x64-1.22.0
rustup target add x86_64-pc-windows-gnu
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc
export CARGO_PROFILE_RELEASE_STRIP=symbols
packaging/windows/build.sh /path/to/ffmpeg-full_build
```

The installer goes into `dist/`. FFmpeg and FFprobe ship as separate executables with their distribution notices. Install the vendor's x64 ASIO driver independently. See [FFmpeg source information](windows/FFmpeg-source.txt).

## Runtime archives

Extract the CPU build of [ONNX Runtime 1.22.0](https://github.com/microsoft/onnxruntime/releases/tag/v1.22.0) for the target platform. Set `ORT_DIR` to the extracted folder containing the library, license, and third-party notices. The Linux and Windows scripts require this directory.

For historical builds, the SHA-256 digests recorded for Rumby 0.1.4 were as follows.

```text
8344d55f93d5bc5021ce342db50f62079daf39aaafb5d311a451846228be49b3  onnxruntime-linux-x64-1.22.0.tgz
174c616efc0271194488642a72f1a514e01487da4dfe84c49296d66e40ebe0da  onnxruntime-win-x64-1.22.0.zip
```

The first Rumby 0.1.0 package used `ffmpeg-9.1-essentials_build` with SHA-256 `b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd`. Current Windows builds require the full build described above.
