//! Memory probe: measures the floor footprint of eframe/egui on this machine.
//!
//! The probe opens a single label, so the number it reports is the cost of
//! the GUI framework (winit + glow + the Windows OpenGL driver) rather than
//! of SenkuStudio itself. It is used to separate "the application is heavy"
//! from "the native GUI stack has a fixed cost" when the resident set is
//! compared with the project budget.
//!
//! Run it with:
//!
//! ```text
//! cargo run --release -p senku-studio --example memory_probe
//! ```

fn main() {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([800.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native("Senku memory probe", options, Box::new(|_cc| Ok(Box::new(Probe))))
        .expect("probe window");
}

struct Probe;

impl eframe::App for Probe {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.label("SenkuDB eframe/egui memory probe");
        });
    }
}
