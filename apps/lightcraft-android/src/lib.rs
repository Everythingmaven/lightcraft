#![cfg(target_os = "android")]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

use lightcraft_engine::Session;
use lightcraft_ui_egui::panels::{empty_library, library_problem::LibraryProblem};
use lightcraft_ui_egui::{LightcraftApp, Services};
use winit::platform::android::activity::AndroidApp;

use eframe::egui;

mod files_bridge;
mod project_dialog;
mod project_paths;

struct Workstation {
    app: LightcraftApp,
    picker: Option<project_dialog::ProjectDialog>,
}

impl eframe::App for Workstation {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.app.logic(ctx);
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        self.app.raw_input_hook(ctx, input);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // Keep the original workspace layout and tool order on narrow windows.
        // Dragging the scrollbar pans the workspace. Pointer drags inside it still go to the editor.
        const WORKSPACE_WIDTH: f32 = lightcraft_ui_egui::window_place::MIN_SIZE[0];
        if ui.available_width() < WORKSPACE_WIDTH {
            ui.scope(|ui| {
                // Reserve room under the status bar for the workspace scroll handle.
                ui.spacing_mut().scroll.floating = false;
                egui::ScrollArea::horizontal()
                    .id_salt("android-workspace")
                    .scroll_source(egui::scroll_area::ScrollSource::SCROLL_BAR)
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(WORKSPACE_WIDTH);
                        self.app.ui(ui);
                    });
            });
        } else {
            self.app.ui(ui);
        }
        if let Some(picker) = self.picker.as_mut() {
            picker.show(ui.ctx());
        }
    }
}

fn write_file(path: &str, bytes: &[u8]) -> Result<(), String> {
    lightcraft_engine::export::write_file(path, bytes)?;
    files_bridge::provider_save_finished(std::path::Path::new(path)).map_err(|error| error.to_string())
}

fn write_new(path: &str, bytes: &[u8]) -> Result<(), String> {
    lightcraft_engine::export::write_file_new(path, bytes)?;
    files_bridge::provider_save_finished(std::path::Path::new(path)).map_err(|error| error.to_string())
}

// android-activity calls this Rust symbol from the NativeActivity thread.
#[allow(unsafe_code, reason = "android-activity requires an unmangled entry symbol")]
#[unsafe(no_mangle)]
fn android_main(activity: AndroidApp) {
    let data_dir = activity.internal_data_path();
    let options = eframe::NativeOptions { android_app: Some(activity), ..Default::default() };

    let result = eframe::run_native(
        "LightCraft",
        options,
        Box::new(move |_cc| {
            let mut session = Session::new().with_fs().with_system_clock();
            let mut services = Services {
                write: Some(Box::new(write_file)),
                write_new: Some(Box::new(write_new)),
                write_shared: Some(std::sync::Arc::new(write_file)),
                ..Default::default()
            };
            let mut picker = None;
            let problem = if let Some(dir) = data_dir {
                let photos = dir.join("Photos");
                std::fs::create_dir_all(&photos)?;
                let photos = photos.canonicalize()?;
                services.local_places = Some(vec![(lightcraft_ui_egui::i18n::tr("Photos").to_owned(), photos.to_string_lossy().into_owned())]);
                let export_root = photos.clone();
                services.android_export_dir = Some(Box::new(move || {
                    files_bridge::provider_export_dir(&export_root).map(|path| path.to_string_lossy().into_owned()).map_err(|e| e.to_string())
                }));
                services.android_export_finished = Some(files_bridge::provider_export_finished);
                let (browser, start) = project_dialog::ProjectDialog::new(photos);
                services.picker = Some(start);
                picker = Some(browser);
                let library = dir.join("Library");
                session.open_library(&library, false).err().map(|error| LibraryProblem::new(library.to_string_lossy(), error.to_string()))
            } else {
                Some(LibraryProblem::new("", "LightCraft could not find its Android data directory."))
            };
            let mut app = LightcraftApp::new(session, services);
            if problem.is_none() {
                empty_library::open_on_empty_library(&mut app);
            }
            app.library_problem = problem;
            Ok(Box::new(Workstation { app, picker }))
        }),
    );

    if let Err(error) = result {
        log::error!("LightCraft Android startup failed: {error}");
    }
}
