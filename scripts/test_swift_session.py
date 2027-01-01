"""Serve an in-memory library and read-only Lidarr fixture to the host Swift test."""

import io
import json
import math
import os
import struct
import subprocess
import sys
import threading
import wave
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlsplit


def tone_sequence():
    # Three two-second notes and a final 750 ms beyond the whole-second
    # library duration. A clock-only seek plays the wrong one.
    data = io.BytesIO()
    with wave.open(data, "wb") as writer:
        writer.setparams((1, 2, 48000, 0, "NONE", ""))
        for hz in (440, 660, 520):
            note = [int(16000 * math.sin(math.tau * hz * i / 48000)) for i in range(4800)]
            writer.writeframes(struct.pack("<4800h", *note) * 20)
        tail = [int(16000 * math.sin(math.tau * 840 * i / 48000)) for i in range(36000)]
        writer.writeframes(struct.pack("<36000h", *tail))
    return data.getvalue()


class MusicHandler(BaseHTTPRequestHandler):
    audio = tone_sequence()
    # One valid grayscale PNG. The fixture needs no local artwork or image library.
    cover = bytes.fromhex(
        "89504e470d0a1a0a0000000d4948445200000001000000010804000000b51c0c02"
        "0000000b4944415478da6364f80f00010501012718e3660000000049454e44ae426082"
    )
    album = dict(id="collection", name="Tone studies", artist="Oscillator", songCount=180)
    navigation_albums = [
        dict(id=key, name=key.title(), artist="Fixture", songCount=1)
        for key in ("first", "second")
    ]
    playlist = dict(id="mix", name="Mix", songCount=2)

    def log_message(self, *args):
        pass  # Never print authenticated URLs.

    def reply(self, **result):
        envelope = {"subsonic-response": {"status": "ok", **result}}
        self.write_body("application/json", json.dumps(envelope).encode())

    def write_body(self, kind, data):
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        url = urlsplit(self.path)
        query = parse_qs(url.query)
        if url.path == "/music/api/v1/rootfolder":
            if self.headers.get("X-Api-Key") != "lidarr-fixture" or query:
                self.send_error(401)
                return
            roots = [dict(path="/local-fixture", defaultQualityProfileId=1,
                          defaultMetadataProfileId=1)]
            self.write_body("application/json", json.dumps(roots).encode())
        elif url.path == "/music/rest/getOpenSubsonicExtensions":
            self.reply(openSubsonicExtensions=[{"name": "apiKeyAuthentication"}])
        elif query.get("apiKey") == ["navigation-fixture"]:
            self.navigation(url.path, query)
        elif query.get("apiKey") != ["fixture-key"]:
            self.send_error(401)
        elif url.path == "/music/rest/ping":
            self.reply()
        elif url.path == "/music/rest/getAlbumList2":
            self.reply(albumList2={"album": [self.album]})
        elif url.path == "/music/rest/search3" and query.get("query") == ["Study"]:
            start = int(query["songOffset"][0])
            count = int(query["songCount"][0])
            albums = [self.album] if query["albumCount"] == ["60"] else []
            songs = [dict(id=f"tone-{i}", title=f"Study {i}", albumId="collection")
                     for i in range(start + 1, min(start + count, 63) + 1)]
            self.reply(searchResult3={"album": albums, "song": songs})
        elif url.path == "/music/rest/getAlbum" and query.get("id") == ["collection"]:
            songs = [
                dict(id=f"tone-{i}", title=f"Study {i}", duration=6, suffix="wav",
                     track=i, coverArt=f"cover-{i}", albumId="collection",
                     album=self.album["name"], artist=self.album["artist"])
                for i in range(1, self.album["songCount"] + 1)
            ]
            self.reply(album={**self.album, "song": songs})
        elif url.path == "/music/rest/getCoverArt" and query.get("size") == ["420"]:
            with self.server.lock:
                self.server.covers.append(query["id"][0])
            if not self.server.playing.wait(timeout=10):
                self.send_error(504)
                return
            self.write_body("image/png", self.cover)
        elif url.path == "/music/rest/stream" and query.get("id") == ["tone-180"]:
            self.server.playing.set()
            self.write_body("audio/wav", self.audio)
        elif url.path == "/music/rest/getSong" and query.get("id") == ["tone-180"]:
            # The first response is incomplete. Only a fresh read can tell
            # the player that this song is already a favorite.
            with self.server.lock:
                unavailable = self.server.favorite_unavailable
                favorite = self.server.favorite
                self.server.favorite_unavailable = False
            if unavailable:
                self.reply()
            else:
                song = dict(id="tone-180", title="Study 180", isDir=False)
                if favorite:
                    song["starred"] = "2026-12-01T00:00:00Z"
                self.reply(song=song)
        elif url.path in ("/music/rest/star", "/music/rest/unstar") and query.get("id") == ["tone-180"]:
            with self.server.lock:
                self.server.favorite = url.path == "/music/rest/star"
                self.server.favorite_writes.append(self.server.favorite)
            self.reply()
        else:
            self.send_error(404)

    def navigation(self, path, query):
        if path == "/music/rest/ping":
            self.reply()
        elif path == "/music/rest/getAlbumList2":
            self.reply(albumList2={"album": self.navigation_albums})
        elif path == "/music/rest/search3" and query.get("query") == ["First"]:
            hit = dict(id="first-song", albumId="first", title="Study", duration=6, suffix="wav")
            self.reply(searchResult3={"album": [self.navigation_albums[0]], "song": [hit]})
        elif path == "/music/rest/getSong" and query.get("id") == ["first-song"]:
            self.reply(song=dict(id="first-song", title="Study", isDir=False))
        elif path == "/music/rest/stream" and query.get("id") == ["first-song"]:
            # The navigation check skips between duplicate occurrences
            # immediately. Rust cancels the superseded request mid-write.
            try:
                self.write_body("audio/wav", self.audio)
            except (BrokenPipeError, ConnectionResetError):
                pass
        elif path == "/music/rest/getAlbum":
            for album in self.navigation_albums:
                if query.get("id") == [album["id"]]:
                    song = dict(id=album["id"] + "-song", albumId=album["id"], title="Study")
                    self.reply(album={**album, "song": [song]})
                    return
            self.send_error(404)
        elif path == "/music/rest/getPlaylists":
            self.reply(playlists={"playlist": [self.playlist]})
        elif path == "/music/rest/getPlaylist" and query.get("id") == ["mix"]:
            entry = dict(id="first-song", albumId="first", title="Study")
            self.reply(playlist={**self.playlist, "entry": [entry, entry]})
        else:
            self.send_error(404)


def main(executable, directory):
    with ThreadingHTTPServer(("127.0.0.1", 0), MusicHandler) as server:
        server.playing = threading.Event()
        server.lock = threading.Lock()
        server.covers = []
        server.favorite = True
        server.favorite_unavailable = True
        server.favorite_writes = []
        worker = threading.Thread(target=server.serve_forever, daemon=True)
        worker.start()
        try:
            subprocess.run(
                [executable, f"http://127.0.0.1:{server.server_port}/music", directory],
                check=True,
                timeout=45,
                env=dict(os.environ, NO_PROXY="*", no_proxy="*"),
            )
        finally:
            server.shutdown()
            worker.join()
        expected = [f"cover-{i}" for i in (1, 2, 3, 4, 135, 179, 180)]
        if sorted(server.covers) != sorted(expected):
            raise AssertionError("Only visible and playing covers should reach the server once each")
        if server.favorite_writes != [False, True]:
            raise AssertionError("Expected one unstar and one star of the playing song")


if __name__ == "__main__":
    main(*sys.argv[1:])
