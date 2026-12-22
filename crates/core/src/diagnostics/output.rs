use super::LIMIT;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::Path,
};

#[derive(Default)]
pub(super) struct LogFile {
    active: Option<File>,
    length: u64,
}

impl LogFile {
    pub fn append(&mut self, path: &Path, line: &[u8]) {
        // A transient failure (e.g. storage temporarily unavailable)
        // should permit another attempt on the next diagnostic event.
        if self.write(path, line).is_err() {
            self.active = None;
        }
    }

    fn write(&mut self, path: &Path, line: &[u8]) -> io::Result<()> {
        if self.active.is_none() {
            let mut file = OpenOptions::new()
                .read(true)
                .append(true)
                .create(true)
                .open(path)?;
            self.length = file.metadata()?.len();
            if self.length > 0 && self.length < LIMIT {
                // Isolate the next launch from an interrupted last entry.
                file.seek(SeekFrom::End(-1))?;
                let mut last = [0];
                file.read_exact(&mut last)?;
                if last[0] != b'\n' {
                    file.write_all(b"\n")?;
                    self.length += 1;
                }
            }
            self.active = Some(file);
        }
        if self.length.saturating_add(line.len() as u64) > LIMIT {
            self.active = None;
            fs::rename(path, path.with_extension("previous"))?;
            self.active = Some(OpenOptions::new().append(true).create(true).open(path)?);
            self.length = 0;
        }
        self.active.as_mut().unwrap().write_all(line)?;
        self.length += line.len() as u64;
        Ok(())
    }
}
