# Rumby user guide

[Project home](../README.md) · [Audio](audio.md) · [Karaoke and lyrics](karaoke.md) · [MCP](mcp.md) · [Release history](../CHANGELOG.md)

This guide covers the development version. Features marked **Unreleased** require a build from source. For a first listen, all you need is Rumby, a working audio output, and a folder of music.

[Install](#installation) · [Add a folder](#local-folders) · [Choose automatic actions](#after-each-scan) · [Connect a server](#music-servers) · [Playlists](#playlists) · [Shortcuts](#keyboard-shortcuts) · [Troubleshooting](#troubleshooting)

## Installation

The package names below match release 1.0.3. If you have the release files and their accompanying `SHA256SUMS`, you can check the files on Linux with `sha256sum -c SHA256SUMS` from the directory containing all three packages.

### Debian 13

From the directory containing the amd64 package, run the following command. APT resolves the declared dependencies, including PipeWire, FFmpeg, curl, WirePlumber, and KDialog.

```sh
sudo apt install ./rumby_1.0.3-1_amd64.deb
```

Open Rumby from the applications menu in your desktop session.

### Windows 10 and 11

Run `Rumby-1.0.3-windows-x64-setup.exe` and start Rumby from the Start menu. The installer is unsigned and installs for the current account. It includes FFmpeg and FFprobe. ASIO requires a separate 64-bit driver from the audio interface manufacturer.

### macOS 12 and later

Open `Rumby-1.0.3-macos-universal.dmg` and drag Rumby into Applications. Install FFmpeg and FFprobe before playback, for example with `brew install ffmpeg`. The app uses an ad hoc signature and has no Apple notarization. The universal build targets Intel and Apple Silicon. Window and playback behavior still need verification on Mac hardware. See the [Mac test checklist](../packaging/macos/README.md).

## Local folders

1. Open **Settings → Music sources → + Add source → Local folder**. Rumby opens this page automatically if no source has been configured.
2. Enter a unique source name. Choose a directory or paste its absolute path.
3. For an offline library, leave all optional lookups off. Select **Save sources and scan**.
4. Open **Library**. Choose **Tracks** to see everything, including files without an album or artist. Double-click a track to play it.

Rumby scans subfolders and indexes tags with FFprobe. It reads embedded artwork first. For external artwork it looks in the same directory for a JPEG or PNG with the track’s base name, then for `cover`, `folder`, `front`, `album`, or `artwork`. A filename acts as a display title when the title tag is absent.

A small album directory might look like this. The adjacent lyrics files require the development version.

```text
Music/
└── North Window/
    └── First Light/
        ├── cover.jpg
        ├── 01 - North Window - Morning.flac
        ├── 01 - North Window - Morning.lrc
        ├── 02 - North Window - Tide.m4a
        └── 02 - North Window - Tide.txt
```

Use **Scan folder** after editing files or adding lyrics. The index tracks file changes so the player can skip unchanged material. In the development version, the scan report counts tracks with covers, tracks without lyrics, and tracks missing at least one of title, artist, or album. A filename used as a fallback display title still counts as missing.

## After each scan

**Unreleased.** Select the folder in **Settings → Music sources**. Under **After each scan**, enable any combination of the following options and save. Each folder starts with all three options off. Rumby remembers the choices and runs the selected actions in the order shown after startup scans, manual scans, and catalog refreshes.

| Setting | What Rumby does | Run once |
| --- | --- | --- |
| **Fill in offline** | If the title is absent, extract artist and title from `Artist - Title`, optionally preceded by a track number. An existing artist must match. | **Fill in offline** |
| **Online tags and artwork** | Look up missing fields in MusicBrainz using title, artist, and album information. Use release IDs to request missing artwork from Cover Art Archive. | **Fill in missing details** |
| **Find missing lyrics** | Send title, artist, duration, and optional album to LRCLIB for tracks without lyrics. Prefer timed lyrics when the recording matches. | **Find missing lyrics** |

The buttons run once regardless of which boxes are checked. To stop future automatic lookups, clear the corresponding boxes and save. Previously cached results remain available. Running a manual action does not turn on the others.

Both online options require a contact email or HTTPS URL. Rumby saves it with the folder settings and includes it in requests to MusicBrainz or LRCLIB. The audio files stay on your machine. The results go into the SQLite index and leave the original tags untouched.

Rumby makes the scanned library available before network lookups finish. MusicBrainz, Cover Art Archive and LRCLIB requests retry temporary failures up to three times. You can cancel while waiting for a response. After three consecutive failed cover lookups, Rumby skips further cover downloads for the current pass and continues looking up tags. To try again, inspect the folder’s status and run the relevant action.

For lyrics, a filename alone is insufficient. Supply a title, an artist, and a duration between 1 and 3,600 seconds. Matches require the same title and artist after normalization and a duration within two seconds.

## Music servers

Choose **Settings → Music sources → + Add source**, select the server type, and name the connection. Enter the address before entering the token. Changing the address clears the token field. Save to start synchronization.

| Source | Address and credentials | What to expect |
| --- | --- | --- |
| Emby | Server or web interface address, token or API key, optional account name or ID | Library browsing, folder selection, artwork, playback, and playlist editing where permitted |
| Jellyfin | API base URL including any reverse proxy prefix, API key or session token, optional user ID | Audio catalog and direct streaming. Use the account ID in the user field. |
| Plex | Direct Plex Media Server address, such as `http://plex.local:32400`, and an `X-Plex-Token` | Music sections and original media files. A hosted Plex Web address will not work. |
| Navidrome or OpenSubsonic | Base URL without `/rest`. Leave the user blank for an API key, or provide a username and password. | The server must support an empty `search3` query with paginated song results. |

Prefer HTTPS. Rumby stores credentials in the current account’s settings file without encryption. OpenSubsonic credentials can appear in request URLs and server logs. Use a dedicated API key where available.

**Unreleased.** The server provides metadata and artwork. Folder enrichment settings never apply to server tracks. When the stream includes supported [lyrics tags](karaoke.md#lyrics), Rumby displays them automatically in the Lyrics panel and in karaoke.

**Emby folder selection.** Select the server and click **Choose folders** if needed. Under **Folders to sync**, clear **Sync entire Emby library**, select the folders to include, and save. Each selection includes its descendants. The scope also applies to the Emby catalog visible to MCP.

**Connection checks.** Development builds were tested on an isolated network with Jellyfin 12.4.0 and Plex Media Server 1.43.6.11212. A synthetic FLAC track was used to verify catalog import, artwork, decoding, and seeking. Jellyfin accepted an API key and a user session token. The Plex server was unclaimed, so authentication against a linked Plex account remains unverified. These checks cover one file and do not establish hardware output fidelity.

## Synchronization

At startup Rumby processes enabled sources one at a time, beginning with the selected Emby server when present. **Sync** in the main window and **Refresh catalogs** in settings start another pass. Hover over the progress indicator or **Needs attention** for details. A failed source does not prevent the next source from loading. The selected Emby catalog refreshes 15 minutes after its previous sync finishes. Cached entries can appear while a connection is being established.

**Slow connections (development version).** For Emby, Jellyfin, Plex and Navidrome or OpenSubsonic, Rumby retries catalog and artwork requests up to three times on temporary network errors and selected HTTP errors. Each read has a five-minute budget including retries. If a catalog request still fails with a temporary error, Rumby schedules another sync for that source after one minute, once the other sources finish. Previously cached tracks remain visible. Authentication failures need attention.

Rumby allows up to 90 seconds for a playlist change and sends it only once. Check the server before repeating an edit if the connection drops.

To pause a source, clear its enable checkbox and save. Its tracks disappear from the library and queue. Rumby keeps its settings, index, and local playlist references so you can enable it again.

## Browsing and playback

Choose an artist to see a discography or open an album to see its tracks. The sidebar filters by artist, album, genre, and year. Click a column heading to sort, right-click to choose columns, or drag an edge to resize. Rumby saves column layouts separately for each view.

Right-click a track, album, artist, or playlist and choose **Add to queue**. Queued tracks play in insertion order before playback returns to the current list. Shuffle draws from the active selection. Rumby remembers the last track, playback position, queue, shuffle, and repeat choices across launches.

Closing the main window stops playback and background work immediately. Rumby saves session changes in the background about once a second and updates the playback position about every five seconds. On restart, you may hear the last few seconds again or miss a queue edit made just before closing. Closing a separate karaoke, artwork or settings window keeps the player running.

**Mini player** keeps playback controls above other windows. Under **Settings → Appearance**, preview a theme or choose **Cover colors**. Under **Settings → General → Interface language**, choose a language or follow the system setting. Rumby supports 20 languages and falls back to English. **Save settings** keeps your changes. **Cancel** restores the previous choices.

## Appearance

Choose one of 16 themes or let **Cover colors** follow the active artwork. On KDE, the two system themes use the current Qt palette for its matching brightness and Breeze for the other. The interface uses 14 logical points and follows display scaling.

Other palettes draw on [Solarized](https://ethanschoonover.com/solarized/), [Nord](https://www.nordtheme.com/docs/colors-and-palettes/), [Dracula](https://draculatheme.com/contribute), [Gruvbox](https://github.com/morhetz/gruvbox), [Catppuccin](https://catppuccin.com/palette/), [Tokyo Night](https://github.com/tokyo-night/tokyo-night-vscode-theme), [One Dark](https://github.com/atom/one-dark-syntax), [Rosé Pine](https://rosepinetheme.com/palette/), [GitHub](https://github.com/primer/github-vscode-theme), and [Flexoki](https://stephango.com/flexoki).

## Playlists

- **New local playlist** lets you mix tracks from different sources. An unavailable source can leave an entry temporarily unavailable.
- **Favorites** and **History** are always listed first. History keeps the 500 most recent plays. Clearing it preserves the previous-track navigation stack.
- **Smart playlist** combines rules for artist, album, genre, favorites, and recent plays. Use **Edit rules** to change the selection as your library grows.
- **Emby playlists** can be created, renamed, reordered, or deleted according to the account’s permissions. File-based server playlists are read-only.

## Playlist transfers

These commands depend on the active Emby library. Wait for synchronization before transferring a list.

| Command | Result |
| --- | --- |
| **Copy to Emby…** | Creates an independent server playlist. Keeps tracks from the active Emby server in order and includes only the first occurrence of each track. |
| **Export as M3U…** | Writes a UTF-8 file in playlist order, preserving duplicates. Every track must belong to the active Emby server. The file can include server paths and IDs but contains no token. |
| **Import M3U…** | Matches UTF-8 `.m3u` or `.m3u8` entries by ID or absolute path within synced folders. Review the match count, then choose **Create locally** or **Create on Emby**. Unmatched entries are skipped. |

When Emby hides a path, Rumby stores an `emby://audio/…` reference. Open the file in Rumby with the same server selected to resolve it. A local copy preserves repeated entries.

## Keyboard shortcuts

| Key | Action |
| --- | --- |
| Space | Play or pause |
| Page Up / Page Down | Next track / previous track in history |
| Ctrl+O | Open a local file |
| K | Toggle karaoke for a loaded track |
| F | Toggle full screen |
| F1 / Esc | Open help / close help or karaoke |

Playback shortcuts are inactive while you type in a text field. KDE and Windows also support system media controls.

## Settings and cache

Close Rumby before copying its files. Back up the settings directory to preserve your sources, local playlists, and listening data. Keep the backup private because `settings.json` contains credentials.

| Platform | Settings | Cache |
| --- | --- | --- |
| Linux | `$XDG_CONFIG_HOME/rumby` or `~/.config/rumby` | `$XDG_CACHE_HOME/rumby` or `~/.cache/rumby` |
| Windows | `%APPDATA%\rumby` | `%LOCALAPPDATA%\rumby` |
| macOS | `~/Library/Application Support/rumby` | `~/Library/Caches/rumby` |

Local playlists live in `mixes.json`. Favorites, history, and smart playlists live in `listening.json`. The playback session and resume position use `session.json` and `position.json`. The cache holds the SQLite catalog, artwork, and generated instrumental files. Back up the catalog too if you want to retain enrichment results without repeating online requests.

## Troubleshooting

| Symptom | First checks |
| --- | --- |
| The album grid is empty | Open **Tracks**, clear filters, and check the folder scan count. Files without album tags can still appear in the track list. |
| A folder suddenly has no music | Verify the mount and path before scanning an external drive. A successful scan of an empty directory removes its old entries from the index. |
| A server shows no tracks | Check **Needs attention**, the address and credentials, the selected folders, and the account’s access to music. For Plex, use the direct server URL. |
| Audio will not start | Check that FFmpeg and FFprobe are available. Try a local file and a supported [output mode](audio.md#choose-an-output). |
| Lyrics are missing | Check the [file naming and priority rules](karaoke.md#lyrics). For server tracks, check that the original stream contains the tags. |
| An online search finds nothing | Check the contact, spelling, and track duration. Try the offline filename action first if title or artist is missing. |
