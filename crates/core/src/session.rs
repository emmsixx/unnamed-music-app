use crate::{Connection, LidarrConnection, Queue};
use keyring::Entry;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub(crate) struct SavedSession {
    pub queue: Queue,
    pub position: u32,
    pub speed: u16,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Login {
    pub navidrome: Connection,
    pub lidarr: Option<LidarrConnection>,
}

// A single private item, without a team prefix, custom access group or
// synchronizable flag. A different signing identity can simply sign in again.
pub(crate) struct Vault {
    entry: Option<Entry>,
}

impl Vault {
    pub fn new(remember: bool) -> Self {
        let entry = remember
            .then(|| Entry::new("UnnamedMusic", "server-credentials").ok())
            .flatten();
        Self { entry }
    }

    pub fn load(&self) -> Option<Login> {
        serde_json::from_slice(&self.entry.as_ref()?.get_secret().ok()?).ok()
    }

    pub fn save(&self, config: &Login) -> bool {
        let Some(entry) = &self.entry else {
            return false;
        };
        let Ok(data) = serde_json::to_vec(config) else {
            return false;
        };
        entry.set_secret(&data).is_ok()
    }

    pub fn clear(&self) -> bool {
        self.entry.as_ref().is_none_or(|entry| {
            matches!(
                entry.delete_credential(),
                Ok(()) | Err(keyring::Error::NoEntry)
            )
        })
    }
}
