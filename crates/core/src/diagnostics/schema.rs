//! This table also validates the identifiers recovered from disk. Keep
//! names from previous releases so an upgrade can show historical events.
use Unit::*;

pub(super) enum Unit {
    Hidden,
    Text,
    Speed,
    Position,
    Milliseconds,
    Seconds,
    Hertz,
    Bytes,
    Kilobits,
}

impl Unit {
    pub fn format(self, raw: &str) -> String {
        match self {
            Hidden => String::new(),
            Text => raw.to_owned(),
            Speed => {
                let n = raw.parse::<u64>().unwrap_or_default();
                format!("{}.{:02}×", n / 100, n % 100)
            }
            Position => {
                let ms = raw.parse::<u64>().unwrap_or_default();
                format!("{}:{:02}.{:03}", ms / 60_000, ms / 1000 % 60, ms % 1000)
            }
            Milliseconds => format!("{raw} ms"),
            Seconds => format!("{raw} s"),
            Hertz => format!("{raw} Hz"),
            Bytes => format!("{raw} B"),
            Kilobits if raw == "0" => "Original".into(),
            Kilobits => format!("{raw} kbps"),
        }
    }
}

pub(super) fn service(area: &str) -> Option<&'static str> {
    Some(match area {
        "app" => "App",
        "audio" => "Audio",
        "audio.start" => "Playback start",
        "audio.seek" => "Seek",
        "session" => "Session",
        "storage" => "Storage",
        "navidrome" => "Navidrome",
        "navidrome.album" => "Album",
        "navidrome.favorites" => "Song favorites",
        "navidrome.index" => "Library index",
        "navidrome.search" => "Library search",
        "navidrome.stream" => "Stream",
        "navidrome.stream.retry" => "Stream retry",
        "navidrome.playlists" => "Playlists",
        "navidrome.plays" => "Play counts",
        "navidrome.library" | "library" => "Library",
        "lidarr" => "Lidarr",
        "musicbrainz" => "MusicBrainz",
        "discovery" => "Discover",
        _ => return None,
    })
}

pub(super) fn field(area: &str, key: &str) -> Option<(&'static str, Unit)> {
    Some(match (area, key) {
        ("app", "started") => ("App started", Text),
        ("app", "window_unavailable") => ("Window unavailable", Hidden),
        ("session", "keychain_unavailable") => ("Saved login unavailable", Hidden),
        ("session", "keychain_timeout") => ("Timed out reading saved login", Hidden),
        ("session", "keychain_delete_failed") => ("Couldn’t clear saved login", Hidden),
        ("session", "signed_out") => ("Signed out", Hidden),
        ("storage", "open_failed") => ("Couldn’t open cache", Hidden),
        ("storage", "restore_failed") => ("Couldn’t restore cache", Hidden),
        ("storage", "restored_after_ms") => ("Cache opened", Milliseconds),
        ("storage", "write_failed") => ("Couldn’t update cache", Hidden),
        ("storage", "playback_save_failed") => ("Couldn’t save playback", Hidden),
        ("storage", "request_save_failed") => ("Couldn’t save request", Hidden),
        ("storage", "session_unreadable") => ("Saved session unreadable", Hidden),
        ("storage", "recent_unreadable") => ("Album cache unreadable", Hidden),
        ("storage", "preferences_unreadable") => ("Settings unreadable", Hidden),
        ("storage", "covers_cleared") => ("Saved covers cleared", Hidden),
        ("storage", "requests_unreadable") => ("Request history unreadable", Hidden),
        ("storage", "requests_partial") => ("Some saved requests couldn’t be read", Hidden),
        ("audio", "load_position_ms") => ("Loading at position", Position),
        ("audio", "quality_kbps") => ("Streaming quality", Kilobits),
        ("audio", "sleep_timer") => ("Sleep timer ended", Hidden),
        ("audio", "speed_percent") => ("Playback speed", Speed),
        ("audio", "estimated_seconds") => ("Estimated duration", Seconds),
        ("audio", "measured_ms") => ("Measured duration", Position),
        ("audio", "underruns") => ("Audio buffer underruns", Text),
        ("audio", "stream_failed") => ("Stream failed", Hidden),
        ("audio", "stream_failed_at_ms") => ("Stream stopped at", Position),
        ("audio", "unsupported_format") => ("Unsupported format", Hidden),
        ("audio", "decoder_stopped") => ("Decoder stopped", Hidden),
        ("audio", "decode_failed") => ("Couldn’t decode audio", Hidden),
        ("audio", "incomplete_audio") => ("Incomplete audio", Hidden),
        ("audio", "resampling_failed") => ("Resampling failed", Hidden),
        ("audio", "position_unavailable") => ("Position unavailable", Hidden),
        ("audio", "output_opening") => ("Opening audio output", Hidden),
        ("audio", "output_ready") => ("Audio output ready", Hidden),
        ("audio", "output_unavailable") => ("Audio output unavailable", Hidden),
        ("audio", "output_latency_ms") => ("Output latency", Milliseconds),
        ("audio", "output_underruns") => ("Device underruns", Text),
        ("audio", "output_rate_hz") => ("Output sample rate", Hertz),
        ("audio", "output_open_stalled_at_ms") => ("Device failed to start at", Position),
        ("audio", "output_stalled_at_ms") => ("Device stalled at", Position),
        ("audio", "interruption") => ("Playback interrupted", Hidden),
        ("audio", "interruption_ended") => ("Interruption ended", Hidden),
        ("audio", "headphones_disconnected") => ("Headphones disconnected", Hidden),
        ("audio", "route_changed") => ("Audio route changed", Hidden),
        ("audio.start" | "audio.seek", "range_opened_after_ms") => {
            ("Seekable stream opened", Milliseconds)
        }
        ("audio.start" | "audio.seek", "sequential_opened_after_ms") => {
            ("Sequential stream opened", Milliseconds)
        }
        ("audio.start" | "audio.seek", "source_reused_after_ms") => ("Source reused", Milliseconds),
        ("audio.start" | "audio.seek", "buffered_opened_after_ms") => {
            ("Buffered track opened", Milliseconds)
        }
        ("audio.start" | "audio.seek", "range_received_after_ms") => {
            ("Range response received", Milliseconds)
        }
        ("audio.start", "rendered_after_ms") => ("First audio rendered", Milliseconds),
        ("audio.start", "waiting_for_stream_ms") => ("Waiting for stream", Milliseconds),
        ("audio.start", "waiting_for_audio_ms") => ("Waiting for audio", Milliseconds),
        ("audio.start", "waiting_for_device_ms") => ("Waiting for device", Milliseconds),
        ("audio.seek", "requested_ms") => ("Requested position", Position),
        ("audio.seek", "remote_requested_ms") => ("Remote request", Position),
        ("audio.seek", "from_ms") => ("Starting position", Position),
        ("audio.seek", "no_track_ms") => ("No track for seek", Position),
        ("audio.seek", "track_changed_ms") => ("Track changed during seek", Position),
        ("audio.seek", "clamped_ms") => ("Limited to duration", Position),
        ("audio.seek", "paused_at_ms") => ("Paused at", Position),
        ("audio.seek", "server_offset_ms") => ("Server start position", Position),
        ("audio.seek", "indexed_from_ms") => ("Index start position", Position),
        ("audio.seek", "window_reused_bytes") => ("Buffered data reused", Bytes),
        ("audio.seek", "waiting_at_ms") => ("Waiting for position", Position),
        ("audio.seek", "superseded_ms") => ("Replaced seek target", Position),
        ("audio.seek", "failed_at_ms") => ("Seek failed at", Position),
        ("audio.seek", "restored_ms") => ("Restored position", Position),
        ("audio.seek", "rendered_at_ms") => ("Audio rendered at", Position),
        ("audio.seek", "latency_ms") => ("Seek latency", Milliseconds),
        ("navidrome" | "lidarr", "connected") => ("Connected", Hidden),
        ("navidrome" | "lidarr", "connection_failed") => ("Connection failed", Hidden),
        ("navidrome" | "lidarr", "retry_login") => ("Retrying login", Hidden),
        ("navidrome", "authenticated_after_ms") => ("Login verified", Milliseconds),
        ("navidrome.album", "reindexed") => ("Album reindexed", Hidden),
        ("navidrome.plays", "reported") => ("Play counted", Hidden),
        ("navidrome.stream", "limited_to_kbps") => ("Converted to MP3 at", Kilobits),
        ("navidrome.stream", "mp3_fallback") => ("Switched to MP3", Hidden),
        ("navidrome.stream", "resumed_at_ms") => ("Stream resumed at", Position),
        ("navidrome.stream", "retries_restored_at_ms") => ("Retries restored at", Position),
        ("navidrome.stream", "trailer_read_ms") => ("Metadata request", Milliseconds),
        ("navidrome.playlists", "incomplete_playlist") => ("Incomplete playlist", Hidden),
        ("navidrome.playlists", "order_changed") => ("Playlist order changed", Hidden),
        ("navidrome.playlists", "saved") => ("Playlist saved", Hidden),
        ("navidrome.favorites" | "navidrome.playlists" | "lidarr", "write_unconfirmed") => {
            ("Save unconfirmed", Hidden)
        }
        ("library", "albums") => ("Albums loaded", Text),
        ("library", "fetch_failed") => ("Couldn’t load library", Hidden),
        ("library", "tracks_failed") => ("Couldn’t load songs", Hidden),
        ("discovery", "lookup_failed") => ("Lookup failed", Hidden),
        ("lidarr", "request_submitted") => ("Album requested", Hidden),
        ("lidarr", "indexed") => ("Album indexed", Hidden),
        ("lidarr", "confirmation_expired") => ("Confirmation expired", Hidden),
        ("lidarr", "root_unavailable") => ("Root folder unavailable", Hidden),
        ("lidarr", "profiles_unavailable") => ("Profiles unavailable", Hidden),
        ("lidarr", "release_unresolved") => ("Release unresolved", Hidden),
        ("lidarr", "artist_scan_pending") => ("Waiting for artist scan", Hidden),
        ("lidarr", "request_failed") => ("Request failed", Hidden),
        ("lidarr", "status_failed") => ("Status unavailable", Hidden),
        ("musicbrainz", "deferred_seconds") => ("Search deferred", Seconds),
        ("musicbrainz", "retry_after_seconds") => ("Retry delay", Seconds),
        (
            "navidrome"
            | "navidrome.album"
            | "navidrome.favorites"
            | "navidrome.index"
            | "navidrome.library"
            | "navidrome.search"
            | "navidrome.playlists"
            | "navidrome.plays"
            | "navidrome.stream"
            | "navidrome.stream.retry"
            | "lidarr"
            | "musicbrainz",
            key,
        ) => network(key)?,
        _ => return None,
    })
}

fn network(key: &str) -> Option<(&'static str, Unit)> {
    Some(match key {
        "invalid_address" => ("Invalid address", Hidden),
        "access_denied" => ("Access denied", Hidden),
        "not_found" => ("Not found", Hidden),
        "timeout" => ("Request timed out", Hidden),
        "connection_error" => ("Connection error", Hidden),
        "body_interrupted" => ("Response interrupted", Hidden),
        "invalid_range" => ("Invalid byte range", Hidden),
        "invalid_response" => ("Invalid response", Hidden),
        "response_too_large" => ("Response too large", Hidden),
        "http_status" => ("HTTP status", Text),
        _ => return None,
    })
}
