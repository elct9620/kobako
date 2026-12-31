//! The pages of one file, as an inode's `i_pages` holds only those something was
//! written to. The rest are holes, which read as zeros.

use std::collections::TryReserveError;
use std::ops::Range;

/// The bytes one page spans.
pub(super) const PAGE_SIZE: u64 = 4096;

/// Each page held spans all the file does of it, so only the file's last page is
/// ever short, as FFS keeps a fragment only at a file's end. A page costs its
/// entry here beside its bytes, so a short one anywhere else would let a file
/// hold far more than it counts.
#[derive(Default)]
pub(super) struct Pages {
    size: u64,
    /// Sorted by index, in a `Vec` since a `BTreeMap` aborts the process where it
    /// cannot allocate.
    pages: Vec<Page>,
}

struct Page {
    index: u64,
    bytes: Vec<u8>,
}

impl Page {
    /// The page at `index`, `len` bytes long, holding what `buf` written from
    /// `start` leaves in it and zeros around that.
    fn new(index: u64, len: usize, start: u64, buf: &[u8]) -> Result<Self, TryReserveError> {
        let (at, written) = overlap(index, start, buf);
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(len)?;
        bytes.resize(at, 0);
        bytes.extend_from_slice(written);
        bytes.resize(len, 0);
        Ok(Self { index, bytes })
    }

    fn write(&mut self, start: u64, buf: &[u8]) {
        let (at, written) = overlap(self.index, start, buf);
        self.bytes[at..at + written.len()].copy_from_slice(written);
    }
}

impl From<Vec<u8>> for Pages {
    fn from(bytes: Vec<u8>) -> Self {
        let pages = (0..)
            .zip(bytes.chunks(to_len(PAGE_SIZE)))
            .map(|(index, bytes)| Page {
                index,
                bytes: bytes.to_vec(),
            })
            .collect();
        Self {
            size: bytes.len() as u64,
            pages,
        }
    }
}

impl Pages {
    pub(super) fn size(&self) -> u64 {
        self.size
    }

    /// The bytes its pages hold, a hole's left out.
    pub(super) fn held_bytes(&self) -> usize {
        self.pages.last().map_or(0, |last| {
            (self.pages.len() - 1) * to_len(PAGE_SIZE) + last.bytes.len()
        })
    }

    /// The memory its pages take, which a count of their bytes cannot tell.
    #[cfg(test)]
    pub(super) fn allocated(&self) -> usize {
        self.pages.iter().map(|page| page.bytes.capacity()).sum()
    }

    /// The bytes a write over `range` makes its pages hold beyond what they do: each
    /// page the write needs, and the rest of a short last page the file outgrows. For a
    /// file only growing to a size, `range` is empty and stands there.
    pub(super) fn growth(&self, range: &Range<u64>) -> usize {
        let size = self.size.max(range.end);
        let last = self.pages.last().map_or(0, |last| {
            page_len(last.index, size).saturating_sub(last.bytes.len())
        });
        self.missing(range)
            .map(|index| page_len(index, size))
            .fold(last, usize::saturating_add)
    }

    /// Write `buf` from `start`, or change nothing where the pages it needs cannot
    /// be allocated.
    pub(super) fn write(&mut self, start: u64, buf: &[u8]) -> Result<(), TryReserveError> {
        let range = start..start + buf.len() as u64;
        let size = self.size.max(range.end);
        let mut made = Vec::new();
        for index in self.missing(&range) {
            made.try_reserve(1)?;
            made.push(Page::new(index, page_len(index, size), start, buf)?);
        }
        self.pages.try_reserve(made.len())?;
        self.grow(size)?;
        let Range { start: from, end } = self.positions_in(&range);
        for page in &mut self.pages[from..end] {
            page.write(start, buf);
        }
        let count = made.len();
        self.pages.extend(made);
        self.pages[end..].rotate_right(count);
        self.pages[from..end + count].sort_unstable_by_key(|page| page.index);
        Ok(())
    }

    /// Grow the file to `size`, filling out a short last page it outgrows, or change
    /// nothing where that cannot be allocated.
    pub(super) fn grow(&mut self, size: u64) -> Result<(), TryReserveError> {
        if let Some(last) = self.pages.last_mut() {
            let len = page_len(last.index, size);
            last.bytes
                .try_reserve_exact(len.saturating_sub(last.bytes.len()))?;
            last.bytes.resize(len, 0);
        }
        self.size = size;
        Ok(())
    }

    /// Cut the file to `size`, letting go of what lay past it, so growing it again
    /// reads zeros there.
    pub(super) fn truncate(&mut self, size: u64) {
        let page_count = self.positions_in(&(0..size)).end;
        self.pages.truncate(page_count);
        self.pages.shrink_to_fit();
        if let Some(last) = self.pages.last_mut() {
            last.bytes.truncate(page_len(last.index, size));
            last.bytes.shrink_to_fit();
        }
        self.size = size;
    }

    /// Fill `buf` with what the file holds from `pos`, answering how much there was.
    pub(super) fn read(&self, pos: u64, buf: &mut [u8]) -> usize {
        let left = usize::try_from(self.size.saturating_sub(pos)).unwrap_or(usize::MAX);
        let count = buf.len().min(left);
        let range = pos..pos + count as u64;
        let mut pages = self.pages[self.positions_in(&range)].iter().peekable();
        let mut rest = &mut buf[..count];
        for index in indices(&range) {
            let at = to_len(pos.saturating_sub(index * PAGE_SIZE));
            let len = rest.len().min(to_len(PAGE_SIZE) - at);
            let (part, after) = rest.split_at_mut(len);
            match pages.next_if(|page| page.index == index) {
                Some(page) => part.copy_from_slice(&page.bytes[at..at + len]),
                None => part.fill(0),
            }
            rest = after;
        }
        count
    }

    /// The first byte at or past `pos` that lies in a page, as
    /// `mapping_seek_hole_data` finds it.
    pub(super) fn seek_data(&self, pos: u64) -> Option<u64> {
        let next = self
            .pages
            .partition_point(|page| page.index < pos / PAGE_SIZE);
        self.pages
            .get(next)
            .map(|page| pos.max(page.index * PAGE_SIZE))
            .filter(|data| *data < self.size)
    }

    /// Where the pages `range` touches stand among those held.
    fn positions_in(&self, range: &Range<u64>) -> Range<usize> {
        let touched = indices(range);
        let at = |bound| self.pages.partition_point(|page| page.index < bound);
        at(touched.start)..at(touched.end)
    }

    /// The pages `range` touches that are holes.
    fn missing(&self, range: &Range<u64>) -> impl Iterator<Item = u64> {
        let mut pages = self.pages[self.positions_in(range)].iter().peekable();
        indices(range).filter(move |index| pages.next_if(|page| page.index == *index).is_none())
    }
}

/// The pages `range` touches, none where it is empty.
fn indices(range: &Range<u64>) -> Range<u64> {
    let first = range.start / PAGE_SIZE;
    if range.is_empty() {
        first..first
    } else {
        first..range.end.div_ceil(PAGE_SIZE)
    }
}

/// What a file of `size` bytes spans of the page at `index`.
fn page_len(index: u64, size: u64) -> usize {
    to_len(size.saturating_sub(index * PAGE_SIZE).min(PAGE_SIZE))
}

/// Where in the page at `index` the bytes of `buf` written from `start` begin, and
/// those that land in it.
fn overlap(index: u64, start: u64, buf: &[u8]) -> (usize, &[u8]) {
    let page = index * PAGE_SIZE;
    let at = to_len(start.saturating_sub(page).min(PAGE_SIZE));
    let from = usize::try_from(page.saturating_sub(start))
        .unwrap_or(usize::MAX)
        .min(buf.len());
    let len = (buf.len() - from).min(to_len(PAGE_SIZE) - at);
    (at, &buf[from..from + len])
}

/// A length within one page.
fn to_len(within: u64) -> usize {
    usize::try_from(within).expect("a length within a page")
}
