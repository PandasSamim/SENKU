//! Write-ahead log.
//!
//! Every physical page write performed inside a transaction records the
//! complete before/after page images.  `COMMIT` writes and fsyncs the commit
//! record before dirty pages reach the database file; `ROLLBACK` replays the
//! before images in reverse LSN order.  The log is framed with a length and
//! CRC32 so a torn tail record can be detected and discarded.

use crate::error::Result;
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const FRAME_HEADER: usize = 8;

/// A single WAL record.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum WalRecord {
    Begin {
        txid: u64,
        lsn: u64,
    },
    PageWrite {
        txid: u64,
        lsn: u64,
        page_id: u32,
        before: Vec<u8>,
        after: Vec<u8>,
    },
    Commit {
        txid: u64,
        lsn: u64,
    },
    Rollback {
        txid: u64,
        lsn: u64,
    },
    Checkpoint {
        txid: u64,
        lsn: u64,
        pages_flushed: u32,
    },
}

impl WalRecord {
    pub fn lsn(&self) -> u64 {
        match self {
            WalRecord::Begin { lsn, .. }
            | WalRecord::PageWrite { lsn, .. }
            | WalRecord::Commit { lsn, .. }
            | WalRecord::Rollback { lsn, .. }
            | WalRecord::Checkpoint { lsn, .. } => *lsn,
        }
    }

    pub fn txid(&self) -> u64 {
        match self {
            WalRecord::Begin { txid, .. }
            | WalRecord::PageWrite { txid, .. }
            | WalRecord::Commit { txid, .. }
            | WalRecord::Rollback { txid, .. }
            | WalRecord::Checkpoint { txid, .. } => *txid,
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            WalRecord::Begin { .. } => "BEGIN",
            WalRecord::PageWrite { .. } => "PAGE_WRITE",
            WalRecord::Commit { .. } => "COMMIT",
            WalRecord::Rollback { .. } => "ROLLBACK",
            WalRecord::Checkpoint { .. } => "CHECKPOINT",
        }
    }

    fn set_lsn(&mut self, value: u64) {
        match self {
            WalRecord::Begin { lsn, .. }
            | WalRecord::PageWrite { lsn, .. }
            | WalRecord::Commit { lsn, .. }
            | WalRecord::Rollback { lsn, .. }
            | WalRecord::Checkpoint { lsn, .. } => *lsn = value,
        }
    }
}

/// Compact summary of a WAL record for inspection/GUI use.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WalRecordSummary {
    pub lsn: u64,
    pub txid: u64,
    pub kind: String,
    pub page_id: Option<u32>,
    pub before_len: Option<usize>,
    pub after_len: Option<usize>,
}

impl From<&WalRecord> for WalRecordSummary {
    fn from(r: &WalRecord) -> Self {
        match r {
            WalRecord::PageWrite {
                txid,
                lsn,
                page_id,
                before,
                after,
            } => WalRecordSummary {
                lsn: *lsn,
                txid: *txid,
                kind: "PAGE_WRITE".into(),
                page_id: Some(*page_id),
                before_len: Some(before.len()),
                after_len: Some(after.len()),
            },
            other => WalRecordSummary {
                lsn: other.lsn(),
                txid: other.txid(),
                kind: other.kind().into(),
                page_id: None,
                before_len: None,
                after_len: None,
            },
        }
    }
}

/// WAL statistics exposed to clients.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WalStats {
    pub path: String,
    pub records: u64,
    pub bytes: u64,
    pub next_lsn: u64,
    pub sync_on_commit: bool,
}

/// Append-only write-ahead log file.
pub struct Wal {
    path: PathBuf,
    file: File,
    next_lsn: u64,
    records: u64,
    bytes: u64,
    sync_on_commit: bool,
}

impl Wal {
    /// Default WAL path for a database file: `<db>.wal`.
    pub fn path_for(db_path: &Path) -> PathBuf {
        let mut s = db_path.as_os_str().to_os_string();
        s.push(".wal");
        PathBuf::from(s)
    }

    /// Open (creating if needed) and scan the log for the next LSN.
    pub fn open(path: impl AsRef<Path>, sync_on_commit: bool) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let records_vec = Self::read_all(&path)?;
        let next_lsn = records_vec.iter().map(|r| r.lsn()).max().unwrap_or(0) + 1;
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&path)?;
        let bytes = file.metadata()?.len();
        let mut file = file;
        // `set_len` needs FILE_WRITE_DATA, which append-only handles lack on
        // Windows, so open read/write and position at the end for appends.
        file.seek(SeekFrom::End(0))?;
        Ok(Wal {
            path,
            file,
            next_lsn,
            records: records_vec.len() as u64,
            bytes,
            sync_on_commit,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Append a record, returning its assigned LSN.
    pub fn append(&mut self, mut rec: WalRecord) -> Result<u64> {
        let lsn = self.next_lsn;
        rec.set_lsn(lsn);
        let payload = bincode::serialize(&rec)?;
        let crc = crc32fast::hash(&payload);
        let mut frame = Vec::with_capacity(payload.len() + FRAME_HEADER);
        frame.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        frame.extend_from_slice(&crc.to_le_bytes());
        frame.extend_from_slice(&payload);
        self.file.write_all(&frame)?;
        self.next_lsn += 1;
        self.records += 1;
        self.bytes += frame.len() as u64;
        Ok(lsn)
    }

    /// Push buffered data to the OS.
    pub fn flush(&mut self) -> Result<()> {
        self.file.flush()?;
        Ok(())
    }

    /// Force the log to stable storage (called before `COMMIT` returns).
    pub fn sync(&mut self) -> Result<()> {
        self.file.flush()?;
        if self.sync_on_commit {
            self.file.sync_data()?;
        }
        Ok(())
    }

    pub fn next_lsn(&self) -> u64 {
        self.next_lsn
    }

    pub fn stats(&self) -> WalStats {
        WalStats {
            path: self.path.display().to_string(),
            records: self.records,
            bytes: self.bytes,
            next_lsn: self.next_lsn,
            sync_on_commit: self.sync_on_commit,
        }
    }

    /// Read and validate every complete record in a WAL file.
    pub fn read_all(path: impl AsRef<Path>) -> Result<Vec<WalRecord>> {
        let path = path.as_ref();
        if !path.exists() {
            return Ok(Vec::new());
        }
        let mut file = File::open(path)?;
        let mut buf = Vec::new();
        file.read_to_end(&mut buf)?;
        let mut out = Vec::new();
        let mut pos = 0usize;
        while pos + FRAME_HEADER <= buf.len() {
            let len = u32::from_le_bytes(buf[pos..pos + 4].try_into().unwrap()) as usize;
            let crc = u32::from_le_bytes(buf[pos + 4..pos + 8].try_into().unwrap());
            let start = pos + FRAME_HEADER;
            let end = start + len;
            if end > buf.len() {
                break; // torn tail
            }
            let payload = &buf[start..end];
            if crc32fast::hash(payload) != crc {
                break; // corrupt tail; stop at last valid record
            }
            match bincode::deserialize::<WalRecord>(payload) {
                Ok(rec) => out.push(rec),
                Err(_) => break,
            }
            pos = end;
        }
        Ok(out)
    }

    /// Erase the log after a successful checkpoint/recovery.
    pub fn truncate(&mut self) -> Result<()> {
        self.file.set_len(0)?;
        self.file.seek(SeekFrom::Start(0))?;
        self.file.flush()?;
        self.next_lsn = 1;
        self.records = 0;
        self.bytes = 0;
        Ok(())
    }

    /// Summaries of all records (for inspection).
    pub fn summaries(path: impl AsRef<Path>) -> Result<Vec<WalRecordSummary>> {
        Ok(Self::read_all(path)?.iter().map(Into::into).collect())
    }
}

/// One-line errors for truncated/corrupt WAL frames are handled by
/// [`Wal::read_all`]; this helper validates a raw frame for tests.
pub fn frame_len(payload_len: usize) -> usize {
    payload_len + FRAME_HEADER
}

impl std::fmt::Debug for Wal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Wal")
            .field("path", &self.path)
            .field("records", &self.records)
            .field("next_lsn", &self.next_lsn)
            .finish()
    }
}

impl Drop for Wal {
    fn drop(&mut self) {
        let _ = self.file.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn append_read_roundtrip_and_torn_tail() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("t.wal");
        let mut wal = Wal::open(&path, false).unwrap();
        wal.append(WalRecord::Begin { txid: 1, lsn: 0 }).unwrap();
        wal.append(WalRecord::Commit { txid: 1, lsn: 0 }).unwrap();
        wal.sync().unwrap();
        let recs = Wal::read_all(&path).unwrap();
        assert_eq!(recs.len(), 2);
        assert_eq!(recs[0].lsn(), 1);
        assert_eq!(recs[1].lsn(), 2);

        let mut raw = std::fs::read(&path).unwrap();
        raw.extend_from_slice(&[1, 2, 3, 4, 5]);
        std::fs::write(&path, raw).unwrap();
        assert_eq!(Wal::read_all(&path).unwrap().len(), 2);
        assert!(matches!(recs[1], WalRecord::Commit { txid: 1, .. }));
    }

    #[test]
    fn reopen_continues_lsn_sequence() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("t.wal");
        {
            let mut wal = Wal::open(&path, false).unwrap();
            wal.append(WalRecord::Begin { txid: 1, lsn: 0 }).unwrap();
            wal.sync().unwrap();
        }
        let mut wal = Wal::open(&path, false).unwrap();
        let lsn = wal.append(WalRecord::Commit { txid: 1, lsn: 0 }).unwrap();
        assert_eq!(lsn, 2);
        assert_eq!(wal.stats().records, 2);
    }
}
