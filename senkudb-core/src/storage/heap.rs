//! Heap files: unordered collections of records stored in slotted pages.
//!
//! Records up to [`MAX_INLINE_RECORD`] are stored unspanned in a single slot.
//! Larger records are split into fragments chained across data pages
//! ("spanned" organization), which keeps the 4 KiB page format usable for
//! large rows.

use crate::error::{Result, SenkuError};
use crate::storage::manager::StorageManager;
use crate::storage::page::{
    PageType, FLAG_SPANNED_CONT, FLAG_SPANNED_FIRST, HEADER_SIZE, PAGE_SIZE, SLOT_SIZE,
};
use serde::{Deserialize, Serialize};

/// Records larger than this are spanned across pages.
pub const MAX_INLINE_RECORD: usize = 1000;
/// Bytes of the fragment header used by spanned records:
/// `total_len: u32, next_page: u32, next_slot: u16`.
pub const FRAGMENT_HEADER: usize = 10;
/// Maximum payload of a single fragment.
pub const FRAGMENT_CAPACITY: usize = PAGE_SIZE - HEADER_SIZE - SLOT_SIZE - FRAGMENT_HEADER;

/// Physical row identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Rid {
    pub page_id: u32,
    pub slot_id: u16,
}

impl Rid {
    pub fn new(page_id: u32, slot_id: u16) -> Self {
        Rid { page_id, slot_id }
    }
}

impl std::fmt::Display for Rid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.page_id, self.slot_id)
    }
}

/// Create a fresh heap and return its first page id.
pub fn create_heap(sm: &mut StorageManager) -> Result<u32> {
    sm.allocate_page(PageType::Data)
}

/// Follow the page chain until the last page.
fn last_page(sm: &mut StorageManager, first_page: u32) -> Result<u32> {
    let mut cur = first_page;
    let mut guard = 0u32;
    loop {
        let page = sm.get_page(cur)?;
        let next = page.next_page();
        if next == 0 {
            return Ok(cur);
        }
        cur = next;
        guard += 1;
        if guard > sm.page_count() {
            return Err(SenkuError::Corrupt("heap page chain cycle".into()));
        }
    }
}

fn insert_fragment(
    sm: &mut StorageManager,
    first_page: u32,
    bytes: &[u8],
    flags: u16,
) -> Result<Rid> {
    let mut cur = first_page;
    let mut guard = 0u32;
    loop {
        let mut page = sm.get_page(cur)?;
        if let Some(slot) = page.insert(bytes, flags) {
            sm.write_page(page)?;
            return Ok(Rid::new(cur, slot));
        }
        let next = page.next_page();
        if next == 0 {
            let new_page = sm.allocate_page(PageType::Data)?;
            let mut page = sm.get_page(cur)?;
            page.set_next_page(new_page);
            sm.write_page(page)?;
            cur = new_page;
        } else {
            cur = next;
        }
        guard += 1;
        if guard > sm.page_count() + 2 {
            return Err(SenkuError::Internal(
                "heap insert could not find free space".into(),
            ));
        }
    }
}

fn fragment_header(total_len: usize, next: Rid) -> [u8; FRAGMENT_HEADER] {
    let mut h = [0u8; FRAGMENT_HEADER];
    h[0..4].copy_from_slice(&(total_len as u32).to_le_bytes());
    h[4..8].copy_from_slice(&next.page_id.to_le_bytes());
    h[8..10].copy_from_slice(&next.slot_id.to_le_bytes());
    h
}

fn parse_fragment_header(bytes: &[u8]) -> Result<(usize, Rid)> {
    if bytes.len() < FRAGMENT_HEADER {
        return Err(SenkuError::Corrupt("short fragment header".into()));
    }
    let total = u32::from_le_bytes(bytes[0..4].try_into().unwrap()) as usize;
    let next_page = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
    let next_slot = u16::from_le_bytes(bytes[8..10].try_into().unwrap());
    Ok((total, Rid::new(next_page, next_slot)))
}

/// Insert a record, spanning it when necessary. Returns its RID.
pub fn heap_insert(sm: &mut StorageManager, first_page: u32, data: &[u8]) -> Result<Rid> {
    if data.is_empty() {
        return Err(SenkuError::Internal("cannot store an empty record".into()));
    }
    if data.len() <= MAX_INLINE_RECORD {
        return insert_fragment(sm, first_page, data, 0);
    }

    let chunks: Vec<&[u8]> = data.chunks(FRAGMENT_CAPACITY).collect();
    let mut next = Rid::new(0, 0);
    let mut first_rid = None;
    for (idx, chunk) in chunks.iter().enumerate().rev() {
        let flags = if idx == 0 {
            FLAG_SPANNED_FIRST
        } else {
            FLAG_SPANNED_CONT
        };
        let mut frag = Vec::with_capacity(FRAGMENT_HEADER + chunk.len());
        frag.extend_from_slice(&fragment_header(data.len(), next));
        frag.extend_from_slice(chunk);
        let rid = insert_fragment(sm, first_page, &frag, flags)?;
        next = rid;
        first_rid = Some(rid);
    }
    first_rid.ok_or_else(|| SenkuError::Internal("spanned insert produced no fragments".into()))
}

/// Read a complete record, following spanned fragment chains.
pub fn heap_read(sm: &mut StorageManager, rid: Rid) -> Result<Vec<u8>> {
    let page = sm.get_page(rid.page_id)?;
    let (first, flags) = page
        .read_slot_with_flags(rid.slot_id)
        .ok_or_else(|| SenkuError::NotFound(format!("record {rid}")))?;
    if flags & FLAG_SPANNED_CONT != 0 {
        return Err(SenkuError::Corrupt(format!(
            "record {rid} is a continuation fragment"
        )));
    }
    if flags & FLAG_SPANNED_FIRST == 0 {
        return Ok(first);
    }
    let (total, mut next) = parse_fragment_header(&first)?;
    let mut out = first[FRAGMENT_HEADER..].to_vec();
    let mut guard = 0u32;
    while next.page_id != 0 {
        guard += 1;
        if guard > sm.page_count() + 1 {
            return Err(SenkuError::Corrupt("spanned record chain cycle".into()));
        }
        let page = sm.get_page(next.page_id)?;
        let (frag, flags) = page
            .read_slot_with_flags(next.slot_id)
            .ok_or_else(|| SenkuError::Corrupt("missing spanned fragment".into()))?;
        if flags & FLAG_SPANNED_CONT == 0 {
            return Err(SenkuError::Corrupt("broken spanned chain".into()));
        }
        let (_t, n) = parse_fragment_header(&frag)?;
        out.extend_from_slice(&frag[FRAGMENT_HEADER..]);
        next = n;
    }
    if out.len() != total {
        return Err(SenkuError::Corrupt(format!(
            "spanned record length mismatch: expected {total}, got {}",
            out.len()
        )));
    }
    Ok(out)
}

/// Delete a record and all of its spanned fragments.
pub fn heap_delete(sm: &mut StorageManager, rid: Rid) -> Result<()> {
    let mut targets = vec![rid];
    {
        let page = sm.get_page(rid.page_id)?;
        let (bytes, flags) = page
            .read_slot_with_flags(rid.slot_id)
            .ok_or_else(|| SenkuError::NotFound(format!("record {rid}")))?;
        if flags & FLAG_SPANNED_FIRST != 0 {
            let (_total, mut next) = parse_fragment_header(&bytes)?;
            let mut guard = 0;
            while next.page_id != 0 {
                targets.push(next);
                let page = sm.get_page(next.page_id)?;
                let (frag, f) = page
                    .read_slot_with_flags(next.slot_id)
                    .ok_or_else(|| SenkuError::Corrupt("missing spanned fragment".into()))?;
                if f & FLAG_SPANNED_CONT == 0 {
                    break;
                }
                let (_t, n) = parse_fragment_header(&frag)?;
                next = n;
                guard += 1;
                if guard > sm.page_count() + 1 {
                    return Err(SenkuError::Corrupt("spanned chain cycle".into()));
                }
            }
        }
    }
    for target in targets {
        let mut page = sm.get_page(target.page_id)?;
        page.delete(target.slot_id);
        sm.write_page(page)?;
    }
    Ok(())
}

/// Update a record. The RID may change when the record grows.
pub fn heap_update(sm: &mut StorageManager, first_page: u32, rid: Rid, data: &[u8]) -> Result<Rid> {
    heap_delete(sm, rid)?;
    heap_insert(sm, first_page, data)
}

/// Scan every live record in insertion/page order.
pub fn heap_scan(sm: &mut StorageManager, first_page: u32) -> Result<Vec<(Rid, Vec<u8>)>> {
    let mut out = Vec::new();
    let mut cur = first_page;
    let mut guard = 0u32;
    while cur != 0 {
        guard += 1;
        if guard > sm.page_count() + 1 {
            return Err(SenkuError::Corrupt("heap page chain cycle".into()));
        }
        let page = sm.get_page(cur)?;
        let next = page.next_page();
        for slot in 0..page.slot_count() {
            if page.is_deleted(slot) {
                continue;
            }
            let flags = page.read_slot_with_flags(slot).map(|(_, f)| f).unwrap_or(0);
            if flags & FLAG_SPANNED_CONT != 0 {
                continue;
            }
            let rid = Rid::new(cur, slot);
            out.push((rid, heap_read(sm, rid)?));
        }
        cur = next;
    }
    Ok(out)
}

/// Count live records without materializing their payloads.
pub fn heap_count(sm: &mut StorageManager, first_page: u32) -> Result<usize> {
    let mut total = 0usize;
    let mut cur = first_page;
    let mut guard = 0u32;
    while cur != 0 {
        guard += 1;
        if guard > sm.page_count() + 1 {
            return Err(SenkuError::Corrupt("heap page chain cycle".into()));
        }
        let page = sm.get_page(cur)?;
        for slot in 0..page.slot_count() {
            if page.is_deleted(slot) {
                continue;
            }
            let flags = page.read_slot_with_flags(slot).map(|(_, f)| f).unwrap_or(0);
            if flags & FLAG_SPANNED_CONT == 0 {
                total += 1;
            }
        }
        cur = page.next_page();
    }
    Ok(total)
}

/// The last page of a heap (useful when linking a newly created heap).
pub fn heap_last_page(sm: &mut StorageManager, first_page: u32) -> Result<u32> {
    last_page(sm, first_page)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::page::{FLAG_SPANNED_CONT, FLAG_SPANNED_FIRST};
    use tempfile::tempdir;

    fn open(name: &str) -> (tempfile::TempDir, StorageManager, u32) {
        let dir = tempdir().unwrap();
        let path = dir.path().join(name);
        let mut sm = StorageManager::open(path).unwrap();
        sm.begin().unwrap();
        let heap = create_heap(&mut sm).unwrap();
        sm.commit().unwrap();
        (dir, sm, heap)
    }

    #[test]
    fn fixed_and_variable_records_roundtrip() {
        let (_d, mut sm, heap) = open("heap.db");
        sm.begin().unwrap();
        let r1 = heap_insert(&mut sm, heap, b"fixed").unwrap();
        let r2 = heap_insert(&mut sm, heap, b"a much longer variable record").unwrap();
        let r3 = heap_insert(&mut sm, heap, b"x").unwrap();
        sm.commit().unwrap();
        assert_eq!(heap_read(&mut sm, r1).unwrap(), b"fixed");
        assert_eq!(
            heap_read(&mut sm, r2).unwrap(),
            b"a much longer variable record"
        );
        assert_eq!(heap_read(&mut sm, r3).unwrap(), b"x");
        let rows = heap_scan(&mut sm, heap).unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].0, r1);
        assert_eq!(heap_count(&mut sm, heap).unwrap(), 3);
    }

    #[test]
    fn delete_reuses_slots() {
        let (_d, mut sm, heap) = open("reuse.db");
        sm.begin().unwrap();
        let a = heap_insert(&mut sm, heap, b"aaaaaaaa").unwrap();
        let b = heap_insert(&mut sm, heap, b"bbbb").unwrap();
        sm.commit().unwrap();
        sm.begin().unwrap();
        heap_delete(&mut sm, a).unwrap();
        let c = heap_insert(&mut sm, heap, b"cc").unwrap();
        sm.commit().unwrap();
        assert_eq!(a, c);
        let rows = heap_scan(&mut sm, heap).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].0, c);
        assert_eq!(rows[0].1, b"cc");
        assert_eq!(rows[1].0, b);
    }

    #[test]
    fn spanned_records_roundtrip_across_pages() {
        let (_d, mut sm, heap) = open("span.db");
        let payload: Vec<u8> = (0..9000).map(|i| (i % 251) as u8).collect();
        sm.begin().unwrap();
        let rid = heap_insert(&mut sm, heap, &payload).unwrap();
        sm.commit().unwrap();
        let got = heap_read(&mut sm, rid).unwrap();
        assert_eq!(got, payload);
        assert!(sm.page_count() >= 4);

        let first_page = sm.inspect_page(rid.page_id).unwrap();
        assert!(first_page
            .slots
            .iter()
            .any(|s| s.flags & FLAG_SPANNED_FIRST != 0));
        let mut cont = 0;
        for pid in 1..sm.page_count() {
            let insp = sm.inspect_page(pid).unwrap();
            cont += insp
                .slots
                .iter()
                .filter(|s| s.flags & FLAG_SPANNED_CONT != 0)
                .count();
        }
        assert!(cont >= 2);
    }

    #[test]
    fn spanned_record_delete_frees_all_fragments() {
        let (_d, mut sm, heap) = open("spandel.db");
        let payload = vec![42u8; 12_000];
        sm.begin().unwrap();
        let rid = heap_insert(&mut sm, heap, &payload).unwrap();
        sm.commit().unwrap();
        sm.begin().unwrap();
        heap_delete(&mut sm, rid).unwrap();
        sm.commit().unwrap();
        assert_eq!(heap_scan(&mut sm, heap).unwrap().len(), 0);
        let mut live = 0;
        for pid in 1..sm.page_count() {
            live += sm.inspect_page(pid).unwrap().live_records;
        }
        assert_eq!(live, 0);
    }

    #[test]
    fn rollback_undoes_heap_insert() {
        let (_d, mut sm, heap) = open("txn.db");
        sm.begin().unwrap();
        heap_insert(&mut sm, heap, b"temporary").unwrap();
        sm.rollback().unwrap();
        assert_eq!(heap_scan(&mut sm, heap).unwrap().len(), 0);
        sm.begin().unwrap();
        heap_insert(&mut sm, heap, b"kept").unwrap();
        sm.commit().unwrap();
        assert_eq!(heap_scan(&mut sm, heap).unwrap().len(), 1);
    }
}
