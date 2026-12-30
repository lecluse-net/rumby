<img src="assets/rumby.png" align="right" width="104" alt="Rumby app icon">

# Rumby

**A native hi-fi music player built in Rust for large personal libraries.**

Play a live album without gaps. Switch from a CD rip to a 24-bit studio recording at its original sample rate. With a compatible ASIO driver on Windows, Rumby supports **bit-perfect PCM playback**.

Browse local folders and music servers together, queue tracks across sources, or turn a second screen into a karaoke stage. Local playback works offline without an account.

**[Download Rumby](https://github.com/lecluse-net/rumby/releases/latest)** · [Audio setup](docs/audio.md) · [Watch the demos](#see-rumby-in-action) · [User guide](docs/README.md) · [Changelog](CHANGELOG.md)

## From the recording to your DAC

Choose **Source sample rate** to play a 16-bit / 44.1 kHz FLAC followed by a 24-bit / 96 kHz recording without resampling either track in Rumby. Your device needs to support both rates. Rumby carries 24-bit samples in a 32-bit PCM container, preserving all 24 bits.

> **Bit-perfect PCM on Windows**
>
> In **Settings → General → Audio output**, choose **ASIO**, select your interface’s 64-bit driver and set **Bit-perfect PCM · source sample rate**. Leave ReplayGain and the equalizer off under **Playback**. Rumby checks the driver’s actual rate and each channel’s precision. If a 24-bit track meets a 16-bit output, Rumby stops and explains the mismatch. [Check the signal path to your DAC](docs/audio.md#bit-perfect-pcm).

- **Gapless playback** is on by default. Rumby prepares the next track in advance and keeps one continuous PCM stream for compatible tracks. A rate change can require reopening the device.
- **High-quality resampling** lets you keep your DAC at a fixed rate up to 192 kHz. Rumby bypasses conversion when rates match. Otherwise it uses double precision, 4 dB of headroom and, when available, SoXR at 33-bit precision.
- **Optional sound controls** include album or track ReplayGain and a ten-band equalizer from 31 Hz to 16 kHz. Both start disabled.

[Compare ASIO, WASAPI exclusive and shared, PipeWire and Core Audio](docs/audio.md#choose-an-output)

## Built for large music libraries

Keep your CD rips on a local drive and your high-resolution albums on a NAS. Rumby combines local folders, [Emby, Jellyfin, Plex, Navidrome and OpenSubsonic](docs/README.md#music-servers) in a single library, queue and set of local playlists.

- **Start browsing while servers sync.** Rumby keeps a local SQLite catalog with cached artwork and track details. If one server is offline, the others can still update.
- **Add an album without reanalyzing the collection.** Folder scans check for changes and reuse metadata for unchanged files. Optional [artwork, tag and lyrics lookups](docs/README.md#after-each-scan) update the index without rewriting your music files.
- **Scroll long lists and find a specific edition.** The native Rust interface uses egui to draw just the visible rows of the track list and queue. Filter by artist, album, genre or year, then use **Quality** to isolate, for example, 24-bit / 96 kHz FLACs.
- **Build [smart playlists](docs/README.md#playlists)** from favorites, genres and listening history. Rumby remembers your queue and playback position between sessions.

## Beyond the listening room

- **[Karaoke on a second screen](docs/karaoke.md#sing-on-a-second-screen).** Keep the queue on your desktop while timed lyrics, lights and dancers follow the music. Choose from 22 themes with animations that scale up to 4K.
- **[Local vocal separation](docs/karaoke.md#instrumental-playback).** Rumby can prepare a FLAC backing track on your CPU while the original plays. After the initial model download, processing runs locally.
- **Playback controls.** Use the always-on-top mini player, media keys on Windows and KDE, or the optional [local MCP server](docs/mcp.md).

## See Rumby in action

Select a preview to open a **10-second video with sound**. All four clips show Rumby playing the same instrumental track with timed lyrics. The karaoke previews include flashing lights.

| Library and player | Karaoke · Disco |
| :---: | :---: |
| [![Rumby playing a track with live meters, waveform and lyrics](docs/media/player.webp)][player] | [![Dancers and a mirror ball on the nightclub floor](docs/media/disco.webp)][disco] |
| **Karaoke · Rock** | **Karaoke · Jazz** |
| [![Lyrics under moving spotlights on an outdoor stage](docs/media/rock.webp)][rock] | [![Timed lyrics in a jazz club](docs/media/jazz.webp)][jazz] |

[player]: https://github.com/lecluse-net/rumby/raw/refs/heads/main/docs/media/player.mp4
[disco]: https://github.com/lecluse-net/rumby/raw/refs/heads/main/docs/media/disco.mp4
[rock]: https://github.com/lecluse-net/rumby/raw/refs/heads/main/docs/media/rock.mp4
[jazz]: https://github.com/lecluse-net/rumby/raw/refs/heads/main/docs/media/jazz.mp4

## Install

Choose your installer from [Rumby 1.2.0 on GitHub](https://github.com/lecluse-net/rumby/releases/tag/1.2.0). The release also includes `SHA256SUMS` to verify your download.

| System | Package | Audio output |
| --- | --- | --- |
| Debian 13, amd64 | `rumby_1.2.0-1_amd64.deb` | PipeWire |
| Windows 10 or 11, x64 | `Rumby-1.2.0-windows-x64-setup.exe` | WASAPI shared or exclusive, ASIO |
| macOS 12 or later, Intel and Apple Silicon | `Rumby-1.2.0-macos-universal.dmg` | Core Audio |

See the [installation notes](docs/README.md#installation) for dependencies, signing status, and macOS testing limits.

## Play your first album

1. Open **Settings → Music sources → + Add source → Local folder**. On a fresh installation, Rumby opens the sources page for you.
2. Name the source, choose your music directory, and click **Save sources and scan**. Subfolders are included.
3. Open **Library → Albums**, select an album, and double-click a track. Press **Space** to pause or **K** to open karaoke.

For a single file, press **Ctrl+O** or drop it onto the player.

## What’s new in 1.2.0

The [karaoke crowd](docs/karaoke.md#how-the-visuals-follow-the-music) has six new dance sequences. Watch pairs mirror cross-steps and skater steps, then trade places. In the Rap / Hip-hop theme, the skyline lights up from bass on the left to treble on the right.

[Full release notes](CHANGELOG.md)

## Run from source

Use a current stable Rust toolchain, FFmpeg and FFprobe. On a Linux desktop with PipeWire, OpenGL, WirePlumber, curl, and KDialog, clone the repository and run the launcher.

```sh
git clone https://github.com/lecluse-net/rumby.git
cd rumby
./start.sh
```

The first build may take several minutes. The equivalent Cargo command is `cargo run --release --locked --features desktop -- gui`. See [build and test instructions](packaging/README.md) for all three platforms.

## Where to go next

- [Connect a music server](docs/README.md#music-servers) and learn which features depend on Emby.
- [Move playlists between computers](docs/README.md#playlist-transfers) or [back up your settings](docs/README.md#settings-and-cache).
- [Troubleshoot playback and scanning](docs/README.md#troubleshooting).
- [Read the original design and validation plan](PLAN.md).

## License

Rumby is free software distributed under the [CeCILL 2.1 license](LICENSE). Articles 8 and 9 describe the limits on liability and warranty. Third-party components retain their own licenses.
