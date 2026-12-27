# Audio output and command line

[User guide](README.md) · [Karaoke](karaoke.md) · [Build instructions](../packaging/README.md)

## Choose an output

Open **Settings → General → Audio output**. Select a device and sample rate, then save. A change to the audio path can restart playback at the current position. Use **Stop** to release the device.

| Goal | Choice | What to check |
| --- | --- | --- |
| Hear other Windows applications | WASAPI shared | Automatic mode follows the Windows mixer rate. |
| Reserve a Windows device for Rumby | WASAPI exclusive | The device must accept the requested format. Another app may already own it. |
| Use an ASIO interface | ASIO with the manufacturer's x64 driver | The first driver outputs receive the PCM channels. Check routing on a multichannel interface. |
| Play through a Linux desktop | PipeWire | Check the selected node, graph rate, and device rate separately. |
| Play on a Mac | Core Audio | The system mixer can convert the sample rate. |

On Windows the desktop defaults to WASAPI exclusive with automatic device maximum. Rumby tests common rates and those the device advertises for the channel count. It prefers 32-bit integer PCM, then 24-bit. It adds triangular dither when reducing integer precision.

## Bit-perfect PCM

Bit-perfect playback means that the PCM samples reaching a given point in the audio path match the decoded source samples. A wider container can carry the same values. For example, a 24-bit sample fits in a 32-bit word with eight padding bits.

1. **Start with a known lossless file.** Try a local 24-bit / 96 kHz FLAC. If you use a music server, make sure it sends the original file without transcoding.
2. **Turn off processing.** Under **Settings → General → Playback**, disable ReplayGain and the equalizer. Use the original track, with instrumental mode off. Disable any driver effects and keep digital gain at unity along the path you want to check.
3. **Choose the output** under **Settings → General → Audio output** and save. Use the settings below for your platform.
4. **Check the result.** A DAC showing 96 kHz confirms the rate it receives. To verify the samples themselves, capture the digital output at a known point, align it with the decoded source, account for padding bits and compare the sample values channel by channel.

| Output | How to follow the recording |
| --- | --- |
| Windows · ASIO | Select **Bit-perfect PCM · source sample rate**. Rumby checks the driver’s actual rate and each channel’s precision. This mode accepts integer PCM up to 32 bits and rejects floating-point PCM sources. |
| Windows · WASAPI exclusive | Select **Source sample rate**. The default automatic maximum can resample lower-rate tracks. Check the device format because reducing precision introduces dither. |
| Linux · PipeWire | Change the desktop default of 192 kHz to **Source sample rate** and leave **Allow PipeWire resampling** unchecked. [Compare the stream, graph and hardware rates](#linux-command-line). |
| macOS · Core Audio | **Source sample rate** is the default. Check the device rate in Audio MIDI Setup. The system mixer can still convert the signal. |

## Sample rates and processing

**Source sample rate** requests the track’s rate. For example, a 44.1 kHz file followed by a 96 kHz file can require reopening the device. ASIO’s **Bit-perfect PCM · source sample rate** requires a compatible driver format and reports a failure if the driver cannot preserve the source precision.

**Fixed rate** keeps one target across tracks. At 192 kHz, Rumby resamples a 44.1 kHz track and bypasses the resampler for a 192 kHz track. When conversion is needed, Rumby prefers SoXR at 33-bit precision. Older FFmpeg builds without SoXR can use SWR with a 256-tap Kaiser filter. Conversion uses double precision and 4 dB of headroom to reduce clipping risk.

Open **Settings → General → Playback** to adjust how Rumby handles transitions and volume.

- **Gapless playback** is on by default. Rumby prepares the next known track during the last 12 seconds. A late download, an unresolved shuffle choice, or an incompatible PCM format can interrupt a transition.
- **ReplayGain** uses track or album gain when present. Tracks without gain information retain their level.
- **Equalizer** offers ten bands from 31 Hz to 16 kHz, ±12 dB per band, and four presets. Positive boosts also lower the overall level to limit clipping.

ReplayGain and the equalizer start disabled. Leave them off for [bit-perfect playback](#bit-perfect-pcm).

## Buffering and transitions

Local files start after half a second of decoded audio and buffer up to ten seconds ahead. Server tracks start after two seconds of decoded audio and buffer up to thirty seconds ahead. Shorter tracks start as soon as decoding finishes. The queue is capped at 32 MiB, so high sample rates and multichannel output can reduce the time available.

On server tracks, Rumby waits for playback to begin before downloading the original for waveform and lyrics analysis. The initial wait can be longer on a slow link. A sustained transfer rate below the track’s bitrate will eventually exhaust the buffer.

Rumby allows 30 seconds to connect and tolerates about two minutes without incoming audio data before trying to reconnect. If the buffer runs dry, Rumby rebuilds the initial reserve before resuming to reduce repeated dropouts. Resuming at the next byte requires a server that supports HTTP byte ranges. Direct access to the original file also helps with seeking, especially for M4A files whose index is at the end.

## Linux command line

The examples use a terminal inside a running PipeWire session. From the repository root, inspect a local track before opening a playback stream.

```sh
wpctl status --name
cargo run --locked -- file "/path/to/track.flac" --inspect
cargo run --locked -- file "/path/to/track.flac" --start 30
cargo run --locked -- file "/path/to/track.flac" --rate 192000
```

With a packaged executable, replace `cargo run --locked --` with `rumby`. The two direct CLI sources are `file` and `emby`. Configure Jellyfin, Plex, and OpenSubsonic in the desktop app.

| Option | Effect |
| --- | --- |
| `--target NAME` | Select a PipeWire node name or serial number. |
| `--rate HZ` | Request a fixed sample rate. Omit it to request the source rate. |
| `--shared` | Let PipeWire adapt the stream when the graph cannot use the requested rate. |
| `--start SECONDS` | Start at a position in the track. |
| `--inspect` | Print source and requested formats, then exit. |
| `--verbose` | Show detailed PipeWire diagnostics. |

Without a fixed rate the Linux CLI uses 16-bit integer PCM for sources up to 16 bits and a 32-bit container for higher or unspecified depths. A fixed rate uses 32-bit integer PCM. By default the player asks PipeWire to avoid resampling its stream. In shared mode it requests resampling quality 14.

During playback, run `pw-top` in another terminal. Compare the stream and graph rates with the device parameters in the applicable `/proc/asound/card*/pcm*p/sub*/hw_params` file. If another application holds the graph at a different rate, stop that application or try shared mode.

## Emby from Bash

Use the API base address, including the server’s base path if needed. Replace the sample ID with the Emby audio item ID. The prompt keeps the token out of Bash history.

```bash
export EMBY_URL='https://music.example.org/emby'
read -rsp 'Emby token: ' EMBY_TOKEN && printf '\n'
export EMBY_TOKEN
cargo run --locked -- emby 12345 --inspect
unset EMBY_TOKEN
```

The desktop reads its own saved sources. Exporting these variables does not add a server to the desktop library.
