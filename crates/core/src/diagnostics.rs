//! Only fixed event identifiers, numeric counters and the app build are logged.
//! Inputs, artist names, URLs, network errors and headers never reach disk.
mod history;
mod output;
mod schema;
mod view;
use std::{
    cell::RefCell,
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
pub use view::{DiagnosticEvent, DiagnosticLog};

const LIMIT: u64 = 128 * 1024;
const LINES: usize = 600;

#[derive(Clone, Copy, Debug)]
pub enum DeviceEvent {
    OutputOpening,
    OutputReady,
    OutputError,
    /// Route delay in milliseconds for hosts without per-buffer timestamps.
    OutputLatency(u32),
    OutputUnderruns(u64),
    Interrupted,
    InterruptionEnded,
    HeadphonesDisconnected,
    RouteChanged,
}
impl DeviceEvent {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::OutputOpening => "output_opening",
            Self::OutputReady => "output_ready",
            Self::OutputError => "output_unavailable",
            Self::OutputLatency(_) => "output_latency_ms",
            Self::OutputUnderruns(_) => "output_underruns",
            Self::Interrupted => "interruption",
            Self::InterruptionEnded => "interruption_ended",
            Self::HeadphonesDisconnected => "headphones_disconnected",
            Self::RouteChanged => "route_changed",
        }
    }
}

pub(crate) struct Journal {
    file: PathBuf,
    // Only the control thread handles the file. A UI reading this log
    // does not hold the file handle or wait on a disk operation.
    output: RefCell<output::LogFile>,
    pub view: LogView,
}

#[derive(Clone, Default)]
pub(crate) struct LogView(Arc<Mutex<History>>);

#[derive(Default)]
struct History {
    lines: VecDeque<String>,
    export: Option<Arc<DiagnosticLog>>,
}

impl Journal {
    pub fn network(&self, area: &'static str, error: music_http::Error) {
        use music_http::Error;
        let event = match error {
            Error::Address => "invalid_address",
            Error::Unauthorized => "access_denied",
            Error::NotFound => "not_found",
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
            Error::ArtistScan => "artist_scan_pending",
        };
        self.record("lidarr", event, 0);
    }

    pub fn new(root: &Path) -> Self {
        Self {
            file: root.join("diagnostics.log"),
            output: RefCell::default(),
            view: LogView::default(),
        }
    }

    pub fn load(&self) {
        if let Some(dir) = self.file.parent() {
            let _ = fs::create_dir_all(dir);
        }
        for path in [self.file.with_extension("previous"), self.file.clone()] {
            history::read(&path, |line| self.remember(line));
        }
    }

    fn remember(&self, line: String) {
        if let Ok(mut history) = self.view.0.lock() {
            if history.lines.len() >= LINES {
                history.lines.pop_front();
            }
            history.lines.push_back(line);
            history.export = None;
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
        if schema::field(area, event).is_none() {
            debug_assert!(false, "unregistered diagnostic identifier");
            return;
        }
        tracing::info!(area, event, %value);
        let now = time::OffsetDateTime::now_utc();
        let line = format!(
            "{}T{:02}:{:02}:{:02}.{:03}Z  {area}  {event}  {value}\n",
            now.date(),
            now.hour(),
            now.minute(),
            now.second(),
            now.millisecond()
        );
        self.output.borrow_mut().append(&self.file, line.as_bytes());
        self.remember(line);
    }
}

impl LogView {
    pub fn snapshot(&self) -> Arc<DiagnosticLog> {
        let mut history = self.0.lock().unwrap_or_else(|err| err.into_inner());
        if let Some(cached) = &history.export {
            return cached.clone();
        }
        let mut text = format!(
            "Unnamed Music {} • {} {}\nUTC  component  event  value\n",
            crate::version(),
            std::env::consts::OS,
            std::env::consts::ARCH
        );
        text.reserve(history.lines.iter().map(String::len).sum());
        for line in &history.lines {
            text.push_str(line);
        }
        let export = Arc::new(DiagnosticLog::new(text));
        history.export = Some(export.clone());
        export
    }
}

#[cfg(test)]
mod tests;
