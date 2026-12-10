//! Physical storage layer.
//!
//! * [`page`] – 4 KiB slotted pages with fixed/variable records and inspection.
//! * [`heap`] – unspanned/spanned heap files.
//! * [`wal`] – write-ahead log with before/after page images.
//! * [`manager`] – page cache, allocation, transactions and crash recovery.

pub mod heap;
pub mod manager;
pub mod page;
pub mod wal;

pub use heap::{
    create_heap, heap_count, heap_delete, heap_insert, heap_read, heap_scan, heap_update, Rid,
    MAX_INLINE_RECORD,
};
pub use manager::{RecoveryReport, StorageManager, StorageStats};
pub use page::{
    preview_bytes, Page, PageInspection, PageType, Slot, SlotInspection, HEADER_SIZE, PAGE_SIZE,
    SLOT_SIZE,
};
pub use wal::{WalRecord, WalRecordSummary, WalStats};
