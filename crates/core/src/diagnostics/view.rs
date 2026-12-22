use super::schema;
use std::sync::OnceLock;

/// One immutable export, with a human-readable index built only when
/// requested. A search or a change of row order never modifies the file.
pub struct DiagnosticLog {
    raw: String,
    rows: OnceLock<Vec<DiagnosticEvent>>,
}

pub struct DiagnosticEvent {
    pub utc: String,
    pub service: &'static str,
    pub title: &'static str,
    pub value: String,
    search: String,
}

impl DiagnosticEvent {
    fn parse(line: &str) -> Option<Self> {
        let mut fields = line.splitn(4, "  ");
        let utc = fields.next()?.trim_end_matches('Z').replacen('T', " ", 1);
        let area = fields.next()?;
        let key = fields.next()?;
        let service = schema::service(area)?;
        let (title, unit) = schema::field(area, key)?;
        let value = unit.format(fields.next()?);
        let mut search = format!("{line}\n{utc} {service} {title} {value}");
        search.make_ascii_lowercase();
        Some(Self {
            utc,
            service,
            title,
            value,
            search,
        })
    }
}

impl DiagnosticLog {
    pub(super) fn new(raw: String) -> Self {
        Self {
            raw,
            rows: OnceLock::new(),
        }
    }

    pub fn raw(&self) -> &str {
        &self.raw
    }

    fn rows(&self) -> &[DiagnosticEvent] {
        self.rows.get_or_init(|| {
            let mut lines = self.raw.lines();
            let _ = lines.nth(1);
            lines.rev().filter_map(DiagnosticEvent::parse).collect()
        })
    }

    /// Newest first. Search the original fields as well as the labels
    /// and units so an event copied from a support message still matches.
    pub fn matching(&self, filter: &str) -> Vec<u32> {
        let needle = filter.trim().to_ascii_lowercase();
        self.rows()
            .iter()
            .enumerate()
            .filter(|(_, e)| needle.is_empty() || e.search.contains(&needle))
            .map(|(i, _)| i as u32)
            .collect()
    }

    pub fn at(&self, index: u32) -> Option<&DiagnosticEvent> {
        self.rows().get(index as usize)
    }
}
