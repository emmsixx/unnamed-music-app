//! Repeated container probes are often small reads at opposite ends of
//! a file. Keep only the bytes the decoder actually read, reserving their
//! space out of the same 2 MiB limit as sequential read-ahead.

const PAGE: usize = 8 * 1024;
const PAGES: usize = 48;
const HEAD: u64 = 32 * 1024;
pub(super) const TAIL: u64 = 128 * 1024;
const SEARCH: u64 = 16 * 1024;

#[derive(Clone, Copy, Default)]
pub(super) struct Reservation {
    pub(super) bytes: usize,
    pub(super) end: u64,
    tail: u64,
}

struct Page {
    offset: u64,
    data: Vec<u8>,
}

impl Page {
    fn end(&self) -> u64 {
        self.offset + self.data.len() as u64
    }

    fn contains(&self, position: u64) -> bool {
        (self.offset..self.end()).contains(&position)
    }
}

#[derive(Default)]
pub(super) struct Probes {
    // Most recently used page first. A page may start at an unaligned
    // offset, e.g. the exact Ogg page requested by a binary search.
    pages: Vec<Page>,
    max_pages: usize,
    ogg: bool,
}

impl Probes {
    pub(super) fn new(ogg: bool) -> Self {
        Self {
            ogg,
            ..Self::default()
        }
    }

    // Leave as much read-ahead as possible for playback during a timeout.
    // The initial GET needs only a header. Grow the reservation when the
    // decoder actually starts a different range, retaining any existing pages.
    pub(super) fn reserve(&mut self, total: u64, start: u64) -> Reservation {
        let tail = total.saturating_sub(TAIL);
        // An Ogg bisection reads through the next complete page after
        // an arbitrary byte. Several small fragments frequently miss the
        // end of that page and cause a new GET at every bisection step.
        let search = if self.ogg { 64 * 1024 } else { SEARCH };
        let end = if start.saturating_add(search) >= tail {
            total
        } else if start < HEAD {
            HEAD.max(search)
        } else {
            start + search
        };
        let additional = (end.saturating_sub(start) as usize).div_ceil(PAGE);
        self.max_pages = PAGES.min(self.pages.len() + additional);
        Reservation {
            bytes: self.max_pages * PAGE,
            end,
            tail,
        }
    }

    pub(super) fn read(&mut self, offset: u64, out: &mut [u8]) -> Option<usize> {
        let i = self.pages.iter().position(|p| p.contains(offset))?;
        self.pages[..=i].rotate_right(1);
        let page = &self.pages[0];
        let src = &page.data[(offset - page.offset) as usize..];
        let n = out.len().min(src.len());
        out[..n].copy_from_slice(&src[..n]);
        Some(n)
    }

    pub(super) fn remember(&mut self, plan: &Reservation, mut at: u64, mut data: &[u8]) {
        while !data.is_empty() && at < plan.end {
            let mut n = data.len().min((plan.end - at) as usize);
            if let Some(page) = self.pages.iter().find(|p| p.contains(at)) {
                n = n.min((page.end() - at) as usize);
            } else {
                let i = self
                    .pages
                    .iter()
                    .position(|p| p.end() == at && p.data.len() < PAGE);
                if let Some(i) = i {
                    self.pages[..=i].rotate_right(1);
                } else {
                    let mut data = if self.pages.len() == self.max_pages {
                        // Prefer to retain the container header and trailer.
                        let i = self
                            .pages
                            .iter()
                            .rposition(|p| (HEAD..plan.tail).contains(&p.offset))
                            .unwrap_or(self.max_pages - 1);
                        self.pages.remove(i).data
                    } else {
                        Vec::with_capacity(PAGE)
                    };
                    data.clear();
                    self.pages.insert(0, Page { offset: at, data });
                }
                let page = &mut self.pages[0];
                n = n.min(PAGE - page.data.len());
                page.data.extend_from_slice(&data[..n]);
            }
            at += n as u64;
            data = &data[n..];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(offset: u64, count: usize) -> Vec<u8> {
        (offset..offset + count as u64)
            .map(|i| (i % 241) as u8)
            .collect()
    }

    fn verify(pages: &mut Probes, mut start: u64, mut bytes: usize) {
        let mut out = [0; 4555];
        while bytes > 0 {
            let n = pages.read(start, &mut out).unwrap();
            assert!(n > 0);
            assert_eq!(&out[..n], data(start, n));
            start += n as u64;
            bytes = bytes.saturating_sub(n);
        }
    }

    #[test]
    fn unaligned_fragments_never_fill_a_gap_or_exceed_the_reserved_capacity() {
        let total = 20 * 1024 * 1024;
        let mut pages = Probes::default();
        for (at, bytes) in [
            (0, 303),
            (303, 536),
            (840, 31_600),
            (total - TAIL, TAIL as usize),
        ] {
            let plan = pages.reserve(total, at);
            pages.remember(&plan, at, &data(at, bytes));
        }
        assert_eq!(pages.read(839, &mut [0]), None);
        verify(&mut pages, 0, 839);
        verify(&mut pages, 840, 31_600);
        for n in 1..120 {
            let at = n * 112_131;
            let plan = pages.reserve(total, at);
            pages.remember(&plan, at, &data(at, 22_000));
            verify(&mut pages, at, SEARCH as usize);
            assert_eq!(pages.read(at + SEARCH, &mut [0]), None);
        }
        assert!(pages.pages.iter().map(|p| p.data.capacity()).sum::<usize>() <= PAGE * PAGES);
        verify(&mut pages, 0, 839);
        verify(&mut pages, total - TAIL, TAIL as usize);
    }

    #[test]
    fn a_long_sequential_body_does_not_keep_copying_into_the_probe_cache() {
        let total = 10 * 1024 * 1024;
        let mut pages = Probes::default();
        let plan = pages.reserve(total, 0);
        assert_eq!(plan.bytes, HEAD as usize);
        for i in (0..2 * 1024 * 1024).step_by(4096) {
            pages.remember(&plan, i, &data(i, 4096));
        }
        verify(&mut pages, 0, HEAD as usize);
        assert_eq!(pages.pages.len(), HEAD as usize / PAGE);
        assert_eq!(pages.read(HEAD, &mut [0]), None);
        let jump = pages.reserve(total, 1_234_567);
        assert_eq!(jump.bytes, (HEAD + SEARCH) as usize);
        // The jump wasn't read. That spare capacity goes back to read-ahead.
        let trailer = pages.reserve(total, total - TAIL);
        assert_eq!(trailer.bytes, (HEAD + TAIL) as usize);
        pages.remember(&trailer, total - TAIL, &data(total - TAIL, TAIL as usize));
        let jump = pages.reserve(total, 1_234_567);
        assert_eq!(jump.bytes, (HEAD + TAIL + SEARCH) as usize);
    }
}
