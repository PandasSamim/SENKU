//! SenkuStudio: a native, in-process GUI for SenkuDB.
//!
//! The application links `senkudb-core` directly; no server, browser or other
//! external process is started.

use eframe::egui;
use senku_studio::app::StudioApp;
use senku_studio::LaunchOptions;
use std::sync::Arc;

fn parse_args() -> Result<Option<LaunchOptions>, String> {
    let mut options = LaunchOptions::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--db" => {
                options.db_path = std::path::PathBuf::from(
                    args.next()
                        .ok_or_else(|| "--db needs a file path".to_string())?,
                );
            }
            "--ephemeral" | "--memory" => options.ephemeral = true,
            "-h" | "--help" => {
                println!(
                    "SenkuStudio - native SenkuDB workspace\n\n\
                     Usage: senku-studio [--db <path>] [--ephemeral]\n\n\
                     --db <path>    database file (default senkustudio.db)\n\
                     --ephemeral    use a throw-away database\n\
                     -h, --help     show this help"
                );
                return Ok(None);
            }
            other => return Err(format!("unknown option '{other}'")),
        }
    }
    Ok(Some(options))
}

fn main() -> eframe::Result<()> {
    let options = match parse_args() {
        Ok(Some(options)) => options,
        Ok(None) => return Ok(()),
        Err(err) => {
            eprintln!("error: {err}");
            std::process::exit(2);
        }
    };

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("SenkuStudio - SenkuDB")
            .with_inner_size([1360.0, 860.0])
            .with_min_inner_size([1040.0, 680.0])
            .with_icon(app_icon()),
        ..Default::default()
    };

    eframe::run_native(
        "SenkuStudio",
        native_options,
        Box::new(move |cc| Ok(Box::new(StudioApp::new(cc, options)))),
    )
}

/// A small procedurally drawn application icon (no asset files required).
fn app_icon() -> Arc<egui::IconData> {
    let size = 32usize;
    let mut rgba = vec![0u8; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            let i = (y * size + x) * 4;
            let border = x < 3 || y < 3 || x >= size - 3 || y >= size - 3;
            let bar = (8..24).contains(&x) && matches!(y, 9..=11 | 15..=17 | 21..=23);
            let color = if border || bar {
                [94, 234, 212, 255]
            } else {
                [13, 17, 23, 255]
            };
            rgba[i..i + 4].copy_from_slice(&color);
        }
    }
    Arc::new(egui::IconData {
        rgba,
        width: size as u32,
        height: size as u32,
    })
}
