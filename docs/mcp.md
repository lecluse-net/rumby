# Control Rumby with MCP

[User guide](README.md) · [Agent instructions](../skills/rumby/SKILL.md)

Rumby exposes the running desktop session to local Model Context Protocol clients. A client can inspect playback, control the queue, and work with the active Emby catalog. The desktop library can include several sources, while the catalog tools use Emby IDs.

## Connect a client

1. Open **Settings → MCP server** and enable **Enable MCP server at startup**. The server starts immediately.
2. Choose **Save MCP configuration…** to export `rumby.mcp.json`. Import it into a client that supports stdio servers. In Galaris Desktop, use the local MCP configuration importer.
3. Optionally select **Download skill…** and import `rumby.md` into the Galaris skills library.
4. Keep the desktop app open. Ask the client to call `player_status` to check the connection without changing playback.

The exported configuration contains the path to the executable and the `mcp` argument. A typical Linux configuration looks like this.

```json
{
  "mcpServers": {
    "rumby": {
      "command": "/usr/bin/rumby",
      "args": ["mcp"]
    }
  }
}
```

Regenerate the file after moving the executable. The client must run under the same OS account as Rumby. The bridge uses a private Unix socket on Linux and macOS or a named pipe on Windows. The export contains no server token. Only connect clients you trust with playback controls and the configured account’s playlist permissions.

## Tools

| Task | Tools | Example |
| --- | --- | --- |
| Browse Emby | `library_search`, `library_facets`, `library_item`, `library_cover` | Find albums by an artist, then inspect one by ID. Follow `next_offset` for more results. |
| Refresh | `library_sync` | Request a catalog refresh. |
| Inspect the player | `player_status`, `player_queue` | Read the current position and upcoming tracks. |
| Change the view | `player_show` | Open an album, artist, playlist, or queue. |
| Play or queue | `player_play`, `player_enqueue`, `player_control` | Append tracks to preserve the existing queue, or play a new selection. |
| Edit Emby playlists | `playlist_edit` | Create, append, move, or remove entries. Delete an entire playlist in the desktop app. |

In the development version, Rumby allows up to five minutes and thirty seconds for a tool call so a slow server can respond. Your MCP client may set a shorter timeout.

For a playlist edit, use track IDs when adding tracks and playlist entry IDs when moving or removing them. If a request times out, inspect the playlist before retrying to avoid duplicate writes.
