# Troubleshooting

## Can't connect

Use the final Navidrome address including the reverse-proxy path. Remove `/rest`, query parameters and credentials from the URL. Check that the device trusts the server's HTTPS certificate and that the address works without a redirect.

If a saved connection fails, choose **Retry saved sign-in** once the server is reachable. If the credential store takes more than five seconds to respond, you can sign in manually. A late response won't reopen an account you signed out of.

On iPhone, check local network access. After changing your signing identity or bundle identifier, you may need to sign in again.

## Playback stops or skips

Press **Play** to retry from the last position you heard. If a large original won't play reliably, lower **Settings → Playback → Streaming quality** and retry the failed song. A normal quality change takes effect on the next song.

- **Always stops in the same place.** Check the source file, especially if the log shows `incomplete_audio`. This means an MP3 ended well before its declared frame count. Some MP3s don't declare a count.
- **Slow jumps.** Check whether your reverse proxy passes byte ranges and validators through unchanged. Without them, the player may need to download the start of a file again.
- **Output goes quiet.** Check the selected device and reconnect your headphones. After a device stall, Play reopens the output. On desktop, the system default takes over if your chosen device is unavailable.
- **Artwork is late.** The app gives the audio stream priority. It can delay new cover downloads, skip rows you scroll past or show an album cover when a song has none.

See [how streaming works](#how-streaming-works) for buffer sizes, timeouts and format-specific behavior.

## Desktop menus

If a menu closes after a refresh, shuffle or song change, check the item and open the menu again. **Go to album** appears when the player can match the current song to a loaded album that isn’t already open. If it’s missing, search Library for the album.

## Song favorites

If Navidrome can’t confirm a song’s favorite status, the player shows a refresh arrow in place of the heart. On iPhone, open **Now Playing** to find it. Check your connection and choose **Refresh favorite status**. This only reads the song. If the heart still shows the old state, choose it to try the change again. The app never queues a favorite change for later.

## Playlist changes

If **Add to playlist** is missing, wait for the open playlist to load or finish saving. If its songs failed to load, choose **Refresh**. **Remove from playlist** appears only on editable playlists when no refresh or save is in progress.

If another client changed a playlist, refresh it and check the song's position before removing it. On iPhone, pull down to refresh. Avoid simultaneous edits. Another change can arrive between the order check and the removal.

If a save can't be confirmed, refresh before trying again. The app reads the result back instead of resending an uncertain edit. If Navidrome supplies fewer songs than it reports, playback is still available but editing waits for the full list.

## Discovery and requests

- **Catalog busy.** MusicBrainz can ask clients to wait. Cached matches and Lidarr results can still appear. In the log, `retry_after_seconds` follows a failed request and `deferred_seconds` means the app skipped a lookup during that wait.
- **Library unavailable.** Choose **Retry** to check Navidrome again without repeating the catalog search. A failed, repeated or oversized results page stops a request before the app writes to Lidarr.
- **Lidarr unavailable.** Use **Retry Lidarr** in Discover or Requests. You can keep listening or remove the Lidarr connection separately in Settings.
- **Needs attention.** Check the download and import in Lidarr, then refresh Requests. Refresh only reads status. Confirm a new search only if the album still needs one.
- **Waiting for Navidrome.** Check that Navidrome scans the folder Lidarr imported into. A requested album becomes playable only after Navidrome returns a matching album with songs.

If an album or your Lidarr connection changes during confirmation, check the selection again. If Navidrome reports that a saved album ID no longer exists, opening the album checks for a unique replacement. This leaves your queue and playlists untouched.

If saved requests won't load, **Retry** reads the history without submitting an album. When only some entries are damaged, the app keeps a local copy of the original history and restores the readable entries. Check Lidarr before requesting missing albums again.

## Read a diagnostic log

Open **Diagnostics** on the sign-in screen, in the desktop sidebar or in iPhone Settings. Refresh after reproducing the problem. Search for a label such as **Stream resumed** or an event name such as `resumed_at_ms`. The list shows the newest events first.

**Copy log** on desktop and **Export log** on iPhone include the entire snapshot, even with a filter active. That's up to 600 events in chronological order with UTC timestamps. A position of `1:40.571` appears as `100571` milliseconds. Each startup records the app version and build.

Logs omit server URLs, credentials, search text, track names and response bodies. Review the text before sharing it. Use the [private reporting instructions](../SECURITY.md) for security issues.

### Slow sign-in or startup

Compare `authenticated_after_ms` with `restored_after_ms` to separate server verification from local database and queue restoration. If storage reports `open_failed`, playback may still work without saving progress.

For a slow song start, filter on `audio.start`. Events ending in `opened_after_ms` measure how long it took to open the stream or buffered file. If the player reused an existing source, look for `source_reused_after_ms` instead. `rendered_after_ms` marks the first observed output. Your audio device can add further delay. After two seconds, look for one of these clues.

| Event | What the player was waiting for |
| --- | --- |
| `waiting_for_stream_ms` | The stream to open |
| `waiting_for_audio_ms` | Audio to arrive, decode or finish buffering |
| `waiting_for_device_ms` | The device to consume the available audio |
| `trailer_read_ms` under `navidrome.stream` | A separate read of metadata at the end of the file |

### Dropouts and device changes

| Event | Meaning |
| --- | --- |
| `underruns` | The player ran out of decoded audio. |
| `output_underruns` | The desktop driver reported an interruption. |
| `output_latency_ms` | The estimated delay to the iPhone speaker or headphones. |
| `output_opening`, `output_ready` | The app requested output, then the device started. |
| `output_open_stalled_at_ms`, `output_stalled_at_ms` | Audio waited five seconds for the device to open or resume consuming samples. |
| `output_rate_hz` | The desktop device sample rate changed. Position and speed carry over. |

Filter on `navidrome.stream.retry` for the reason a stream reconnected. `resumed_at_ms` marks the first audio after a retry, `retries_restored_at_ms` marks sustained recovery and `stream_failed_at_ms` marks a stop. Check the nearby service and error for a timeout, HTTP status, dropped response or rejected range.

### Seeking

Filter on `audio.seek`. Positions refer to the original track. Timings ending in `after_ms` and the final `latency_ms` run from the request. For a paused seek, timing starts again on Play.

| Events | Meaning |
| --- | --- |
| `requested_ms`, `remote_requested_ms` | Target from the app or system media controls |
| `paused_at_ms` | The jump will load on Play |
| `navidrome.stream  mp3_fallback` | The original could not be decoded and the app requested MP3 from Navidrome |
| `navidrome.stream  limited_to_kbps` | The app requested MP3 at the selected quality cap |
| `server_offset_ms` | How far into the song Navidrome was asked to start the MP3 stream |
| `buffered_opened_after_ms`, `source_reused_after_ms` | The player used a complete in-memory track or reopened a known source |
| `window_reused_bytes` | How many bytes were already available from the new read position on a large track |
| `indexed_from_ms`, `range_received_after_ms` | The starting MP3 checkpoint or the wait for a range response |
| `waiting_at_ms` | No audio has reached the device after two seconds |
| `rendered_at_ms`, `latency_ms` | The device rendered samples from the new position and the player recorded how long it took |
| `superseded_ms`, `track_changed_ms` | A later action replaced the jump or the song changed before the slider was released |
| `failed_at_ms`, `restored_ms` | The jump failed and the player returned to the last position heard. Check the nearby error. |

## How streaming works

### Quality and buffering

The player requests the original by default. If you set a quality cap, it asks Navidrome for MP3 when the song's bitrate exceeds the cap or is unknown. The player also requests MP3 if it can't decode the original format.

In both cases, seeking requests a fresh MP3 stream at the same quality. Changing songs, replaying a song (including Repeat One) or retrying a failed stream uses your current quality setting.

The player buffers up to 2 MiB of encoded audio. It normally keeps about 160 ms of decoded music ready. Playback can start with about 40 ms or one device block, whichever is longer. The buffer shortens during speed or volume adjustments. Mute silences queued samples while playback continues.

High-bitrate songs can take a little longer to start, particularly at 1.5× speed. The app gives audio priority over cover downloads. Cached covers can still appear. Each account has separate local metadata, artwork and playback state.

You may see a request for the next song in Navidrome's logs while the last samples of the current one play. Pausing or seeking cancels that request. The queue and clock switch at the song boundary.

### Jumps and song length

The library shows whole seconds. The player and lock screen use more precise audio timing when available. Speed changes leave the position and length in source time.

- If the entire original fits in memory and the received length matches, seeking can work without byte ranges. Otherwise the player may have to read up to the requested point. An M4A with its index at the end can take longer to open.
- With byte ranges and a reliable file identifier, the player can reuse recent audio and resume downloading at the first missing byte. It checks that the response still matches the file.
- For variable bitrate MP3s, the player builds a seek index and can correct an inaccurate duration as it reads. Large FLAC and Ogg Opus files can use timestamps to locate a sample. Single-track AAC in MP4 can skip encoder delay and padding when the timing metadata agrees with the sample count.

Restarting the same queue entry or using Repeat One can reuse the buffer. Changing songs or signing out releases it.

### Reconnecting

The client can resume a dropped stream twice in a row if Navidrome and the proxy support verified byte ranges. Once playback has advanced 15 seconds and received another 64 KiB of audio after recovery, both retries become available again. Time paused or waiting for audio doesn't count.

When a range retry is available, the player can retry after five seconds waiting for response headers or another audio chunk. The last attempt and sequential reads get the full 20-second read timeout. If recovery fails or the response doesn't match, playback pauses at the last position you heard.
