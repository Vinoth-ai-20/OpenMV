//! Binary entrypoint for OpenQB open-source molecular workbench.

use std::path::PathBuf;

use app_shell::WorkbenchApp;
use tracing_subscriber::EnvFilter;

fn main() -> eframe::Result<()> {
    if std::env::args().any(|a| a == "--version" || a == "-V") {
        println!("openqb {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env().add_directive("info".parse().unwrap()))
        .init();

    let initial_file: Option<PathBuf> = std::env::args_os().nth(1).map(PathBuf::from);

    let mut wgpu_options = eframe::egui_wgpu::WgpuConfiguration::default();
    wgpu_options.surface.present_mode = eframe::wgpu::PresentMode::AutoVsync;
    wgpu_options.surface.desired_maximum_frame_latency = Some(1);

    let native_options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("OpenQB - Open Molecular Workbench")
            .with_inner_size([1440.0, 900.0]),
        wgpu_options,
        depth_buffer: 32,
        ..Default::default()
    };

    eframe::run_native(
        "OpenQB - Open Molecular Workbench",
        native_options,
        Box::new(move |cc| Ok(Box::new(WorkbenchApp::new(cc, initial_file.as_deref())))),
    )
}
