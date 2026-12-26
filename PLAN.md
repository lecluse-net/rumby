# Rumby original design and validation plan

This document records the initial KDE and Windows project brief. It includes proposals such as LAN control over HTTP and a PulseAudio compatibility path. For current behavior, see the [user guide](docs/README.md), [audio reference](docs/audio.md), and [local MCP transport](docs/mcp.md).

## Goal

Build a personal music player in Rust with Emby as the initial catalog and file source. Prioritize a Focusrite Clarett+ 2Pre USB on Linux through native PipeWire. Offer source-rate playback with sample preservation and fixed-rate playback with high-quality conversion. Keep playback and control usable on a local network during internet outages.

## Library and interface

- Connect to a local Emby account. Load artists, albums, tracks, artwork, and playlists progressively to keep a collection of roughly 64,000 tracks responsive.
- Use embedded tags and artwork with online metadata providers disabled in the test Emby library. Request the original file, verify seeking, and present a useful cause if direct playback fails.
- Compare lyrics exposed by the server with embedded tags on representative files. Display plain text and follow playback position for timed lines.
- Use a Rhythmbox-inspired layout with artist and album browsers, a central track or queue list, current artwork, a lyrics panel, and search.
- Show the device, source format, negotiated stream format, and resampling state. For example, `FLAC 16-bit / 44.1 kHz → PipeWire 24-bit / 192 kHz · resampled`. Show the PipeWire graph and device formats separately when measurable. Mark the hardware format as unconfirmed when it cannot be measured.

[Emby music library guide](https://emby.media/support/articles/Music-Naming.html) · [Emby direct streaming](https://dev.emby.media/doc/restapi/Audio-Streaming.html)

## Audio design

| Mode | Processing target | Validation target |
| --- | --- | --- |
| Bit-perfect | Decode at native precision. Disable resampling, software volume, ReplayGain, EQ, and fades. Preserve significant bits in a wider PCM container. | Check that the stream, graph, and interface follow the track rate. Compare samples at a known digital capture point. Report an unavailable or unconfirmed format. |
| Fixed rate | Use SoX Resampler (`libsoxr`) at very high quality. Bypass conversion at the target rate regardless of source depth. | Keep the output open across transitions, skips, and pauses. Confirm the graph and interface follow the target without a second conversion. Release on stop. |

The initial fixed target was 192 kHz. The reference Clarett advertises 44.1, 48, 88.2, 96, 176.4, and 192 kHz with up to 24 significant bits. Reconfigure explicitly when changing modes or target rates. During pauses or network stalls, send silence if the device needs it to keep its clock active.

- **KDE and Linux.** Select the Clarett explicitly, verify stereo routing, and test PipeWire with and without competing streams. The initial brief also considered PulseAudio for shared playback.
- **Windows.** Validate WASAPI exclusive and Focusrite USB ASIO against the same source material with the vendor driver.

The original hardware research covered Clarett routing support in Linux 6.7 and the conditions under which PipeWire can change graph rates. Test recovery after disconnecting and reconnecting USB.

[Clarett specifications](https://userguides.focusrite.com/hc/en-gb/articles/18577812159250-Clarett-2Pre-technical-specifications) · [FFmpeg resampler](https://ffmpeg.org/ffmpeg-resampler.html) · [Linux 6.7 notes](https://lkml.iu.edu/hypermail/linux/kernel/2311.0/01478.html) · [PipeWire properties](https://docs.pipewire.org/page_man_pipewire-props_7.html) · [pw-top](https://docs.pipewire.org/page_man_pw-top_1.html) · [WASAPI](https://learn.microsoft.com/windows/win32/coreaudio/device-formats) · [Focusrite driver](https://userguides.focusrite.com/hc/en-gb/articles/21546814707474-Getting-Started-with-your-Clarett-2Pre)

## Architecture and control

Use Cargo and Rust with an egui desktop interface. Separate authentication and catalog access from the playback controller. Route GUI and MCP commands through the same controller so the track, position, and queue stay consistent. Keep platform-specific outputs behind one interface that distinguishes requested formats, negotiated formats, and active processing.

Prototype playback of an original Emby FLAC through a [PipeWire stream](https://docs.pipewire.org/group__pw__stream.html), verify negotiation and transitions, then add fixed-rate conversion.

The original [Streamable HTTP proposal](https://github.com/modelcontextprotocol/modelcontextprotocol/blob/main/docs/specification/2026-07-28/basic/transports/streamable-http.mdx) called for authenticated local access, optional LAN exposure on a chosen interface, and Origin checks. The host connected to the Clarett would perform playback. A second device would send catalog or queue IDs to search, inspect the current session, control playback, and add, move, or remove queue entries. The shipped MCP bridge uses local stdio.

## Validation sequence

1. Play 16-bit and 24-bit FLAC files at 44.1 → 96 → 192 → 44.1 kHz. Record the stream, graph, and hardware formats, stereo routing, and digital capture point. Repeat with another application playing audio.
2. Repeat at a fixed 192 kHz and another supported rate. Verify bypass for matching rates, clock continuity during transitions and pauses, and recovery after a busy device, rejected format, or USB reconnection. Listen for gaps and clicks.
3. Check artist and album navigation, artwork, plain and timed lyrics, search, and queue updates with internet access disconnected and the LAN active. Verify MCP skips keep the fixed-rate stream open.
4. Repeat the device selection and transition checks on Windows with WASAPI exclusive and ASIO.
5. Test a versioned Debian package and a standalone Windows installer on clean systems without development tools. Check dependencies, menu entries, offline installation, Emby playback, upgrades preserving settings, and removal. Record OS versions and architectures.

The original single-developer estimate was three to five weeks for the KDE prototype and five to seven weeks in total including Windows and ASIO. It assumed access to the reference interface and server on both platforms.
