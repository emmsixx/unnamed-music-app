# How Unnamed Music works

Unnamed Music streams your Navidrome library on Windows, macOS, Linux and iPhone. You only need Lidarr if you want to request missing albums.

## Listening

Sign in with a username and password or an API key. Library opens on recently added albums with search at the top. The player stays available while you browse. On iPhone, each tab remembers where you were.

## Product principles

Playing an album or playlist copies its songs into the queue. You can then edit the playlist without interrupting playback. By default, the app asks before replacing a queue you’ve added songs to. When you return, it restores the queue paused where you left off.

Speed changes pitch. At 0.5× a song takes twice as long and sounds an octave lower. The clock still shows your place in the original recording.

## Finding missing music

Discover checks your library before offering to request an album. Confirm the artist and album to send a request to Lidarr. An imported album becomes playable once Navidrome lists its tracks.

## Platform

adaptive

The apps share a Rust core. Each has its own [interface](DESIGN.md), built with GPUI on desktop and SwiftUI on iPhone.

See the [listening guide](listening.md) for controls and settings, and the [roadmap](../ROADMAP.md) for proposed changes.
