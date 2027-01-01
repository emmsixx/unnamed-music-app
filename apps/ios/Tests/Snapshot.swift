// Shared by the host integration checks and the offline iPhone UI tests.
// Empty lists have no associated Rust allocation.
extension AppSnapshot {
    static func fixture() -> AppSnapshot {
        let songs = TrackList(noHandle: .init())
        let albums = AlbumList(noHandle: .init())
        let releases = DiscoveryList(noHandle: .init())
        return AppSnapshot(
            revision: 0, artworkRevision: 0, connected: true, connecting: false,
            canRetryLogin: false, lidarrConnected: false, lidarrConnecting: false, canRetryLidarr: false,
            error: nil, libraryError: nil, moreError: nil, moreSongsError: nil, albumError: nil,
            libraryBusy: false, albumBusy: false, more: false, moreSongs: false, query: "", albums: albums, results: songs,
            artistSeeds: albums, detail: nil, tracks: songs, albumDuration: nil,
            multipleDiscs: false, discovering: false, discoveryError: nil,
            discoveryQuery: "", suggestions: releases, requests: releases, refreshingRequests: false,
            requestsUnavailable: false,
            playlists: PlaylistsView(
                items: PlaylistList(noHandle: .init()), selected: nil, tracks: songs, current: nil,
                loading: false, saving: false, error: nil, saved: 0),
            queue: songs, nowPlaying: nil, favorite: nil, durationMs: 0, currentAlbumId: nil, current: nil,
            canSkipNext: false, canSkipBack: false, playing: false,
            trackRevision: 0, timelineRevision: 0,
            buffering: false, showBuffering: false, outputStops: 0, shuffled: false, repeatMode: .off, speed: 100,
            account: nil, quality: .original, leveling: .off, reportPlays: false, coverLimit: 128,
            askReplace: true, replacing: nil, sleep: nil,
            coverBytes: nil, clearingCovers: false)
    }
}
