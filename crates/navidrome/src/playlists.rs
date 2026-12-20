use super::{Credentials, Navidrome, Track};
use music_http::Error;
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub owner: Option<String>,
    pub cover_art: Option<String>,
    #[serde(default)]
    pub song_count: u32,
    #[serde(default)]
    pub duration: u32,
    #[serde(default, alias = "readOnly")]
    pub readonly: bool,
}

#[derive(Debug)]
pub struct PlaylistContents {
    pub info: Playlist,
    pub tracks: Vec<Track>,
}

impl PlaylistContents {
    fn complete(&self) -> bool {
        self.info.song_count as usize == self.tracks.len()
    }
}

pub enum PlaylistEdit<'a> {
    Append(&'a str),
    // Positions refer to the visible server order, including duplicate tracks.
    Remove { index: usize, visible: &'a [Track] },
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PlaylistError {
    #[error(transparent)]
    Http(#[from] Error),
    #[error("Enter a playlist name.")]
    EmptyName,
    #[error("You already have a playlist with that name. Choose another name.")]
    NameTaken,
    #[error("This playlist is read-only.")]
    ReadOnly,
    #[error("Navidrome returned an inconsistent song count. Refresh before editing this playlist.")]
    Incomplete,
    #[error("The playlist changed on Navidrome. Review the updated songs before removing one.")]
    Changed,
    #[error(
        "Couldn’t confirm that Navidrome saved the change. Refresh the playlist before trying again."
    )]
    Unconfirmed(Error),
}

impl Navidrome {
    fn playlist_info(&self, value: serde_json::Value) -> Result<Playlist, Error> {
        let declared_access = value
            .get("readonly")
            .or_else(|| value.get("readOnly"))
            .is_some();
        let mut info: Playlist = serde_json::from_value(value).map_err(|_| Error::Response)?;
        if info.id.is_empty() {
            return Err(Error::Response);
        }
        // Older servers can omit the OpenSubsonic readonly flag. API-key
        // sessions need no extra user lookup or administrator privileges.
        if !declared_access
            && let Credentials::Password { username, .. } = &self.credentials
            && let Some(owner) = &info.owner
            && !owner.is_empty()
            && !owner.eq_ignore_ascii_case(username)
        {
            info.readonly = true;
        }
        Ok(info)
    }

    pub async fn playlists(&self) -> Result<Vec<Playlist>, Error> {
        let mut data = self.call("getPlaylists", &[]).await?;
        if !data["playlists"].is_object() {
            return Err(Error::Response);
        }
        match data["playlists"]["playlist"].take() {
            serde_json::Value::Null => Ok(vec![]),
            serde_json::Value::Array(items) => {
                items.into_iter().map(|v| self.playlist_info(v)).collect()
            }
            _ => Err(Error::Response),
        }
    }

    fn playlist_contents(&self, mut data: serde_json::Value) -> Result<PlaylistContents, Error> {
        let mut playlist = data["playlist"].take();
        if !playlist.is_object() {
            return Err(Error::Response);
        }
        let tracks: Vec<Track> = match playlist["entry"].take() {
            serde_json::Value::Null => vec![],
            entries => serde_json::from_value(entries).map_err(|_| Error::Response)?,
        };
        // Dropping malformed entries would shift every later removal index.
        if tracks.iter().any(|track| track.id.is_empty()) {
            return Err(Error::Response);
        }
        let has_count = playlist.get("songCount").is_some();
        let mut info = self.playlist_info(playlist)?;
        if !has_count {
            info.song_count = u32::try_from(tracks.len()).map_err(|_| Error::TooLarge)?;
        }
        Ok(PlaylistContents { info, tracks })
    }

    pub async fn playlist(&self, id: &str) -> Result<PlaylistContents, Error> {
        let data = self.call("getPlaylist", &[("id", id)]).await?;
        let contents = self.playlist_contents(data)?;
        if contents.info.id != id {
            return Err(Error::Response);
        }
        Ok(contents)
    }

    /// Create only by name. Passing a playlistId to createPlaylist would
    /// replace all entries. A lost reply is reconciled by reads, never replayed.
    pub async fn create_playlist(
        &self,
        name: &str,
        song: Option<&str>,
    ) -> Result<PlaylistContents, PlaylistError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(PlaylistError::EmptyName);
        }
        let previous = self.playlists().await?;
        if previous.iter().any(|p| !p.readonly && p.name == name) {
            return Err(PlaylistError::NameTaken);
        }
        let mut params = vec![("name", name)];
        if let Some(id) = song {
            params.push(("songId", id));
        }
        let result = self
            .call("createPlaylist", &params)
            .await
            .and_then(|data| self.playlist_contents(data));
        let matches = |p: &PlaylistContents| {
            p.complete()
                && p.info.name == name
                && !p.info.readonly
                && !previous.iter().any(|old| old.id == p.info.id)
                && p.tracks.iter().map(|track| track.id.as_str()).eq(song)
        };
        let cause = match result {
            Ok(playlist) if matches(&playlist) => return Ok(playlist),
            Err(Error::Unauthorized) => return Err(Error::Unauthorized.into()),
            Err(err) => err,
            Ok(_) => Error::Response,
        };
        let unconfirmed = PlaylistError::Unconfirmed(cause);
        if let Ok(items) = self.playlists().await {
            let mut candidates = items.iter().filter(|p| {
                p.name == name && !p.readonly && !previous.iter().any(|old| old.id == p.id)
            });
            if let Some(candidate) = candidates.next()
                && candidates.next().is_none()
                && let Ok(playlist) = self.playlist(&candidate.id).await
                && matches(&playlist)
            {
                return Ok(playlist);
            }
        }
        Err(unconfirmed)
    }

    /// updatePlaylist removes by index. Re-read immediately before the write
    /// to catch prior reorders. A concurrent server edit can still race it.
    pub async fn edit_playlist(
        &self,
        id: &str,
        edit: PlaylistEdit<'_>,
    ) -> Result<PlaylistContents, PlaylistError> {
        let before = self.playlist(id).await?;
        if before.info.readonly {
            return Err(PlaylistError::ReadOnly);
        }
        // A server may omit inaccessible songs. Visible songs can still
        // play, but their indices and the result of an edit cannot be verified.
        if !before.complete() {
            return Err(PlaylistError::Incomplete);
        }
        let mut expected: Vec<_> = before.tracks.iter().map(|t| t.id.as_str()).collect();
        let position;
        let change = match edit {
            PlaylistEdit::Append(song) => {
                expected.push(song);
                ("songIdToAdd", song)
            }
            PlaylistEdit::Remove { index, visible } => {
                if index >= expected.len()
                    || !visible
                        .iter()
                        .map(|t| t.id.as_str())
                        .eq(expected.iter().copied())
                {
                    return Err(PlaylistError::Changed);
                }
                expected.remove(index);
                position = index.to_string();
                ("songIndexToRemove", position.as_str())
            }
        };
        let result = self
            .call("updatePlaylist", &[("playlistId", id), change])
            .await;
        if matches!(result, Err(Error::Unauthorized)) {
            return Err(PlaylistError::ReadOnly);
        }
        // A successful update returns no songs. The same read confirms an
        // uncertain write if a proxy dropped the reply after applying it.
        let updated = self.playlist(id).await;
        let cause = result
            .err()
            .or_else(|| updated.as_ref().err().copied())
            .unwrap_or(Error::Response);
        if let Ok(contents) = updated
            && contents.complete()
            && contents.tracks.iter().map(|t| t.id.as_str()).eq(expected)
        {
            return Ok(contents);
        }
        Err(PlaylistError::Unconfirmed(cause))
    }
}
