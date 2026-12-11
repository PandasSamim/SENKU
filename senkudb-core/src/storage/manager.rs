//! Storage manager: page cache, page allocation and transactional page writes.
//!
//! All changes made inside a transaction are logged (before + after image)
//! before the page reaches the database file.  This gives us a simple,
//! verifiable write-ahead protocol:
//!
//! 1. `BEGIN` record.
//! 2. for each page: `PAGE_WRITE(before, after)` record, then cache update.
//! 3. `COMMIT`: append + fsync commit record, then flush dirty pages.
//! 4. `ROLLBACK`: restore before images in reverse order, then flush.

use crate::error::{Result, SenkuError};
use crate::storage::page::{Page, PageInspection, PageType, HEADER_SIZE, PAGE_SIZE};
use crate::storage::wal::{Wal, WalRecord, WalRecordSummary, WalStats};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// Page-cache budget: 256 × 4 KB = 1 MiB, small enough for the lightweight
/// target while still keeping hot catalog and B+tree pages resident.
const DEFAULT_CACHE_PAGES: usize = 256;

/// Result of opening a database and replaying its WAL.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RecoveryReport {
    pub records_scanned: usize,
    pub committed_transactions: usize,
    pub aborted_transactions: usize,
    pub pages_redone: usize,
    pub pages_undone: usize,
}

impl RecoveryReport {
    pub fn did_work(&self) -> bool {
        self.records_scanned > 0
    }
}

/// Storage-level statistics for `SHOW STATUS` / GUI panels.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StorageStats {
    pub path: String,
    pub page_size: usize,
    pub page_count: u32,
    pub cached_pages: usize,
    pub dirty_pages: usize,
    pub free_pages: usize,
    pub wal: WalStats,
    pub active_transaction: Option<u64>,
}

struct ActiveTxn {
    txid: u64,
    undo: Vec<(u32, Vec<u8>)>,
}

/// Owns the database file, the page cache and the WAL.
pub struct StorageManager {
    path: PathBuf,
    file: File,
    cache: HashMap<u32, Page>,
    /// Recency order for LRU eviction: least recently used at the front.
    cache_order: VecDeque<u32>,
    cache_capacity: usize,
    dirty: BTreeSet<u32>,
    page_count: u32,
    free_pages: Vec<u32>,
    meta_dirty: bool,
    wal: Wal,
    active: Option<ActiveTxn>,
    next_txid: u64,
    recovery: RecoveryReport,
}

impl StorageManager {
    /// Open an existing database, or create it when the file is empty.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let existed = path.exists() && path.metadata().map(|m| m.len() > 0).unwrap_or(false);
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&path)?;

        let mut sm = StorageManager {
            path: path.clone(),
            file,
            cache: HashMap::new(),
            cache_order: VecDeque::new(),
            cache_capacity: DEFAULT_CACHE_PAGES,
            dirty: BTreeSet::new(),
            page_count: 1,
            free_pages: Vec::new(),
            meta_dirty: false,
            wal: Wal::open(Wal::path_for(&path), true)?,
            active: None,
            next_txid: 1,
            recovery: RecoveryReport::default(),
        };

        if existed {
            sm.load_meta()?;
        } else {
            sm.write_initial_meta()?;
        }

        sm.next_txid = sm
            .wal_records()?
            .iter()
            .map(|r| r.txid())
            .max()
            .unwrap_or(0)
            + 1;

        // Replay any log left over from a previous process.
        let report = sm.recover()?;
        if report.did_work() {
            sm.recovery = report;
        }
        Ok(sm)
    }

    /// Open with an explicit WAL sync policy.
    pub fn open_with_sync(path: impl AsRef<Path>, sync_on_commit: bool) -> Result<Self> {
        let mut sm = Self::open(path)?;
        if !sync_on_commit {
            let wal_path = sm.wal.path().to_path_buf();
            sm.wal = Wal::open(wal_path, false)?;
            // Re-open resets counters from disk; recovery is already complete.
        }
        Ok(sm)
    }

    fn write_initial_meta(&mut self) -> Result<()> {
        self.page_count = 1;
        self.free_pages.clear();
        self.meta_dirty = true;
        self.flush_dirty()?;
        Ok(())
    }

    fn load_meta(&mut self) -> Result<()> {
        let bytes = self.read_from_disk(0)?;
        let page = Page::from_bytes(&bytes)?;
        if page.page_type()? != PageType::Meta {
            return Err(SenkuError::Corrupt("page 0 is not a meta page".into()));
        }
        let payload = page.payload();
        self.page_count = u32::from_le_bytes(payload[0..4].try_into().unwrap());
        let free_count = u32::from_le_bytes(payload[4..8].try_into().unwrap()) as usize;
        let cap = (PAGE_SIZE - HEADER_SIZE - 8) / 4;
        if free_count > cap {
            return Err(SenkuError::Corrupt("meta free list overflow".into()));
        }
        self.free_pages.clear();
        for i in 0..free_count {
            let off = 8 + i * 4;
            self.free_pages.push(u32::from_le_bytes(
                payload[off..off + 4].try_into().unwrap(),
            ));
        }
        if self.page_count == 0 {
            self.page_count = 1;
        }
        Ok(())
    }

    fn build_meta_page(&self) -> Page {
        let mut page = Page::new(0, PageType::Meta);
        let payload = page.payload_mut();
        payload[0..4].copy_from_slice(&self.page_count.to_le_bytes());
        payload[4..8].copy_from_slice(&(self.free_pages.len() as u32).to_le_bytes());
        let cap = (PAGE_SIZE - HEADER_SIZE - 8) / 4;
        for (i, id) in self.free_pages.iter().take(cap).enumerate() {
            let off = 8 + i * 4;
            payload[off..off + 4].copy_from_slice(&id.to_le_bytes());
        }
        page
    }

    fn read_from_disk(&mut self, page_id: u32) -> Result<Vec<u8>> {
        if page_id >= self.page_count.max(1) {
            return Err(SenkuError::NotFound(format!("page {page_id} out of range")));
        }
        let mut buf = vec![0u8; PAGE_SIZE];
        self.file
            .seek(SeekFrom::Start(page_id as u64 * PAGE_SIZE as u64))?;
        let mut read = 0usize;
        while read < PAGE_SIZE {
            match self.file.read(&mut buf[read..])? {
                0 => break,
                n => read += n,
            }
        }
        if read == 0 {
            return Err(SenkuError::Corrupt(format!("page {page_id} is missing")));
        }
        if read < PAGE_SIZE {
            return Err(SenkuError::Corrupt(format!(
                "page {page_id} truncated ({read} bytes)"
            )));
        }
        Ok(buf)
    }

    /// Load a page into the cache (copying it out).
    pub fn get_page(&mut self, page_id: u32) -> Result<Page> {
        if let Some(p) = self.cache.get(&page_id) {
            let page = p.clone();
            self.touch_cache(page_id);
            return Ok(page);
        }
        let bytes = self.read_from_disk(page_id)?;
        let page = Page::from_bytes(&bytes)?;
        self.cache.insert(page_id, page.clone());
        self.touch_cache(page_id);
        Ok(page)
    }

    /// Mark a page as most-recently used and evict clean pages over budget.
    fn touch_cache(&mut self, page_id: u32) {
        self.cache_order.retain(|id| *id != page_id);
        self.cache_order.push_back(page_id);
        while self.cache.len() > self.cache_capacity {
            let Some(front) = self.cache_order.pop_front() else {
                break;
            };
            if self.dirty.contains(&front) {
                // Dirty pages are pinned until the transaction flushes.
                self.cache_order.push_back(front);
                if self.cache_order.iter().all(|id| self.dirty.contains(id)) {
                    break;
                }
                continue;
            }
            self.cache.remove(&front);
        }
    }

    fn before_image(&mut self, page_id: u32) -> Result<Vec<u8>> {
        if let Some(p) = self.cache.get(&page_id) {
            return Ok(p.to_bytes());
        }
        let bytes = self.read_from_disk(page_id)?;
        Ok(bytes)
    }

    fn raw_put(&mut self, page_id: u32, bytes: &[u8]) -> Result<()> {
        let page = Page::from_bytes(bytes)?;
        if page.page_id() != page_id {
            return Err(SenkuError::Corrupt(format!(
                "page id mismatch: expected {page_id}, found {}",
                page.page_id()
            )));
        }
        self.cache.insert(page_id, page);
        self.dirty.insert(page_id);
        if page_id + 1 > self.page_count {
            self.page_count = page_id + 1;
            self.meta_dirty = true;
        }
        self.touch_cache(page_id);
        Ok(())
    }

    /// Persist a page. Inside a transaction this is a WAL-logged write.
    pub fn write_page(&mut self, mut page: Page) -> Result<()> {
        let page_id = page.page_id();
        if page_id >= self.page_count && page_id != 0 {
            self.page_count = page_id + 1;
            self.meta_dirty = true;
        }

        if self.active.is_some() {
            let lsn = self.wal.next_lsn();
            page.set_lsn(lsn);
            let before = self.before_image(page_id)?;
            let after = page.to_bytes();
            let active = self.active.as_mut().unwrap();
            self.wal.append(WalRecord::PageWrite {
                txid: active.txid,
                lsn: 0,
                page_id,
                before: before.clone(),
                after,
            })?;
            active.undo.push((page_id, before));
        }
        self.cache.insert(page_id, page);
        self.dirty.insert(page_id);
        self.touch_cache(page_id);
        Ok(())
    }

    /// Allocate a page of the given type.
    pub fn allocate_page(&mut self, page_type: PageType) -> Result<u32> {
        let page_id = if let Some(id) = self.free_pages.pop() {
            self.meta_dirty = true;
            id
        } else {
            let id = self.page_count;
            self.page_count += 1;
            self.meta_dirty = true;
            id
        };
        let page = Page::new(page_id, page_type);
        // Seed the cache first: the before image of a brand new page is an
        // empty page, not a read from a region that does not exist on disk.
        self.cache.insert(page_id, page.clone());
        self.dirty.insert(page_id);
        self.touch_cache(page_id);
        self.write_page(page)?;
        Ok(page_id)
    }

    /// Return a page to the free list.
    pub fn free_page(&mut self, page_id: u32) -> Result<()> {
        if page_id == 0 || page_id >= self.page_count {
            return Err(SenkuError::NotFound(format!("page {page_id}")));
        }
        self.cache.remove(&page_id);
        self.cache_order.retain(|id| *id != page_id);
        self.dirty.remove(&page_id);
        if !self.free_pages.contains(&page_id) {
            self.free_pages.push(page_id);
            self.meta_dirty = true;
        }
        Ok(())
    }

    /// Begin a transaction and write its `BEGIN` record.
    pub fn begin(&mut self) -> Result<u64> {
        if self.active.is_some() {
            return Err(SenkuError::Txn(
                "nested transactions are not supported".into(),
            ));
        }
        let txid = self.next_txid;
        self.next_txid += 1;
        self.wal.append(WalRecord::Begin { txid, lsn: 0 })?;
        self.active = Some(ActiveTxn {
            txid,
            undo: Vec::new(),
        });
        Ok(txid)
    }

    pub fn in_transaction(&self) -> bool {
        self.active.is_some()
    }

    pub fn active_txid(&self) -> Option<u64> {
        self.active.as_ref().map(|a| a.txid)
    }

    /// Commit: fsync WAL commit record first, then flush dirty pages.
    pub fn commit(&mut self) -> Result<u64> {
        let active = self
            .active
            .take()
            .ok_or_else(|| SenkuError::Txn("no active transaction".into()))?;
        self.wal.append(WalRecord::Commit {
            txid: active.txid,
            lsn: 0,
        })?;
        self.wal.sync()?;
        self.flush_dirty()?;
        self.file.sync_data()?;
        self.active = None;
        Ok(active.txid)
    }

    /// Rollback: restore before images in reverse order, then flush.
    pub fn rollback(&mut self) -> Result<u64> {
        let active = self
            .active
            .take()
            .ok_or_else(|| SenkuError::Txn("no active transaction".into()))?;
        for (page_id, bytes) in active.undo.iter().rev() {
            self.raw_put(*page_id, bytes)?;
        }
        self.wal.append(WalRecord::Rollback {
            txid: active.txid,
            lsn: 0,
        })?;
        self.wal.sync()?;
        self.flush_dirty()?;
        self.file.sync_data()?;
        Ok(active.txid)
    }

    /// Flush every dirty page and the meta page.
    pub fn flush_dirty(&mut self) -> Result<()> {
        let ids: Vec<u32> = self.dirty.iter().copied().collect();
        for id in ids {
            if let Some(page) = self.cache.get(&id) {
                let bytes = page.to_bytes();
                self.file
                    .seek(SeekFrom::Start(id as u64 * PAGE_SIZE as u64))?;
                self.file.write_all(&bytes)?;
            }
        }
        self.dirty.clear();
        if self.meta_dirty || !self.cache.contains_key(&0) {
            let meta = self.build_meta_page();
            self.file.seek(SeekFrom::Start(0))?;
            self.file.write_all(&meta.to_bytes())?;
            self.cache.insert(0, meta);
            self.meta_dirty = false;
        }
        self.file.flush()?;
        Ok(())
    }

    fn flush_all(&mut self) -> Result<()> {
        self.flush_dirty()?;
        self.file.sync_data()?;
        Ok(())
    }

    /// Append a checkpoint record, flush, and clear the log.
    pub fn checkpoint(&mut self) -> Result<()> {
        if self.active.is_some() {
            return Err(SenkuError::Txn(
                "cannot checkpoint inside an active transaction".into(),
            ));
        }
        let txid = self.next_txid;
        let pages = self.dirty.len() as u32;
        self.wal.append(WalRecord::Checkpoint {
            txid,
            lsn: 0,
            pages_flushed: pages,
        })?;
        self.wal.sync()?;
        self.flush_all()?;
        self.wal.truncate()?;
        Ok(())
    }

    /// Crash recovery: redo committed page writes, undo uncommitted ones.
    pub fn recover(&mut self) -> Result<RecoveryReport> {
        let recs = self.wal_records()?;
        if recs.is_empty() {
            return Ok(RecoveryReport::default());
        }
        let mut report = RecoveryReport {
            records_scanned: recs.len(),
            ..Default::default()
        };
        let committed: std::collections::HashSet<u64> = recs
            .iter()
            .filter_map(|r| match r {
                WalRecord::Commit { txid, .. } => Some(*txid),
                _ => None,
            })
            .collect();
        report.committed_transactions = committed.len();
        let aborted: std::collections::HashSet<u64> = recs
            .iter()
            .filter_map(|r| match r {
                WalRecord::Begin { txid, .. } if !committed.contains(txid) => Some(*txid),
                _ => None,
            })
            .collect();
        report.aborted_transactions = aborted.len();

        // Redo committed work forward.
        for rec in &recs {
            if let WalRecord::PageWrite {
                txid,
                page_id,
                after,
                ..
            } = rec
            {
                if committed.contains(txid) {
                    self.raw_put(*page_id, after)?;
                    report.pages_redone += 1;
                }
            }
        }
        // Undo uncommitted work backward.
        for rec in recs.iter().rev() {
            if let WalRecord::PageWrite {
                txid,
                page_id,
                before,
                ..
            } = rec
            {
                if !committed.contains(txid) {
                    self.raw_put(*page_id, before)?;
                    report.pages_undone += 1;
                }
            }
        }

        self.flush_all()?;
        self.wal.truncate()?;
        Ok(report)
    }

    pub fn recovery_report(&self) -> &RecoveryReport {
        &self.recovery
    }

    /// Every WAL record (used by tests and inspection surfaces).
    pub fn wal_records(&self) -> Result<Vec<WalRecord>> {
        Wal::read_all(self.wal.path())
    }

    pub fn wal_summaries(&self) -> Result<Vec<WalRecordSummary>> {
        Wal::summaries(self.wal.path())
    }

    pub fn wal_stats(&self) -> WalStats {
        self.wal.stats()
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn page_count(&self) -> u32 {
        self.page_count
    }

    pub fn free_page_count(&self) -> usize {
        self.free_pages.len()
    }

    pub fn stats(&self) -> StorageStats {
        StorageStats {
            path: self.path.display().to_string(),
            page_size: PAGE_SIZE,
            page_count: self.page_count,
            cached_pages: self.cache.len(),
            dirty_pages: self.dirty.len(),
            free_pages: self.free_pages.len(),
            wal: self.wal.stats(),
            active_transaction: self.active_txid(),
        }
    }

    /// Read-only page layout inspection.
    pub fn inspect_page(&mut self, page_id: u32) -> Result<PageInspection> {
        Ok(self.get_page(page_id)?.inspect())
    }

    /// Inspect a chained page list.
    pub fn inspect_chain(&mut self, first_page: u32) -> Result<Vec<PageInspection>> {
        let mut out = Vec::new();
        let mut cur = first_page;
        let mut guard = 0u32;
        while cur != 0 && guard <= self.page_count {
            let page = self.get_page(cur)?;
            let next = page.next_page();
            out.push(page.inspect());
            cur = next;
            guard += 1;
        }
        Ok(out)
    }
}

impl std::fmt::Debug for StorageManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StorageManager")
            .field("path", &self.path)
            .field("page_count", &self.page_count)
            .field("cached", &self.cache.len())
            .field("dirty", &self.dirty.len())
            .field("active", &self.active_txid())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn write_record(sm: &mut StorageManager, page_id: u32, data: &[u8]) -> u16 {
        let mut page = sm.get_page(page_id).unwrap();
        let slot = page.insert(data, 0).expect("space");
        sm.write_page(page).unwrap();
        slot
    }

    #[test]
    fn commit_persists_pages_and_reopens() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("commit.db");
        let (page_id, slot) = {
            let mut sm = StorageManager::open(&path).unwrap();
            let page_id = sm.allocate_page(PageType::Data).unwrap();
            sm.begin().unwrap();
            let slot = write_record(&mut sm, page_id, b"durable");
            sm.commit().unwrap();
            assert_eq!((page_id, slot), (1, 0));
            (page_id, slot)
        };
        let mut sm = StorageManager::open(&path).unwrap();
        let page = sm.get_page(page_id).unwrap();
        assert_eq!(page.read_slot(slot).unwrap(), b"durable");
        assert_eq!(sm.page_count(), 2);
        assert!(!sm.in_transaction());
    }

    #[test]
    fn rollback_restores_before_images() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("rollback.db");
        let mut sm = StorageManager::open(&path).unwrap();
        let page_id = sm.allocate_page(PageType::Data).unwrap();
        sm.commit_or_noop_for_test();
        sm.begin().unwrap();
        write_record(&mut sm, page_id, b"temp");
        assert_eq!(sm.get_page(page_id).unwrap().read_slot(0).unwrap(), b"temp");
        sm.rollback().unwrap();
        let page = sm.get_page(page_id).unwrap();
        assert_eq!(page.slot_count(), 0);
        assert!(page.read_slot(0).is_none());
        let kinds: Vec<String> = sm
            .wal_records()
            .unwrap()
            .iter()
            .map(|r| r.kind().to_string())
            .collect();
        assert!(kinds.contains(&"ROLLBACK".to_string()));
    }

    #[test]
    fn uncommitted_work_is_undone_on_recovery() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("crash.db");
        let page_id = {
            let mut sm = StorageManager::open(&path).unwrap();
            let page_id = sm.allocate_page(PageType::Data).unwrap();
            sm.flush_dirty().unwrap();
            sm.begin().unwrap();
            write_record(&mut sm, page_id, b"ghost");
            // Simulate a crash: page reaches disk, no commit record is written.
            sm.flush_dirty().unwrap();
            page_id
        };
        let mut sm = StorageManager::open(&path).unwrap();
        assert!(sm.recovery_report().pages_undone >= 1);
        let page = sm.get_page(page_id).unwrap();
        assert_eq!(page.slot_count(), 0);
        assert!(sm.wal_records().unwrap().is_empty());
    }

    #[test]
    fn free_page_is_reused() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("free.db");
        let mut sm = StorageManager::open(&path).unwrap();
        let a = sm.allocate_page(PageType::Data).unwrap();
        sm.commit_or_noop_for_test();
        sm.free_page(a).unwrap();
        sm.flush_dirty().unwrap();
        let b = sm.allocate_page(PageType::Data).unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn inspection_surfaces_layout() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("inspect.db");
        let mut sm = StorageManager::open(&path).unwrap();
        let page_id = sm.allocate_page(PageType::Data).unwrap();
        sm.begin().unwrap();
        write_record(&mut sm, page_id, b"layout");
        sm.commit().unwrap();
        let insp = sm.inspect_page(page_id).unwrap();
        assert_eq!(insp.page_id, page_id);
        assert_eq!(insp.slot_count, 1);
        assert!(insp.free_space < PAGE_SIZE);
        assert_eq!(insp.slots[0].length, 6);
        assert_eq!(insp.slots[0].preview, "layout");
    }

    impl StorageManager {
        fn commit_or_noop_for_test(&mut self) {
            if self.in_transaction() {
                self.commit().unwrap();
            } else {
                self.flush_dirty().unwrap();
            }
        }
    }
}
