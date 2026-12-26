---
name: rumby
description: Use Rumby MCP tools to search Emby, inspect tracks and artwork, manage playlists, and control desktop playback.
---

# Rumby

Use the MCP tools exposed by the `rumby` server. Galaris may prefix their names. Identify the server and use its published schemas to construct calls. If the tools are unavailable, explain that the user needs to keep Rumby open, enable its MCP server, and share it from Galaris Desktop.

## Search the Emby library

- Call `library_search` with `kind` set to `track`, `album`, `artist`, or `playlist`. Use `query` for text and `artist_id` or `album_id` for a specific selection. Track searches can combine `genre` and `year` with text. Use `library_facets` to list available genres and years.
- Reuse the `Id` values Rumby returns. Use album and artist details to distinguish identical titles. Call `library_item` for details and `library_cover` for artwork. Follow `next_offset` when more results are needed.

## Create or edit an Emby playlist

- Select tracks from the library. Call `playlist_edit` with action `create`, a `name`, and ordered `track_ids`. For subsequent batches, use action `append` with the returned playlist ID. Each request accepts up to 100 track IDs.
- Read entries with `library_search` and `playlist_id`. To remove entries, pass their `PlaylistItemId` values in `entry_ids` with action `remove`. To move an entry, use action `move`, its `entry_id`, and a zero-based destination `index`. If a write has an uncertain outcome, read the playlist again before retrying.

## Inspect and control playback

- Use `player_status` for the current track, playback state, position in seconds, active view, shuffle, and repeat. Use `player_show` to open a view. Call `player_play` with the selected item’s `kind` and `id`. Playing an album, artist, or playlist replaces the current queue. After an uncertain response, check `player_status` before retrying.
- Use `player_queue` to inspect upcoming tracks and `player_enqueue` to append tracks. Use `player_control` for pause, resume, stop, next, previous, or seeking in seconds. Use `shuffle` with `enabled` and `repeat` with `mode` set to `off`, `all`, or `one`.
