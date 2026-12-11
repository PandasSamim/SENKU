//! 4 KiB slotted page format.
//!
//! ```text
//! +--------------------------------------------------------------+
//! | 32 B header | slot 0 | slot 1 | ... |  free  | tuple bytes... |
//! +--------------------------------------------------------------+
//! ```
//!
//! Slot directory entries grow upward from the header, tuple payloads grow
//! downward from the end of the page.  Records can be fixed- or variable-length
//! and large records can be split ("spanned") across several pages by the heap
//! file layer.

use crate::error::{Result, SenkuError};
use serde::{Deserialize, Serialize};

/// Physical page size in bytes.
pub const PAGE_SIZE: usize = 4096;
/// Page header size in bytes.
pub const HEADER_SIZE: usize = 32;
/// Slot directory entry size in bytes.
pub const SLOT_SIZE: usize = 8;

const MAGIC: u16 = 0x4B53; // "SK"
const VERSION: u8 = 1;
const CHECKSUM_OFF: usize = 28;

/// Slot flag: slot has been deleted but its space is not yet reclaimed.
pub const FLAG_DELETED: u16 = 0x0001;
/// Slot flag: first fragment of a spanned record.
pub const FLAG_SPANNED_FIRST: u16 = 0x0002;
/// Slot flag: continuation fragment of a spanned record.
pub const FLAG_SPANNED_CONT: u16 = 0x0004;

/// Kind of page stored in the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PageType {
    Meta = 0,
    Data = 1,
    Index = 2,
    Catalog = 3,
    Overflow = 4,
}

impl PageType {
    pub fn from_u8(v: u8) -> Result<Self> {
        match v {
            0 => Ok(PageType::Meta),
            1 => Ok(PageType::Data),
            2 => Ok(PageType::Index),
            3 => Ok(PageType::Catalog),
            4 => Ok(PageType::Overflow),
            other => Err(SenkuError::Corrupt(format!("unknown page type {other}"))),
        }
    }

    pub fn as_u8(self) -> u8 {
        self as u8
    }

    pub fn label(self) -> &'static str {
        match self {
            PageType::Meta => "meta",
            PageType::Data => "data",
            PageType::Index => "index",
            PageType::Catalog => "catalog",
            PageType::Overflow => "overflow",
        }
    }
}

#[inline]
fn rd16(buf: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([buf[off], buf[off + 1]])
}

#[inline]
fn rd32(buf: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

#[inline]
fn wr16(buf: &mut [u8], off: usize, v: u16) {
    buf[off..off + 2].copy_from_slice(&v.to_le_bytes());
}

#[inline]
fn wr32(buf: &mut [u8], off: usize, v: u32) {
    buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

/// One slot directory entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub offset: u16,
    pub length: u16,
    pub flags: u16,
}

impl Slot {
    pub fn is_deleted(&self) -> bool {
        self.flags & FLAG_DELETED != 0
    }

    pub fn is_spanned(&self) -> bool {
        self.flags & (FLAG_SPANNED_FIRST | FLAG_SPANNED_CONT) != 0
    }
}

/// An immutable description of one slot, used by inspection/GUI surfaces.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SlotInspection {
    pub slot_id: u16,
    pub offset: u16,
    pub length: u16,
    pub flags: u16,
    pub deleted: bool,
    pub spanned: bool,
    pub spanned_first: bool,
    pub preview: String,
}

/// An immutable description of a page layout.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PageInspection {
    pub page_id: u32,
    pub page_type: String,
    pub lsn: u64,
    pub next_page: u32,
    pub slot_count: u16,
    pub live_records: u16,
    pub free_space: usize,
    pub free_start: u16,
    pub free_end: u16,
    pub used_bytes: usize,
    pub fragmentation_bytes: usize,
    pub slots: Vec<SlotInspection>,
}

/// A 4 KiB slotted page.
#[derive(Clone)]
pub struct Page {
    data: [u8; PAGE_SIZE],
}

impl Page {
    /// Create an empty page.
    pub fn new(page_id: u32, page_type: PageType) -> Self {
        let mut data = [0u8; PAGE_SIZE];
        wr16(&mut data, 0, MAGIC);
        data[2] = VERSION;
        data[3] = page_type.as_u8();
        wr32(&mut data, 4, page_id);
        wr16(&mut data, 18, HEADER_SIZE as u16);
        wr16(&mut data, 20, PAGE_SIZE as u16);
        let mut p = Page { data };
        p.refresh_checksum();
        p
    }

    /// Parse and verify a page image.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() != PAGE_SIZE {
            return Err(SenkuError::Corrupt(format!(
                "page must be {PAGE_SIZE} bytes, got {}",
                bytes.len()
            )));
        }
        let mut data = [0u8; PAGE_SIZE];
        data.copy_from_slice(bytes);
        if rd16(&data, 0) != MAGIC {
            return Err(SenkuError::Corrupt("bad page magic".into()));
        }
        if data[2] != VERSION {
            return Err(SenkuError::Corrupt(format!(
                "unsupported page version {}",
                data[2]
            )));
        }
        let stored = rd32(&data, CHECKSUM_OFF);
        let mut probe = data;
        wr32(&mut probe, CHECKSUM_OFF, 0);
        if crc32fast::hash(&probe) != stored {
            return Err(SenkuError::Corrupt("page checksum mismatch".into()));
        }
        Ok(Page { data })
    }

    fn refresh_checksum(&mut self) {
        wr32(&mut self.data, CHECKSUM_OFF, 0);
        let crc = crc32fast::hash(&self.data);
        wr32(&mut self.data, CHECKSUM_OFF, crc);
    }

    /// Serialize the page, recomputing its checksum.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = self.data;
        wr32(&mut out, CHECKSUM_OFF, 0);
        let crc = crc32fast::hash(&out);
        wr32(&mut out, CHECKSUM_OFF, crc);
        out.to_vec()
    }

    pub fn page_id(&self) -> u32 {
        rd32(&self.data, 4)
    }

    pub fn page_type(&self) -> Result<PageType> {
        PageType::from_u8(self.data[3])
    }

    pub fn lsn(&self) -> u64 {
        u64::from_le_bytes(self.data[8..16].try_into().unwrap())
    }

    pub fn set_lsn(&mut self, lsn: u64) {
        self.data[8..16].copy_from_slice(&lsn.to_le_bytes());
        self.refresh_checksum();
    }

    pub fn slot_count(&self) -> u16 {
        rd16(&self.data, 16)
    }

    fn set_slot_count(&mut self, v: u16) {
        wr16(&mut self.data, 16, v);
    }

    fn free_start(&self) -> u16 {
        rd16(&self.data, 18)
    }

    fn set_free_start(&mut self, v: u16) {
        wr16(&mut self.data, 18, v);
    }

    fn free_end(&self) -> u16 {
        rd16(&self.data, 20)
    }

    fn set_free_end(&mut self, v: u16) {
        wr16(&mut self.data, 20, v);
    }

    /// Chained next page for data/index files (0 = end of chain).
    pub fn next_page(&self) -> u32 {
        rd32(&self.data, 24)
    }

    pub fn set_next_page(&mut self, v: u32) {
        wr32(&mut self.data, 24, v);
        self.refresh_checksum();
    }

    /// Raw payload region (used for the meta page).
    pub fn payload(&self) -> &[u8] {
        &self.data[HEADER_SIZE..]
    }

    /// Mutable payload region (used for the meta page).
    pub fn payload_mut(&mut self) -> &mut [u8] {
        &mut self.data[HEADER_SIZE..]
    }

    /// Free bytes available for slot data.
    pub fn free_space(&self) -> usize {
        (self.free_end() as usize).saturating_sub(self.free_start() as usize)
    }

    pub fn free_bounds(&self) -> (u16, u16) {
        (self.free_start(), self.free_end())
    }

    fn slot(&self, slot_id: u16) -> Slot {
        let off = HEADER_SIZE + slot_id as usize * SLOT_SIZE;
        Slot {
            offset: rd16(&self.data, off),
            length: rd16(&self.data, off + 2),
            flags: rd16(&self.data, off + 4),
        }
    }

    fn set_slot(&mut self, slot_id: u16, s: Slot) {
        let off = HEADER_SIZE + slot_id as usize * SLOT_SIZE;
        wr16(&mut self.data, off, s.offset);
        wr16(&mut self.data, off + 2, s.length);
        wr16(&mut self.data, off + 4, s.flags);
        wr16(&mut self.data, off + 6, 0);
        self.refresh_checksum();
    }

    pub fn is_deleted(&self, slot_id: u16) -> bool {
        slot_id >= self.slot_count() || self.slot(slot_id).is_deleted()
    }

    /// True when a slot exists and is live.
    pub fn is_live(&self, slot_id: u16) -> bool {
        !self.is_deleted(slot_id)
    }

    /// Read a record fragment.
    pub fn read_slot(&self, slot_id: u16) -> Option<Vec<u8>> {
        if self.is_deleted(slot_id) {
            return None;
        }
        let s = self.slot(slot_id);
        let start = s.offset as usize;
        let end = start.checked_add(s.length as usize)?;
        if start < HEADER_SIZE || end > PAGE_SIZE {
            return None;
        }
        Some(self.data[start..end].to_vec())
    }

    /// Read a fragment together with its flags.
    pub fn read_slot_with_flags(&self, slot_id: u16) -> Option<(Vec<u8>, u16)> {
        if self.is_deleted(slot_id) {
            return None;
        }
        Some((self.read_slot(slot_id)?, self.slot(slot_id).flags))
    }

    /// Bytes physically consumed by live and dead tuple data.
    pub fn used_bytes(&self) -> usize {
        PAGE_SIZE.saturating_sub(self.free_end() as usize)
    }

    /// Bytes belonging to deleted slots (reclaimable by compaction).
    pub fn fragmentation_bytes(&self) -> usize {
        let mut dead = 0usize;
        for i in 0..self.slot_count() {
            let s = self.slot(i);
            if s.is_deleted() {
                dead += s.length as usize;
            }
        }
        dead
    }

    fn has_deleted_slot(&self) -> bool {
        (0..self.slot_count()).any(|i| self.slot(i).is_deleted())
    }

    fn can_fit(&self, len: usize) -> bool {
        let slot_cost = if self.has_deleted_slot() {
            0
        } else {
            SLOT_SIZE
        };
        self.free_space() >= len + slot_cost && len + slot_cost <= PAGE_SIZE - HEADER_SIZE
    }

    /// Compact the tuple area, coalescing all free space.
    pub fn compact(&mut self) {
        let mut live: Vec<(u16, Slot, Vec<u8>)> = Vec::new();
        for i in 0..self.slot_count() {
            let s = self.slot(i);
            if !s.is_deleted() && s.length > 0 {
                if let Some(bytes) = self.read_slot(i) {
                    live.push((i, s, bytes));
                }
            }
        }
        let mut cursor = PAGE_SIZE;
        let mut new_offsets = Vec::with_capacity(live.len());
        for (_, _, bytes) in &live {
            cursor -= bytes.len();
            self.data[cursor..cursor + bytes.len()].copy_from_slice(bytes);
            new_offsets.push(cursor as u16);
        }
        for (idx, (slot_id, old, _)) in live.iter().enumerate() {
            self.set_slot(
                *slot_id,
                Slot {
                    offset: new_offsets[idx],
                    length: old.length,
                    flags: old.flags,
                },
            );
        }
        // Deleted slots become empty markers with no accounted bytes.
        for i in 0..self.slot_count() {
            let s = self.slot(i);
            if s.is_deleted() {
                self.set_slot(
                    i,
                    Slot {
                        offset: 0,
                        length: 0,
                        flags: s.flags,
                    },
                );
            }
        }
        self.set_free_end(cursor as u16);
        self.refresh_checksum();
    }

    fn alloc_slot(&mut self) -> u16 {
        for i in 0..self.slot_count() {
            if self.slot(i).is_deleted() {
                return i;
            }
        }
        let id = self.slot_count();
        self.set_slot_count(id + 1);
        self.set_free_start(HEADER_SIZE as u16 + (id + 1) * SLOT_SIZE as u16);
        id
    }

    /// Insert a record (or fragment). Returns the slot id, or `None` when the
    /// page is full even after compaction.
    pub fn insert(&mut self, bytes: &[u8], flags: u16) -> Option<u16> {
        if bytes.len() > PAGE_SIZE - HEADER_SIZE || bytes.len() > u16::MAX as usize {
            return None;
        }
        if !self.can_fit(bytes.len()) {
            self.compact();
        }
        if !self.can_fit(bytes.len()) {
            return None;
        }
        let slot_id = self.alloc_slot();
        let new_end = self.free_end() as usize - bytes.len();
        self.data[new_end..new_end + bytes.len()].copy_from_slice(bytes);
        self.set_free_end(new_end as u16);
        self.set_slot(
            slot_id,
            Slot {
                offset: new_end as u16,
                length: bytes.len() as u16,
                flags: flags & !FLAG_DELETED,
            },
        );
        self.refresh_checksum();
        Some(slot_id)
    }

    /// Overwrite a fragment when the new payload fits in the old space.
    /// Returns `false` when it does not fit (caller must delete + insert).
    pub fn replace_in_place(&mut self, slot_id: u16, bytes: &[u8], flags: u16) -> bool {
        if self.is_deleted(slot_id) {
            return false;
        }
        let s = self.slot(slot_id);
        if bytes.len() > s.length as usize {
            return false;
        }
        let start = s.offset as usize;
        self.data[start..start + bytes.len()].copy_from_slice(bytes);
        self.set_slot(
            slot_id,
            Slot {
                offset: s.offset,
                length: bytes.len() as u16,
                flags,
            },
        );
        self.refresh_checksum();
        true
    }

    /// Mark a slot deleted.
    pub fn delete(&mut self, slot_id: u16) -> bool {
        if self.is_deleted(slot_id) {
            return false;
        }
        let mut s = self.slot(slot_id);
        s.flags |= FLAG_DELETED;
        self.set_slot(slot_id, s);
        true
    }

    /// Immutable layout dump for inspection surfaces.
    pub fn inspect(&self) -> PageInspection {
        let mut slots = Vec::with_capacity(self.slot_count() as usize);
        let mut live = 0u16;
        for i in 0..self.slot_count() {
            let s = self.slot(i);
            if !s.is_deleted() {
                live += 1;
            }
            let preview = self
                .read_slot(i)
                .map(|b| preview_bytes(&b, 48))
                .unwrap_or_default();
            slots.push(SlotInspection {
                slot_id: i,
                offset: s.offset,
                length: s.length,
                flags: s.flags,
                deleted: s.is_deleted(),
                spanned: s.is_spanned(),
                spanned_first: s.flags & FLAG_SPANNED_FIRST != 0,
                preview,
            });
        }
        PageInspection {
            page_id: self.page_id(),
            page_type: self
                .page_type()
                .map(|t| t.label().to_string())
                .unwrap_or_else(|_| "unknown".into()),
            lsn: self.lsn(),
            next_page: self.next_page(),
            slot_count: self.slot_count(),
            live_records: live,
            free_space: self.free_space(),
            free_start: self.free_start(),
            free_end: self.free_end(),
            used_bytes: self.used_bytes(),
            fragmentation_bytes: self.fragmentation_bytes(),
            slots,
        }
    }
}

/// Render up to `max` bytes as a printable preview string.
pub fn preview_bytes(bytes: &[u8], max: usize) -> String {
    bytes
        .iter()
        .take(max)
        .map(|b| {
            if b.is_ascii_graphic() || *b == b' ' {
                *b as char
            } else {
                '.'
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_roundtrip_and_checksum() {
        let mut p = Page::new(7, PageType::Data);
        assert_eq!(p.insert(b"hello", 0), Some(0));
        let bytes = p.to_bytes();
        let parsed = Page::from_bytes(&bytes).unwrap();
        assert_eq!(parsed.page_id(), 7);
        assert_eq!(parsed.read_slot(0).unwrap(), b"hello");
        let mut corrupt = bytes.clone();
        corrupt[100] ^= 0xFF;
        assert!(Page::from_bytes(&corrupt).is_err());
    }

    #[test]
    fn variable_records_and_slot_reuse() {
        let mut p = Page::new(1, PageType::Data);
        let a = p.insert(b"aaaa", 0).unwrap();
        let b = p.insert(b"bbbbbbbb", 0).unwrap();
        assert_eq!((a, b), (0, 1));
        assert!(p.delete(a));
        assert!(p.is_deleted(a));
        let c = p.insert(b"cc", 0).unwrap();
        assert_eq!(c, a, "deleted slot must be reused");
        assert_eq!(p.read_slot(c).unwrap(), b"cc");
        assert!(p.read_slot(b).unwrap() == b"bbbbbbbb");
        let insp = p.inspect();
        assert_eq!(insp.live_records, 2);
        assert!(insp.slots.iter().all(|s| !s.deleted));
        assert_eq!(insp.slots[a as usize].length, 2);
    }

    #[test]
    fn compaction_reclaims_deleted_bytes() {
        let mut p = Page::new(2, PageType::Data);
        let mut slots = Vec::new();
        for i in 0..40 {
            let data = format!("record-{i:03}").repeat(4);
            slots.push(p.insert(data.as_bytes(), 0).unwrap());
        }
        let dead: Vec<u16> = slots.iter().copied().step_by(2).collect();
        for s in &dead {
            assert!(p.delete(*s));
        }
        let frag = p.fragmentation_bytes();
        assert!(frag > 0);
        p.compact();
        assert_eq!(p.fragmentation_bytes(), 0);
        assert!(p.free_space() > frag);
        assert_eq!(p.slot_count(), 40);
    }

    #[test]
    fn full_page_rejects_and_inspects_free_space() {
        let mut p = Page::new(3, PageType::Data);
        let mut n = 0;
        while p.insert(&vec![7u8; 200], 0).is_some() {
            n += 1;
        }
        assert!(n > 10);
        assert!(p.free_space() < 200 + SLOT_SIZE);
        let insp = p.inspect();
        assert_eq!(insp.slot_count as usize, n);
        assert_eq!(insp.free_space, p.free_space());
        assert!(insp.slots.iter().all(|s| s.offset >= HEADER_SIZE as u16));
    }
}
