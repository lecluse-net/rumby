<img src="assets/rumby.png" align="right" width="104" alt="Rumby app icon">

# Rumby

**A desktop music player for your own collection.** Point Rumby at a folder, choose an audio output, and start listening. Local playback works offline without an account or a media server.

If your collection spans several machines, bring local folders, Emby, Jellyfin, Plex, and Navidrome or OpenSubsonic into one library. Build a queue across sources, follow the lyrics, or move karaoke to a second screen.

[User guide](docs/README.md) · [Audio and command line](docs/audio.md) · [Karaoke](docs/karaoke.md) · [Changelog](CHANGELOG.md) · [Build packages](packaging/README.md)

## Play your first album

1. Open **Settings → Music sources → + Add source → Local folder**. On a fresh installation, Rumby opens the sources page for you.
2. Name the source, choose your music directory, and click **Save sources and scan**. Subfolders are included.
3. Open **Library → Albums**, select an album, and double-click a track. Press **Space** to pause or **K** to open karaoke.

For a single file, press **Ctrl+O** or drop it onto the player.

## What you can do

- **Browse by artist, album, genre, or year.** Combine favorites and listening history with smart playlist rules. Queue an album and return to the original list when it ends.
- **Choose how audio reaches your device.** Use the source sample rate or set a fixed output rate. Gapless playback, ReplayGain, a ten-band equalizer, and a live waveform are built in.
- **Sing along.** Follow timed lyrics, prepare an instrumental track locally, or use one of 22 karaoke themes. Stage lighting and movement respond to the music.
- **Control the player from another app.** Use system media keys on Windows and KDE, or enable the optional [local MCP server](docs/mcp.md).

<p align="center">
  <img src="assets/ambiances/jazz.jpg" width="32%" alt="Jazz club with a saxophone and warm stage lights">
  <img src="assets/ambiances/rock.jpg" width="32%" alt="Outdoor rock stage at dusk">
  <img src="assets/ambiances/cinema.jpg" width="32%" alt="Cinema landscape with a castle and waterfalls">
</p>

*Jazz, Rock, and Cinema backgrounds from Rumby’s karaoke collection.*

## Install

The latest tagged release is **1.1.0**. Choose the package for your system from the release files.

| System | Package | Audio output |
| --- | --- | --- |
| Debian 13, amd64 | `rumby_1.1.0-1_amd64.deb` | PipeWire |
| Windows 10 or 11, x64 | `Rumby-1.1.0-windows-x64-setup.exe` | WASAPI shared or exclusive, ASIO |
| macOS 12 or later, Intel and Apple Silicon | `Rumby-1.1.0-macos-universal.dmg` | Core Audio |

See the [installation notes](docs/README.md#installation) for dependencies, signing status, and macOS testing limits.

## What’s new in 1.1.0

- [Fill gaps in a local collection](docs/README.md#after-each-scan) using filenames, online tags and covers, or lyrics. Enable each option separately for each folder.
- [Follow lyrics](docs/karaoke.md#lyrics) from adjacent text files and supported audio tags. Server tracks use the current playback stream.
- [Keep listening on slow connections](docs/audio.md) with a larger buffer for server tracks and automatic retries for temporary failures.
- [Choose the animation quality](docs/karaoke.md#animation-quality) for a 4K karaoke screen or a smaller machine. Automatic mode starts at the highest quality.
- Close the main window immediately. Rumby saves playback progress in the background.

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
