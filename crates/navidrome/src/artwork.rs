use crate::{Error, Navidrome, http};
use imagesize::ImageType;
use std::io::{BufRead, Cursor, Seek, SeekFrom};

pub const COVER_SIZE: u32 = 420;
pub const MAX_COVER_BYTES: usize = 4 * 1024 * 1024;
// Allow servers that don't resize to 420 px, but bound how much work a
// single thumbnail can ask of either native image decoder.
pub const MAX_COVER_EDGE: usize = 4096;

/// Cheap preflight for both server responses and files from older installs.
/// Check dimensions and container boundaries without decoding on the worker.
pub fn valid_cover(mut reader: impl BufRead + Seek, len: u64) -> bool {
    if !(30..=MAX_COVER_BYTES as u64).contains(&len) {
        return false;
    }
    let mut header = [0; 24];
    if reader.read_exact(&mut header).is_err() {
        return false;
    }
    let format = if header.starts_with(b"\xff\xd8\xff") {
        ImageType::Jpeg
    } else if header.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") {
        ImageType::Png
    } else if header.starts_with(b"RIFF") && &header[8..15] == b"WEBPVP8" {
        let declared = u32::from_le_bytes(header[4..8].try_into().unwrap());
        if u64::from(declared) + 8 != len || (header[15] == b'X' && header[20] & 2 != 0) {
            return false;
        }
        ImageType::Webp
    } else {
        return false;
    };
    // imagesize expects the reader immediately after the 12-byte signature.
    if reader.seek(SeekFrom::Start(12)).is_err()
        || !format.reader_size(&mut reader).is_ok_and(|size| {
            (1..=MAX_COVER_EDGE).contains(&size.width)
                && (1..=MAX_COVER_EDGE).contains(&size.height)
        })
    {
        return false;
    }
    if format == ImageType::Webp {
        return true;
    }
    let mut end = [0; 12];
    if reader.seek(SeekFrom::End(-12)).is_err() || reader.read_exact(&mut end).is_err() {
        return false;
    }
    if format == ImageType::Png {
        end == *b"\0\0\0\0IEND\xaeB\x60\x82"
    } else {
        end.windows(2).any(|marker| marker == b"\xff\xd9")
    }
}

impl Navidrome {
    pub async fn cover(&self, id: &str) -> Result<Vec<u8>, Error> {
        let request = self.request(
            "getCoverArt",
            &[("id", id), ("size", &COVER_SIZE.to_string())],
            false,
        )?;
        let data = http::bytes(request, MAX_COVER_BYTES).await?;
        if valid_cover(Cursor::new(&data), data.len() as u64) {
            Ok(data)
        } else {
            Err(Error::Response)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, ImageFormat};

    fn encode(width: u32, height: u32, format: ImageFormat) -> Vec<u8> {
        let mut bytes = Cursor::new(Vec::new());
        DynamicImage::new_rgb8(width, height)
            .write_to(&mut bytes, format)
            .unwrap();
        bytes.into_inner()
    }

    fn valid(bytes: &[u8]) -> bool {
        valid_cover(Cursor::new(bytes), bytes.len() as u64)
    }

    #[test]
    fn accepts_real_still_formats_and_rejects_truncation_and_large_edges() {
        for format in [ImageFormat::Jpeg, ImageFormat::Png, ImageFormat::WebP] {
            let cover = encode(17, 13, format);
            assert!(valid(&cover), "{format:?}");
            assert!(!valid(&cover[..cover.len() - 5]), "{format:?}");
            assert!(!valid_cover(
                Cursor::new(&cover),
                MAX_COVER_BYTES as u64 + 1
            ));
            let max = MAX_COVER_EDGE as u32;
            assert!(valid(&encode(max, 2, format)));
            assert!(!valid(&encode(max + 1, 2, format)));
            assert!(!valid(&encode(2, max + 1, format)));
        }
    }

    #[test]
    fn rejects_animated_webp_and_unsupported_bodies() {
        let mut container = *b"RIFF\x16\0\0\0WEBPVP8X\x0a\0\0\0\x02\0\0\0\0\0\0\0\0\0";
        assert!(!valid(&container));
        container[20] = 0;
        container[4] += 1;
        assert!(!valid(&container));
        assert!(!valid(b"<html>This proxy returned a login page.</html>"));
        let mut blank = encode(16, 8, ImageFormat::Png);
        blank[16..20].fill(0);
        assert!(!valid(&blank));
    }
}
