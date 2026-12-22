//! Credential stores can wait for an OS prompt. Keep that wait off both
//! the control worker and the network runtime's async executor threads.
use super::{Login, LoginSource, Notice, Worker};
use futures_util::{FutureExt, future::Shared};
use std::time::Duration;
use tokio::sync::oneshot;

pub(super) type Pending = Shared<oneshot::Receiver<()>>;

impl Worker {
    pub(super) fn restore_login(&mut self) {
        if matches!(self.notice, Notice::General | Notice::Credentials) {
            self.snapshot.error = None;
        }
        let Some(vault) = self.vault.clone() else {
            self.saved_login_missing(false);
            self.publish();
            return;
        };
        self.snapshot.connecting = true;
        self.publish();
        self.login_task = Some(self.start(
            async move {
                tokio::time::timeout(
                    Duration::from_secs(5),
                    tokio::task::spawn_blocking(move || vault.load()),
                )
                .await
            },
            |this, result| {
                this.login_task = None;
                this.snapshot.connecting = false;
                match result {
                    Ok(Ok(Some(saved))) => this.connect(saved, LoginSource::Restore),
                    Ok(_) => this.saved_login_missing(false),
                    Err(_) => this.saved_login_missing(true),
                }
            },
        ));
    }

    fn saved_login_missing(&mut self, timed_out: bool) {
        if timed_out || self.snapshot.can_retry_login {
            self.snapshot.can_retry_login = false;
            self.journal.record(
                "session",
                if timed_out {
                    "keychain_timeout"
                } else {
                    "keychain_unavailable"
                },
                0,
            );
            if self.snapshot.error.is_none() {
                self.report(
                    Notice::Credentials,
                    "Saved credentials are unavailable. Sign in again.",
                );
            }
        }
    }

    pub(crate) fn save_login(&mut self) {
        if self.vault.is_some()
            && let Some(login) = &self.login
        {
            self.write_credentials(Some(login.clone()));
        }
    }

    pub(super) fn clear_login(&mut self) {
        self.write_credentials(None);
    }

    fn write_credentials(&mut self, login: Option<Login>) {
        let Some(vault) = self.vault.clone() else {
            return;
        };
        // Suppress restoration *before* acknowledging a disconnect. A
        // terminated app must never restore an old account or Lidarr key.
        vault.disable_restore();
        let saving = login.is_some();
        let (ack, pending) = oneshot::channel();
        let current = pending.shared();
        let previous = self.credential_write.replace(current.clone());
        let finished = self.reply(move |this, ok: bool| {
            if this
                .credential_write
                .as_ref()
                .is_some_and(|last| last.ptr_eq(&current))
            {
                this.credential_write = None;
                this.credentials_written(saving, ok);
            }
            let _ = ack.send(());
        });
        self.rt.spawn(async move {
            if let Some(previous) = previous {
                // An obsolete account's reply may have been discarded.
                let _ = previous.await;
            }
            let ok = tokio::task::spawn_blocking(move || vault.write(login.as_ref()))
                .await
                .unwrap_or(false);
            finished(ok);
        });
    }

    fn credentials_written(&mut self, saving: bool, ok: bool) {
        if ok && (!saving || self.vault.as_ref().is_some_and(|v| v.enable_restore())) {
            self.resolve(Notice::Credentials);
            return;
        }
        let (event, message) = if saving {
            (
                "keychain_unavailable",
                "Connected for this session. Couldn’t save your login on this device.",
            )
        } else {
            (
                "keychain_delete_failed",
                "Signed out. Couldn’t remove the saved login from this device.",
            )
        };
        self.journal.record("session", event, 0);
        // A device or playback failure during an OS prompt needs to stay visible.
        if self.snapshot.error.is_none() || self.notice == Notice::Credentials {
            self.report(Notice::Credentials, message);
        }
    }

    /// A checkpoint includes earlier saves even when the database finishes first.
    pub(super) fn after_credentials(&self, ack: oneshot::Sender<()>) -> oneshot::Sender<()> {
        let Some(pending) = self.credential_write.clone() else {
            return ack;
        };
        let (saved, database) = oneshot::channel();
        self.rt.spawn(async move {
            let _ = database.await;
            let _ = pending.await;
            let _ = ack.send(());
        });
        saved
    }
}
