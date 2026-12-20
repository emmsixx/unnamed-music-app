//! Only fixed event identifiers, numeric counters and the app build are logged.
//! Inputs, artist names, URLs, network errors and headers never reach disk.
use std::{
    collections::VecDeque,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

const LIMIT: u64 = 128 * 1024;
const LINES: usize = 600;

#[derive(Clone, Copy, Debug)]
pub enum DeviceEvent {
    OutputReady,
    OutputError,
    Interrupted,
    InterruptionEnded,
    HeadphonesDisconnected,
    RouteChanged,
}
impl DeviceEvent {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::OutputReady => "output_ready",
            Self::OutputError => "output_unavailable",
            Self::Interrupted => "interruption",
            Self::InterruptionEnded => "interruption_ended",
            Self::HeadphonesDisconnected => "headphones_disconnected",
            Self::RouteChanged => "route_changed",
        }
    }
}

#[derive(Clone)]
pub(crate) struct Journal {
    file: PathBuf,
    lines: Arc<Mutex<VecDeque<String>>>,
}

impl Journal {
    pub fn network(&self, area: &'static str, error: music_http::Error) {
        use music_http::Error;
        let event = match error {
            Error::Address => "invalid_address",
            Error::Unauthorized => "access_denied",
            Error::Timeout => "timeout",
            Error::Connection => "connection_error",
            Error::Interrupted => "body_interrupted",
            Error::Range => "invalid_range",
            Error::Status(code) => return self.record(area, "http_status", code.into()),
            Error::Response => "invalid_response",
            Error::TooLarge => "response_too_large",
        };
        self.record(area, event, 0);
    }

    pub fn lidarr(&self, error: music_lidarr::Error) {
        use music_lidarr::Error;
        let event = match error {
            Error::Http(error) => return self.network("lidarr", error),
            Error::Root => "root_unavailable",
            Error::Profiles => "profiles_unavailable",
            Error::Lookup => "release_unresolved",
            Error::Unconfirmed => "write_unconfirmed",
        };
        self.record("lidarr", event, 0);
    }

    pub fn new(root: &Path) -> Self {
        Self {
            file: root.join("diagnostics.log"),
            lines: Default::default(),
        }
    }

    pub fn load(&self) {
        if let Some(dir) = self.file.parent() {
            let _ = fs::create_dir_all(dir);
        }
        for path in [self.file.with_extension("previous"), self.file.clone()] {
            if fs::metadata(&path).is_ok_and(|m| m.len() <= LIMIT + 256)
                && let Ok(contents) = fs::read_to_string(path)
            {
                for line in contents.lines() {
                    self.remember(line.to_owned());
                }
            }
        }
    }

    fn remember(&self, line: String) {
        if let Ok(mut lines) = self.lines.lock() {
            if lines.len() >= LINES {
                lines.pop_front();
            }
            lines.push_back(line);
        }
    }

    pub fn app_started(&self) {
        // A single export may span several installs of the same sideloaded app.
        self.write("app", "started", crate::version());
    }

    pub fn record(&self, area: &'static str, event: &'static str, value: u64) {
        self.write(area, event, value);
    }

    fn write(&self, area: &'static str, event: &'static str, value: impl std::fmt::Display) {
        tracing::info!(area, event, %value);
        let now = time::OffsetDateTime::now_utc();
        let line = format!(
            "{}T{:02}:{:02}:{:02}.{:03}Z  {area}  {event}  {value}",
            now.date(),
            now.hour(),
            now.minute(),
            now.second(),
            now.millisecond()
        );
        self.remember(line.clone());
        if fs::metadata(&self.file).is_ok_and(|meta| meta.len() >= LIMIT) {
            let old = self.file.with_extension("previous");
            let _ = fs::remove_file(&old);
            let _ = fs::rename(&self.file, old);
        }
        if let Ok(mut file) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.file)
        {
            let _ = writeln!(file, "{line}");
        }
    }

    pub fn export(&self) -> String {
        let mut text = format!(
            "Unnamed Music {} • {} {}\nUTC  component  event  value\n",
            crate::version(),
            std::env::consts::OS,
            std::env::consts::ARCH
        );
        if let Ok(lines) = self.lines.lock() {
            for line in lines.iter() {
                text.push_str(line);
                text.push('\n');
            }
        }
        text
    }
}
