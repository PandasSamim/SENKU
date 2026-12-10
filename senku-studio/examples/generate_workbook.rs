//! Publish the practical workbook as Markdown pages under `senku-studio/labs/`.
//!
//! Run with `cargo run -p senku-studio --example generate_workbook`.

use senku_studio::workbook;
use std::path::PathBuf;

fn main() -> anyhow::Result<()> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("labs");
    std::fs::create_dir_all(&root)?;
    for (name, content) in workbook::files() {
        let path = root.join(&name);
        std::fs::write(&path, content)?;
        println!("wrote {}", path.display());
    }
    Ok(())
}
