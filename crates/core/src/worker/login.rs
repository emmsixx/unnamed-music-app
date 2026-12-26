//! Verify the server before opening an account's local files. A slow
//! schema read, migration or large saved queue must not hold up Sign Out.
use super::{Login, LoginSource, Navidrome, Worker};
use crate::{Account, Credentials};
use std::{sync::Arc, time::Instant};

impl Worker {
    pub(super) fn connect(&mut self, mut login: Login, source: LoginSource) {
        let connection = &mut login.navidrome;
        connection.server = connection.server.trim().to_owned();
        let invalid = match &mut connection.credentials {
            Credentials::ApiKey(key) => {
                *key = key.trim().to_owned();
                key.is_empty()
            }
            Credentials::Password { username, password } => {
                *username = username.trim().to_owned();
                username.is_empty() || password.is_empty()
            }
        };
        if invalid || connection.server.is_empty() {
            self.error("Enter a server address and your credentials.");
            self.publish();
            return;
        }
        self.snapshot.connecting = true;
        self.snapshot.error = None;
        self.publish();
        self.epoch += 1;
        let started = Instant::now();
        self.login_task = Some(self.start(
            async move {
                let result = Navidrome::connect(
                    &login.navidrome.server,
                    login.navidrome.credentials.clone(),
                )
                .await;
                (result, login)
            },
            move |this, (result, login)| {
                this.login_task = None;
                match result {
                    Err(e) => {
                        this.snapshot.connecting = false;
                        // Reopen the vault on explicit retry. A failed attempt
                        // must not leave a second copy of the password here.
                        this.snapshot.can_retry_login |= source == LoginSource::Restore;
                        this.journal.network("navidrome", e);
                        this.error(e);
                    }
                    Ok(nav) => {
                        this.journal.record(
                            "navidrome",
                            "authenticated_after_ms",
                            started.elapsed().as_millis() as u64,
                        );
                        this.open_account(nav, login, source);
                    }
                }
            },
        ));
    }

    fn open_account(&mut self, nav: Navidrome, login: Login, source: LoginSource) {
        let account = match &login.navidrome.credentials {
            Credentials::ApiKey(k) => format!("key:{k}"),
            Credentials::Password { username, .. } => format!("user:{username}"),
        };
        let root = self.root.clone();
        let server = login.navidrome.server.clone();
        let started = Instant::now();
        let opening = self.store.open(root, server, account);

        // A running SQLite call may outlive cancellation. Only the
        // epoch-checked reply can install a cache or write credentials.
        self.login_task = Some(self.start(opening, move |this, result| {
            this.login_task = None;
            this.snapshot.connecting = false;
            this.snapshot.can_retry_login = false;
            match result {
                Ok(Ok(cache)) => {
                    this.journal.record(
                        "storage",
                        "restored_after_ms",
                        started.elapsed().as_millis() as u64,
                    );
                    this.install_storage(cache);
                }
                Ok(Err(e)) => {
                    this.journal.record("storage", "open_failed", 0);
                    this.error(e);
                }
                Err(_) => {
                    this.journal.record("storage", "restore_failed", 0);
                    this.error("Could not open the local music cache.");
                }
            }
            this.snapshot.account = Some(Arc::new(Account {
                server: nav.address(),
                username: match &login.navidrome.credentials {
                    Credentials::Password { username, .. } => Some(username.clone()),
                    Credentials::ApiKey(_) => None,
                },
                version: nav.version.clone(),
            }));
            this.nav = Some(nav);
            this.snapshot.connected = true;
            this.journal.record("navidrome", "connected", 0);
            let lid = login.lidarr.clone();
            this.login = Some(login);
            if source == LoginSource::User {
                this.save_login();
            }
            this.library(String::new());
            if let Some(config) = lid {
                this.connect_lidarr(config, source);
            }
        }));
    }
}
