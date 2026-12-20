use crate::{Connection, LidarrConnection, Queue};
use keyring::Entry;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Volume {
    level: u8,
    muted: bool,
}

impl Default for Volume {
    fn default() -> Self {
        Self {
            level: 100,
            muted: false,
        }
    }
}

impl Volume {
    pub fn percent(self) -> u8 {
        if self.muted {
            0
        } else {
            self.level.clamp(1, 100)
        }
    }

    pub(crate) fn set(&mut self, percent: u8) {
        self.muted = percent == 0;
        if !self.muted {
            self.level = percent.min(100);
        }
    }

    pub(crate) fn toggle_mute(&mut self) {
        self.muted = !self.muted;
    }
}

#[derive(Serialize, Deserialize)]
pub(crate) struct SavedSession {
    pub queue: Queue,
    pub position: u32,
    pub speed: u16,
    #[serde(default)]
    pub volume: Volume,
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
