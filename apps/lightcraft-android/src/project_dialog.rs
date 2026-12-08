use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};

use eframe::egui;

use lightcraft_ui_egui::i18n::tr;
use lightcraft_ui_egui::pick::{PickKind, PickRequest, Picker};

use crate::files_bridge::FilesOpen;
use crate::project_paths::{file_name, with_save_extension, workspace_files, writable_path};

pub struct ProjectDialog {
    root: PathBuf,
    requests: Receiver<(PickRequest, Sender<Vec<String>>)>,
    active: Option<Selection>,
    android_open: Option<FilesOpen>,
    files_error: Option<String>,
}

struct Selection {
    title: String,
    reply: Sender<Vec<String>>,
    kind: SelectionKind,
}

enum SelectionKind {
    Problem(String),
    Open { files: Vec<String>, selected: BTreeSet<String>, multiple: bool, extensions: Vec<String> },
    Save { name: String, replacement: Option<String>, extension: String, error: Option<String> },
    Folder,
}

impl ProjectDialog {
    pub fn new(root: PathBuf) -> (Self, Picker) {
        let (sender, requests) = mpsc::channel();
        let show = Box::new(move |request: PickRequest| {
            let (reply, result) = mpsc::channel();
            sender.send((request, reply)).map_err(|_| "The LightCraft file browser is closed.".to_owned())?;
            Ok(result)
        });
        (Self { root, requests, active: None, android_open: None, files_error: None }, show)
    }

    pub fn show(&mut self, ctx: &egui::Context) {
        if let Some(pending) = self.android_open.as_ref() {
            let Some(result) = pending.poll() else {
                ctx.request_repaint_after(std::time::Duration::from_millis(150));
                return;
            };
            let tree = pending.is_tree();
            self.android_open = None;
            match result {
                Ok(paths) if tree => {
                    if !paths.is_empty()
                        && let Some(Selection { kind: SelectionKind::Open { files, selected, .. }, .. }) = self.active.as_mut()
                    {
                        *files = paths;
                        selected.clear();
                    }
                    ctx.request_repaint();
                }
                Ok(paths) => {
                    if let Some(active) = self.active.take() {
                        let _ = active.reply.send(paths);
                    }
                    ctx.request_repaint();
                    return;
                }
                Err(error) => self.files_error = Some(error.to_string()),
            }
        }

        if self.active.is_none()
            && let Ok((request, reply)) = self.requests.try_recv()
        {
            let title = request.title.unwrap_or_else(|| tr("LightCraft Photos").to_owned());
            let extensions = request.filter.map(|(_, exts)| exts).unwrap_or_default();
            let kind = match request.kind {
                PickKind::Files | PickKind::File => {
                    let extensions: Vec<String> = extensions.iter().map(ToString::to_string).collect();
                    self.open_selection(&extensions, request.kind == PickKind::Files)
                }
                PickKind::Save => {
                    let extension = extensions.first().copied().unwrap_or_default().to_owned();
                    Ok(save_selection(request.file_name.unwrap_or_default(), extension))
                }
                PickKind::Folder => Ok(SelectionKind::Folder),
            };
            let kind = kind.unwrap_or_else(|error| SelectionKind::Problem(format!("Could not read Photos: {error}")));
            self.files_error = None;
            self.active = Some(Selection { title, reply, kind });
        }
        let Some(selection) = self.active.as_mut() else { return };
        let width = (ctx.content_rect().width() - 32.0).clamp(120.0, 440.0);
        let height = (ctx.content_rect().height() - 150.0).max(64.0);
        let mut launch = None;
        let dialog = egui::Modal::new(egui::Id::unique("android-project-dialog")).show(ctx, |ui| {
            ui.set_width(width);
            ui.heading(&selection.title);
            let mut answer = None;
            match &mut selection.kind {
                SelectionKind::Problem(error) => {
                    ui.label(error.as_str());
                }
                SelectionKind::Open { files, selected, multiple, extensions } => {
                    if ui.button("Browse Android Files…").clicked() {
                        launch = Some((false, *multiple, extensions.clone()));
                    }
                    if ui.button("Import Android folder…").clicked() {
                        launch = Some((true, *multiple, extensions.clone()));
                    }
                    if let Some(error) = self.files_error.as_deref() {
                        ui.label(error);
                    }
                    if files.is_empty() {
                        ui.label("This folder has no matching files.");
                    }
                    let row_height = ui.spacing().interact_size.y;
                    egui::ScrollArea::vertical().max_height(height).show_rows(ui, row_height, files.len(), |ui, rows| {
                        for name in files.get(rows).unwrap_or_default() {
                            let label = Path::new(name).file_name().and_then(|name| name.to_str()).unwrap_or(name);
                            let button = egui::Button::selectable(selected.contains(name), label).truncate();
                            if ui.add(button).on_hover_text(name.as_str()).clicked() {
                                if !*multiple {
                                    selected.clear();
                                }
                                if !selected.remove(name) {
                                    selected.insert(name.clone());
                                }
                            }
                        }
                    });
                    if ui.add_enabled(!selected.is_empty(), egui::Button::new(tr("Open"))).clicked() {
                        answer = Some(selected.iter().map(|name| self.root.join(name).to_string_lossy().into_owned()).collect());
                    }
                }
                SelectionKind::Save { name, replacement, extension, error } => {
                    if ui.text_edit_singleline(name).changed() {
                        *replacement = None;
                        *error = None;
                    }
                    let normalized = with_save_extension(name, extension);
                    let target = file_name(name).and_then(|_| file_name(&normalized)).map(|name| self.root.join(name));
                    if ui.button("Save to Android Files…").clicked() {
                        match crate::files_bridge::provider_save_path(&self.root, &normalized) {
                            Ok(path) => answer = Some(vec![path.to_string_lossy().into_owned()]),
                            Err(problem) => *error = Some(problem.to_string()),
                        }
                    }
                    match target {
                        Ok(path) => {
                            let replacing = replacement.as_deref() == Some(name.as_str());
                            if replacing {
                                ui.label("Replace the existing file?");
                            }
                            if ui.button(if replacing { tr("Replace") } else { tr("Save") }).clicked() {
                                match writable_path(&self.root, &path) {
                                    Ok(path) if path.exists() && !replacing => *replacement = Some(name.clone()),
                                    Ok(path) => answer = Some(vec![path.to_string_lossy().into_owned()]),
                                    Err(problem) => *error = Some(problem.to_string()),
                                }
                            }
                        }
                        Err(message) => {
                            ui.label(message);
                        }
                    }
                    if let Some(message) = error {
                        ui.label(message.as_str());
                    }
                }
                SelectionKind::Folder => {
                    if ui.button(tr("Use Photos folder")).clicked() {
                        answer = Some(vec![self.root.to_string_lossy().into_owned()]);
                    }
                }
            }
            crate::files_bridge::copy_tool(ui, &self.root);
            let cancelled = ui.button(tr("Cancel")).clicked();
            (answer, cancelled)
        });
        if let Some((tree, multiple, extensions)) = launch {
            let pending = if tree { FilesOpen::start_tree(&self.root, extensions) } else { FilesOpen::start(&self.root, multiple, extensions) };
            match pending {
                Ok(pending) => {
                    self.android_open = Some(pending);
                    ctx.request_repaint_after(std::time::Duration::from_millis(150));
                }
                Err(error) => self.files_error = Some(error.to_string()),
            }
            return;
        }
        let closed = dialog.should_close();
        let (answer, cancelled) = dialog.inner;
        if (answer.is_some() || cancelled || closed)
            && let Some(active) = self.active.take()
        {
            let _ = active.reply.send(answer.unwrap_or_default());
            ctx.request_repaint();
        }
    }

    fn open_selection(&self, extensions: &[String], multiple: bool) -> std::io::Result<SelectionKind> {
        let mut files = workspace_files(&self.root, extensions)?;
        files.extend(
            crate::files_bridge::recovery_files(&self.root).into_iter().filter(|name| crate::files_bridge::matches_extension(name, extensions)),
        );
        Ok(SelectionKind::Open { files, selected: BTreeSet::new(), multiple, extensions: extensions.to_vec() })
    }
}

fn save_selection(suggested: String, extension: String) -> SelectionKind {
    let name = Path::new(&suggested).file_name().and_then(|name| name.to_str()).unwrap_or_default().to_owned();
    SelectionKind::Save { name, replacement: None, extension, error: None }
}
