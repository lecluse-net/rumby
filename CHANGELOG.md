# Changelog

Changes are grouped by Git tag. Dates are the dates of the tagged commits.

## 1.2.0 — 2026-12-30

### Added

- Six new karaoke sequences span 16 beats each. Dancers switch sides halfway through a sweeping cross-step, diagonal lunge, heel curls, crossed toe taps, running in place or a skater step. Partners can mirror the crossed taps and skater step.
- The Rap / Hip-hop skyline reacts to 18 frequency bands. Bass lights the buildings on the left and treble lights those on the right, one floor at a time.

### Changed

- The crowd now draws on 30 motion studies for full-body choreography. Dancers shift their weight onto the supporting foot, then follow through with their shoulders and hands. Each character accents different beats in the bar.
- Stronger bass brings out wider steps and more pronounced gestures. Disco points and raised arms repeat in time with the music.

### Fixed

- A kick drum on alternate beats no longer halves the dance tempo when Rumby knows the song tempo. Dancers also keep counting every beat above 145 BPM.
- Feet stay planted through changes in volume. Overlapping arm contours prevent gaps at sharply bent elbows.

## 1.1.1 — 2026-12-27

- Detach karaoke or reattach it to the player with the button next to **Full screen**. Playback and the selected theme continue across windows. Karaoke opens inside the player each time. This replaces the separate window option in Settings.
- [Download the Debian, Windows and universal macOS packages](https://github.com/lecluse-net/rumby/releases/tag/1.1.1) and verify them with the included `SHA256SUMS`.
- Rumby now ships with the CeCILL 2.1 license and a notice identifying the source repository. The README includes four short videos of the player and karaoke in use.

## 1.1.0 — 2026-12-26

### Added

- Three independent **After each scan** options per local folder. Rumby can infer missing titles and artists from filenames, request missing tags and covers from MusicBrainz and Cover Art Archive, and look up missing lyrics through LRCLIB. All three default to off. Each action can also run once.
- Local support for UTF-8 `.lrc` and `.txt` files alongside audio tracks, and for lyrics in M4A and MP4 files when FFprobe exposes the lyrics field.
- Folder scan results that count tracks with missing lyrics or incomplete title, artist, or album information. Subsequent scans detect added, changed, and removed lyrics files.
- An English [user guide](docs/README.md), [audio reference](docs/audio.md), [karaoke guide](docs/karaoke.md), and [MCP guide](docs/mcp.md).

### Changed

- Closing the main window stops Rumby immediately without waiting for playback, searches or scans. Rumby saves the queue and resume point in the background. Playback can resume a few seconds before the point where you closed the player.
- Karaoke dancers render at physical display resolution up to 4K. Automatic animation quality starts at High and adjusts the refresh rate under sustained load. High, Balanced and Economy are also available as fixed settings.
- Drone flights appear more often in karaoke. The festival arches and sun now appear only during selected lighting sequences. The Disco mirror ball has curved rows of rotating mirrors and moving reflections.
- Local browsing becomes available before automatic online lookups finish. A failed lookup leaves the scanned collection available. Rumby stores downloaded lyrics in the local index and prefers lyrics supplied with the track.
- Server playback uses catalog metadata and server artwork. Rumby displays embedded lyrics automatically in the Lyrics panel and in karaoke without opening an extra stream for lyrics.
- Playback across all music servers buffers more audio and allows longer stalls. Rumby keeps cached tracks available and retries affected servers after a connection outage.
- Catalog reads, cover downloads, online metadata and lyrics lookups, and the initial instrumental model download retry temporary failures. Playlist changes are sent only once.
- Plex and OpenSubsonic imports retain genre, year, and artwork references when supplied. Server artwork is cached separately for each source.
- The karaoke dance floor now rotates 50 individual characters through 17 places. Each has a distinct look and favourite steps. Dancers share ten new moves, take turns with the bigger gestures and sometimes trade places with a partner.

### Fixed

- Playback sessions now use separate files so saving a session can no longer overwrite favorites, recent plays or smart playlists. Rumby can still read sessions saved by earlier versions.
- The player no longer stretches a 1,600-pixel crowd texture across a 4K karaoke screen.

## 1.0.3 — 2026-12-24

- Added UTF-8 M3U import and export for the active Emby library, plus a command to copy a playlist to Emby.
- Kept lyrics tracking active during playback.
- Added club and festival lighting and coordinated dancers and drones with bass hits. Extended the duration of scenery and lighting sequences while keeping the timing of steps and fades.

## 1.0.2 — 2026-12-22

- Animated the Metal and Cinema scenes.
- Expanded the offline genre and artist catalogs used to choose karaoke visuals.

## 1.0.1 — 2026-12-21

- Changed startup and manual synchronization to process one source at a time. Added progress and error reporting so a failed source can be identified while the others continue.

## 1.0.0 — 2026-12-20

- Brought local folders and personal media servers together in one desktop library. Added local playlists, favorites, listening history, and smart playlists.
- Added a mini player, a separate karaoke window, and 4K karaoke artwork.
- Added macOS packaging and Core Audio output alongside the Linux and Windows builds.
- Included the playback buffering, Windows audio fixes, and local instrumental processing developed since the previous tag.

## v0.1.2 — 2026-11-29

- Added controls for arranging track columns and refined karaoke text layout.
- This first tagged snapshot includes the desktop player, local file playback, Emby browsing, and MCP controls.
