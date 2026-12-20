use crate::{Album, Candidate, LidarrConnection, Request, Stage, worker::Worker};
use music_discovery::match_album;
use music_lidarr::Lidarr;
use music_navidrome::Navidrome;
use sha2::{Digest, Sha256};

enum RequestError {
    Navidrome(music_http::Error),
    Lidarr(music_lidarr::Error),
}

impl RequestError {
    fn report(self, journal: &crate::Journal) -> String {
        match self {
            Self::Navidrome(err) => {
                journal.network("navidrome.index", err);
                format!("Navidrome check failed. {err}")
            }
            Self::Lidarr(err) => {
                journal.lidarr(err);
                err.to_string()
            }
        }
    }
}

async fn playable(nav: &Navidrome, item: &Candidate) -> Result<Option<Album>, RequestError> {
    let found = nav
        .search(&item.title)
        .await
        .map_err(RequestError::Navidrome)?;
    let Some(album) = match_album(item, &found.albums) else {
        return Ok(None);
    };
    if nav
        .tracks(&album.id)
        .await
        .map_err(RequestError::Navidrome)?
        .is_empty()
    {
        return Ok(None);
    }
    Ok(Some(album.clone()))
}

async fn submit(
    nav: Navidrome,
    lid: Lidarr,
    item: Candidate,
) -> Result<(Stage, Option<Album>), RequestError> {
    if let Some(album) = playable(&nav, &item).await? {
        return Ok((Stage::Ready, Some(album)));
    }
    Ok((
        lid.request(&item).await.map_err(RequestError::Lidarr)?,
        None,
    ))
}

async fn check(
    nav: Navidrome,
    lid: Lidarr,
    mut item: Candidate,
) -> Result<(Candidate, Stage, Option<Album>), RequestError> {
    let stage = lid.status(&mut item).await.map_err(RequestError::Lidarr)?;
    if stage == Stage::Indexing
        && let Some(album) = playable(&nav, &item).await?
    {
        return Ok((item, Stage::Ready, Some(album)));
    }
    Ok((item, stage, None))
}

impl Worker {
    fn request_key(&self) -> Option<String> {
        let config = self.login.as_ref()?.lidarr.as_ref()?;
        Some(format!(
            "requests:{:x}",
            Sha256::digest(config.server.trim().trim_end_matches('/').as_bytes())
        ))
    }
    fn save_requests(&mut self) -> bool {
        if let (Some(db), Some(key)) = (&self.store, self.request_key()) {
            match db.put(&key, &self.snapshot.requests) {
                Ok(()) => return true,
                Err(err) => self.error(err),
            }
        } else {
            self.error("Can't save request status. Check local storage.");
        }
        false
    }

    pub fn connect_lidarr(&mut self, mut config: LidarrConnection) {
        if self.snapshot.lidarr_connecting {
            return;
        }
        config.server = config.server.trim().to_owned();
        config.api_key = config.api_key.trim().to_owned();
        config.root = config.root.trim().to_owned();
        self.snapshot.lidarr_connecting = true;
        self.snapshot.error = None;
        self.lid_generation += 1;
        let generation = self.lid_generation;
        self.start(
            async move {
                let result = Lidarr::connect(&config.server, &config.api_key, &config.root).await;
                (config, result)
            },
            move |this, (config, result)| {
                if generation != this.lid_generation {
                    return;
                }
                this.snapshot.lidarr_connecting = false;
                match result {
                    Ok(lid) => {
                        this.lid = Some(lid);
                        this.polling.clear();
                        this.snapshot.lidarr_connected = true;
                        if let Some(login) = this.login.as_mut() {
                            login.lidarr = Some(config);
                        }
                        this.save_login();
                        this.snapshot.requests = this
                            .request_key()
                            .and_then(|key| this.store.as_ref()?.get(&key).ok().flatten())
                            .unwrap_or_default();
                        this.refresh_requests();
                        this.journal.record("lidarr", "connected", 0);
                    }
                    Err(err) => {
                        this.error(err);
                        this.journal.lidarr(err);
                    }
                }
            },
        );
    }

    pub fn disconnect_lidarr(&mut self) {
        self.lid_generation += 1;
        self.lid = None;
        self.snapshot.lidarr_connected = false;
        self.snapshot.lidarr_connecting = false;
        self.snapshot.requests.clear();
        self.polling.clear();
        if let Some(login) = self.login.as_mut() {
            login.lidarr = None;
        }
        self.save_login();
    }

    pub fn request(&mut self, group: String) {
        let (Some(nav), Some(lid)) = (self.nav.clone(), self.lid.clone()) else {
            self.error("Connect Lidarr in Settings to request an album.");
            return;
        };
        if self.polling.contains(&group) {
            return;
        }
        let item = if let Some(row) = self.snapshot.request_for(&group) {
            if row.stage != Stage::Attention {
                return;
            }
            row.item.clone()
        } else if let Some(row) = self
            .snapshot
            .suggestions
            .iter()
            .find(|s| s.item.group == group && s.album.is_none())
        {
            row.item.clone()
        } else {
            return;
        };
        self.snapshot.requests.retain(|r| r.item.group != group);
        self.snapshot.requests.insert(
            0,
            Request {
                item: item.clone(),
                stage: Stage::Requesting,
                album: None,
                detail: None,
            },
        );
        // Persist intent before a network write. Relaunch only reconciles it.
        if !self.save_requests() {
            self.snapshot.requests[0].stage = Stage::Attention;
            return;
        }
        self.polling.insert(group.clone());
        self.journal.record("lidarr", "request_submitted", 0);
        let generation = self.lid_generation;
        self.start(submit(nav, lid, item), move |this, result| {
            if generation != this.lid_generation {
                return;
            }
            this.polling.remove(&group);
            if let Some(row) = this
                .snapshot
                .requests
                .iter_mut()
                .find(|r| r.item.group == group)
            {
                match result {
                    Ok((stage, album)) => {
                        row.stage = stage;
                        row.album = album;
                    }
                    Err(err) => {
                        row.stage = Stage::Attention;
                        row.detail = Some(err.report(&this.journal));
                    }
                }
            }
            this.save_requests();
        });
    }

    pub fn refresh_requests(&mut self) {
        let (Some(nav), Some(lid)) = (&self.nav, &self.lid) else {
            return;
        };
        for row in &self.snapshot.requests {
            if matches!(row.stage, Stage::Ready | Stage::Attention)
                || !self.polling.insert(row.item.group.clone())
            {
                continue;
            }
            let group = row.item.group.clone();
            let generation = self.lid_generation;
            self.start(
                check(nav.clone(), lid.clone(), row.item.clone()),
                move |this, result| {
                    if generation != this.lid_generation {
                        return;
                    }
                    this.polling.remove(&group);
                    let Some(row) = this
                        .snapshot
                        .requests
                        .iter_mut()
                        .find(|r| r.item.group == group)
                    else {
                        return;
                    };
                    match result {
                        Ok((item, stage, album)) => {
                            row.item = item;
                            row.stage = stage;
                            row.album = album;
                            row.detail = (stage == Stage::Attention)
                                .then(|| "Check the download or import in Lidarr.".into());
                            if stage == Stage::Ready {
                                this.journal.record("lidarr", "indexed", 0);
                                if this.snapshot.query.is_empty() && this.snapshot.detail.is_none()
                                {
                                    this.library(String::new(), false);
                                }
                            }
                        }
                        Err(err) => {
                            row.detail = Some(err.report(&this.journal));
                            if row.stage == Stage::Requesting {
                                row.stage = Stage::Attention;
                            }
                        }
                    }
                    this.save_requests();
                },
            );
        }
    }
}
