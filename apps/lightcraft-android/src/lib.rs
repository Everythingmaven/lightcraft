#![cfg(target_os = "android")]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

use lightcraft_engine::Session;
use lightcraft_ui_egui::panels::{empty_library, library_problem::LibraryProblem};
use lightcraft_ui_egui::{LightcraftApp, Services};
use winit::platform::android::activity::AndroidApp;

use eframe::egui;

struct Workstation(LightcraftApp);

impl eframe::App for Workstation {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.0.logic(ctx);
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        self.0.raw_input_hook(ctx, input);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.0.ui(ui);
    }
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
            let problem = if let Some(dir) = data_dir {
                let library = dir.join("Library");
                session.open_library(&library, false).err().map(|error| LibraryProblem::new(library.to_string_lossy(), error.to_string()))
            } else {
                Some(LibraryProblem::new("", "LightCraft could not find its Android data directory."))
            };
            let mut app = LightcraftApp::new(session, Services::default());
            if problem.is_none() {
                empty_library::open_on_empty_library(&mut app);
            }
            app.library_problem = problem;
            Ok(Box::new(Workstation(app)))
        }),
    );

    if let Err(error) = result {
        log::error!("LightCraft Android startup failed: {error}");
    }
}
