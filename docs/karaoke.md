# Lyrics and karaoke

[User guide](README.md) · [Audio settings](audio.md) · [Artwork and offline catalogs](../assets/ambiances/README.md)

## Lyrics

Play a track and open the **Lyrics** panel. Drag the divider under the cover to adjust the space available for text. Rumby remembers the split.

| Source | Where lyrics come from |
| --- | --- |
| MP3 | ID3 plain text, synchronized lyrics, and recognized extended text fields |
| FLAC, Ogg Vorbis, Opus | Embedded comments such as `LYRICS`, `SYNCEDLYRICS`, and `UNSYNCEDLYRICS` |
| M4A, M4B, MP4, ALAC | The `lyrics` field exposed by FFprobe |
| Local file with adjacent text | A matching `.lrc` or `.txt` file in the same folder |
| Media server | Lyrics appear automatically in the Lyrics panel and in karaoke when the stream carries ID3, FLAC, or Ogg lyrics tags. |

For a track named `07 - Tide.flac`, save `07 - Tide.lrc` or `07 - Tide.txt` beside it. Use UTF-8 and keep each file at or below 1 MiB. A timed LRC line starts with a timestamp such as `[00:12.50]`, followed by the words to display at 12.5 seconds.

Timed local lyrics take priority over plain text. When timing is equivalent, embedded lyrics come first, followed by LRC, then TXT. Cached LRCLIB text is a fallback. Run **Scan folder** after adding or removing sidecar files. [Configure optional searches](README.md#after-each-scan) separately for each directory.

## Sing on a second screen

1. Play a track and press **K**. Click **Detach karaoke window** just to the left of the full-screen button.
2. Move the karaoke window to the second screen and press **F** to fill it. You can still manage the queue on the main screen.
3. Click **Reattach karaoke to player** in the same spot to bring the lyrics back without interrupting playback. **Esc** closes karaoke. It opens inside the player next time.

Click the waveform or drag the position control between the meters to seek.

The current timed line is highlighted. Two golden lights cue the first line and returns after long breaks. For plain text, Rumby estimates scrolling from elapsed time and duration. Scroll manually to adjust the offset for the current track. Without lyrics, the center of the scene returns to full brightness.

## Choose a scene

Use the three-light icon during karaoke to preview a theme. The override follows track changes until you return to your configured setting or close karaoke. Under **Settings → Karaoke**, save one of four modes.

| Mode | Behavior |
| --- | --- |
| **By genre** | Match the track genre first, then the artist. Tempo and energy guide effects when no match is available. |
| **Fixed theme** | Keep the selected scene across tracks. |
| **Random for each track** | Pick a new theme when the track changes. |
| **No background image** | Show stage lighting without an illustrated backdrop. |

The 22 themes combine 15 illustrated backgrounds and seven fully animated scenes. On supported large screens, Rumby loads UHD textures as needed. The stage stays at 16:9, so some displays have black bars.

Genre matching works offline. A soundtrack tag can select Cinema even for an artist normally associated with Metal. In dance scenes, regular bass hits take priority over a tagged tempo. Stereo levels drive lights on each side. Turn down effect intensity and bass response or enable **Reduce rapid effects** for calmer visuals.

## Animation quality

Choose **Settings → Karaoke → Visual effects → Animation quality**. All four settings use physical display pixels for the dancers up to 4K, subject to the graphics device’s texture limit. They keep the same cast, choreography, drone formations, lighting and lyric timing.

| Quality | Animation timing |
| --- | --- |
| **Automatic** (default) | Starts at High. Steps down one level after at least 12 seconds of sustained overload and back up one level after at least 8 seconds of smooth rendering with spare capacity. |
| **High** | Updates the dancers on every new playback frame. Locks the highest quality. |
| **Balanced** | Updates the dancers up to 30 times per second while the stage continues at its usual cadence. |
| **Economy** | Updates the dancers up to 20 times per second and requests a stage refresh about every 33 ms. Other interface activity can trigger extra refreshes. |

The lower refresh rates can make movement look less smooth. Use **High** to prevent automatic changes. **Reduce rapid effects** remains a separate preference.

## How the visuals follow the music

- **Stage lighting.** In illustrated scenes, lights follow the visible lamps, candles, or windows. On the Rock stage, bass widens the beams while treble reveals narrow rays. Smoke jets fire in two waves. Reducing rapid effects keeps the haze and turns off the jets.
- **Rap / Hip-hop.** The skyline displays 18 frequency bands from bass on the left to treble on the right. Windows switch on floor by floor in their original colors.
- **Dance floor.** Disco, funk, electronic music, and fast pop can trigger illuminated glass tiles. Patterns change every 24 beats. In Techno and Trance, the festival stage keeps its lasers and brings in the arches and mechanical sun for one in six lighting sequences on average. They fade out during drone flights. The Disco theme features a rotating mirror ball that reflects blue and pink light.
- **Dancers.** Rumby picks 17 of 50 characters for each track. Everyone sits out the next track and keeps their own look, favourite steps and sense of timing when they return. Dancers share the same beat but put their weight on different counts. Six new 16-count sequences switch sides halfway through. They include a sweeping cross-step, diagonal lunge, heel curls, crossed toe taps, running in place and a skater step. Two or three people at a time take the bigger gestures. Pairs in the two full rows sometimes mirror a step and trade places. The two spectators at the edges stay in place.
- **Drones.** A fleet of 160 drones forms 56 shapes across eight routines. The first flight follows one or two scenes. Two or three scenes separate subsequent flights. Each routine lasts up to three and a half minutes. Gentle themes and **Reduce rapid effects** suppress flights. Tempo controls color waves independently of flight speed. The dancers dim while the formation is visible.
- **Scenery.** The player varies the opening scene and remembers those it has shown. The 23 scenes other than drone flights last between 117 and 153 seconds each with three-second fades. Gentler passages can bring lanterns, fireflies, or petals. Faster passages can trigger fireworks or comets.
- **Lighting only.** With **No background image**, six lighting sequences rotate every 48 beats and crossfade over the final three beats. The year influences the palette, moving from warm tones before 1980 to neon through 1999 and cyan and pink for later releases.

## Instrumental playback

Click **Instrumental** in the Lyrics panel. On first use, Rumby downloads the [UVR-MDX-NET-Inst_HQ_3 model](https://github.com/TRvlvr/model_repo/releases/download/all_public_uvr_models/UVR-MDX-NET-Inst_HQ_3.onnx) with curl and checks its SHA-256 digest. The CPU performs vocal separation locally.

The initial model download can take up to an hour, including up to three retries after temporary errors. You can cancel during the download. Rumby verifies the file before saving it in the cache.

Playback continues during preparation. Rumby switches to the generated 44.1 kHz stereo FLAC at the current position. To hear the result from the beginning, pause at the start before processing. Changing tracks cancels preparation and restores the original mode.

The Debian and Windows 1.2.0 packages include ONNX Runtime. For other builds, install ONNX Runtime 1.22 or later. Set `ORT_DYLIB_PATH` to the absolute shared library path if loading fails. On Windows, check that the [Microsoft Visual C++ x64 runtime](https://aka.ms/vs/17/release/vc_redist.x64.exe) is installed.

Rumby reuses generated files and does not automatically limit their size. To reclaim space, close the player and remove generated FLAC files from the `instrumental` subdirectory of the [cache](README.md#settings-and-cache). The originals stay intact.
