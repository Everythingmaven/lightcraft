use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static NEXT: AtomicU64 = AtomicU64::new(0);

/// The Android activity observes an atomically published request and replies with local paths.
pub struct FilesOpen {
    imports: PathBuf,
    answer: PathBuf,
    extensions: Vec<String>,
    started: Instant,
    tree: bool,
}

impl FilesOpen {
    pub fn start(root: &Path, multiple: bool, extensions: Vec<String>) -> io::Result<Self> {
        Self::request(root, if multiple { "many" } else { "one" }, extensions)
    }

    pub fn start_tree(root: &Path, extensions: Vec<String>) -> io::Result<Self> {
        Self::request(root, "tree", extensions)
    }

    fn request(root: &Path, operation: &str, extensions: Vec<String>) -> io::Result<Self> {
        let (mailbox, id) = publish_request(root, operation)?;
        Ok(Self {
            imports: root.join(".imports").join(&id),
            answer: mailbox.join(format!("{id}.result")),
            extensions,
            started: Instant::now(),
            tree: operation == "tree",
        })
    }

    pub fn is_tree(&self) -> bool {
        self.tree
    }

    pub fn poll(&self) -> Option<io::Result<Vec<String>>> {
        let response = match fs::read_to_string(&self.answer) {
            Ok(response) => response,
            Err(error) if error.kind() == io::ErrorKind::NotFound && self.started.elapsed() < Duration::from_secs(1800) => return None,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Some(Err(io::Error::other("Android Files did not return a result"))),
            Err(error) => return Some(Err(error)),
        };
        let _ = fs::remove_file(&self.answer);
        if response.is_empty() {
            return Some(Ok(Vec::new()));
        }
        Some(self.selected_paths(&response))
    }

    fn selected_paths(&self, response: &str) -> io::Result<Vec<String>> {
        let root = self.imports.canonicalize()?;
        let allowed = |path: &Path| {
            self.extensions.is_empty()
                || self.extensions.iter().any(|ext| ext == "*")
                || path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| self.extensions.iter().any(|allowed| allowed.eq_ignore_ascii_case(ext)))
        };
        let mut files = Vec::new();
        for line in response.lines().take(if self.tree { 2048 } else { 128 }) {
            let path = Path::new(line).canonicalize()?;
            if !path.starts_with(&root) || !path.is_file() {
                return Err(io::Error::other("Android Files returned a path outside the import directory"));
            }
            if allowed(&path)
                && let Some(path) = path.to_str()
            {
                files.push(path.to_owned());
            }
        }
        if files.is_empty() {
            return Err(io::Error::other("None of the selected files match the expected file type"));
        }
        if self.tree {
            files.sort_unstable();
        }
        Ok(files)
    }
}

fn publish_request(root: &Path, operation: &str) -> io::Result<(PathBuf, String)> {
    let folder = root
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| matches!(*s, "Projects" | "Photos"))
        .ok_or_else(|| io::Error::other("Invalid Android workspace folder"))?;
    let mailbox = root.parent().ok_or_else(|| io::Error::other("Missing Android files directory"))?.join("AndroidFiles");
    fs::create_dir_all(&mailbox)?;
    let id = request_id()?;
    let request = mailbox.join(format!("{id}.tmp"));
    let result = fs::write(&request, format!("{id}\n{folder}\n{operation}\n")).and_then(|()| fs::hard_link(&request, mailbox.join("request")));
    let _ = fs::remove_file(request);
    result?;
    Ok((mailbox, id))
}

const EXPORTS: &str = "Android Exports";
const PENDING: &str = ".provider-save";
const COMPLETED: &str = ".provider-output";

fn request_id() -> io::Result<String> {
    let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).map_err(io::Error::other)?.as_nanos();
    Ok(format!("{timestamp:x}-{:x}-{:x}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)))
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('.') && !name.contains(['/', '\\']) && !name.chars().any(char::is_control)
}

pub fn provider_save_path(root: &Path, name: &str) -> io::Result<PathBuf> {
    if !valid_name(name) {
        return Err(io::Error::other("Enter a valid filename"));
    }
    prepare_output(root, name).map(|directory| directory.join(name))
}

pub fn provider_export_dir(root: &Path) -> io::Result<PathBuf> {
    prepare_output(root, "").and_then(|directory| {
        fs::rename(directory.join(PENDING), directory.join(".provider-folder"))?;
        Ok(directory)
    })
}

fn prepare_output(root: &Path, expected: &str) -> io::Result<PathBuf> {
    let parent = root.join(EXPORTS);
    fs::create_dir_all(&parent)?;
    let directory = parent.join(request_id()?);
    fs::create_dir(&directory)?;
    fs::write(directory.join(PENDING), expected)?;
    Ok(directory)
}

/// Call after an existing encoder has successfully closed or atomically committed its output.
pub fn provider_save_finished(path: &Path) -> io::Result<()> {
    let Some(directory) = path.parent() else { return Ok(()) };
    let Some(exports) = directory.parent() else { return Ok(()) };
    if exports.file_name().and_then(|name| name.to_str()) != Some(EXPORTS) {
        return Ok(());
    }
    let Some(root) = exports.parent() else { return Ok(()) };
    let marker = directory.join(PENDING);
    let expected = match fs::read_to_string(&marker) {
        Ok(name) => name,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let completed = match fs::read_to_string(directory.join(COMPLETED)) {
                Ok(name) => name,
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
                Err(error) => return Err(error),
            };
            if path.file_name().and_then(|name| name.to_str()) == Some(completed.as_str()) {
                deliver_to_files(
                    root,
                    path.strip_prefix(root)
                        .map_err(io::Error::other)?
                        .to_str()
                        .ok_or_else(|| io::Error::other("The output path is not valid Unicode"))?,
                    "save",
                )?;
            }
            return Ok(());
        }
        Err(error) => return Err(error),
    };
    // Several native save commands append an extension to a name without one.
    if expected != "*"
        && path.file_name().and_then(|name| name.to_str()) != Some(expected.as_str())
        && !(Path::new(&expected).extension().is_none() && path.file_stem().and_then(|name| name.to_str()) == Some(expected.as_str()))
    {
        return Ok(());
    }
    let relative = path.strip_prefix(root).map_err(io::Error::other)?;
    let name = relative.to_str().ok_or_else(|| io::Error::other("The output path is not valid Unicode"))?;
    let filename = path.file_name().and_then(|name| name.to_str()).ok_or_else(|| io::Error::other("The output name is not valid Unicode"))?;
    let claimed = directory.join(".provider-save-claimed");
    fs::rename(&marker, &claimed)?;
    if let Err(error) = fs::write(directory.join(COMPLETED), filename) {
        let _ = fs::rename(claimed, marker);
        return Err(io::Error::other(format!("Saved locally at {}. Could not record the output: {error}", path.display())));
    }
    if let Err(error) = deliver_to_files(root, name, "save") {
        let _ = fs::rename(claimed, marker);
        return Err(io::Error::other(format!("Saved locally at {}. Android Files could not open: {error}", path.display())));
    }
    let _ = fs::remove_file(claimed);
    Ok(())
}

pub fn provider_export_finished(directory: &Path) -> io::Result<()> {
    let marker = directory.join(".provider-folder");
    if !marker.is_file() {
        return Ok(());
    }
    let exports = directory.parent().ok_or_else(|| io::Error::other("Missing export workspace"))?;
    let root = exports.parent().ok_or_else(|| io::Error::other("Missing export workspace root"))?;
    let id = directory.file_name().and_then(|name| name.to_str()).ok_or_else(|| io::Error::other("Invalid export directory"))?;
    fs::write(directory.join(".provider-folder-output"), [])?;
    publish_request(root, &format!("publish-folder\n{id}"))
        .map_err(|error| io::Error::other(format!("Saved locally at {}. Android Files could not open: {error}", directory.display())))?;
    fs::remove_file(marker)
}

fn copy_to_files(root: &Path, name: &str) -> io::Result<()> {
    deliver_to_files(root, name, "copy")
}

fn deliver_to_files(root: &Path, name: &str, operation: &str) -> io::Result<()> {
    let mut parts = name.split('/');
    let valid = match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(name), None, None, None) => valid_name(name),
        (Some(EXPORTS), Some(id), Some(name), None) => !id.is_empty() && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') && valid_name(name),
        _ => false,
    };
    let path = root.join(name);
    if !valid || !path.symlink_metadata()?.is_file() || path.canonicalize()? != root.canonicalize()?.join(name) {
        return Err(io::Error::other("Select a regular workspace file"));
    }
    publish_request(root, &format!("{operation}\n{name}"))?;
    Ok(())
}

#[cfg(target_os = "android")]
pub fn recovery_files(root: &Path) -> Vec<String> {
    let mut names = Vec::new();
    if let Ok(directories) = fs::read_dir(root.join(EXPORTS)) {
        for directory in directories.filter_map(Result::ok).take(256) {
            if !directory.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            let Ok(name) = fs::read_to_string(directory.path().join(COMPLETED)) else { continue };
            let Ok(id) = directory.file_name().into_string() else { continue };
            if valid_name(&name) && directory.path().join(&name).symlink_metadata().is_ok_and(|meta| meta.is_file()) {
                names.push(format!("{EXPORTS}/{id}/{name}"));
            }
        }
    }
    names.sort_unstable();
    names
}

#[cfg(target_os = "android")]
pub fn matches_extension(name: &str, allowed: &[String]) -> bool {
    allowed.is_empty()
        || allowed.iter().any(|extension| extension == "*")
        || Path::new(name)
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| allowed.iter().any(|candidate| extension.eq_ignore_ascii_case(candidate)))
}

#[cfg(target_os = "android")]
pub fn copy_tool(ui: &mut eframe::egui::Ui, root: &Path) {
    use eframe::egui;
    ui.collapsing("Copy a workspace file to Android Files", |ui| {
        let key = ui.scope_id().with(("workspace-copy", root));
        if let Ok(directories) = fs::read_dir(root.join(EXPORTS)) {
            for directory in directories.filter_map(Result::ok).take(256) {
                if !directory.path().join(".provider-folder-output").is_file() {
                    continue;
                }
                let Ok(id) = directory.file_name().into_string() else { continue };
                if ui.button(format!("Copy export folder {id}…")).clicked()
                    && let Err(error) = publish_request(root, &format!("publish-folder\n{id}"))
                {
                    ui.label(error.to_string());
                }
            }
        }

        let mut listing = ui.ctx().data_mut(|data| data.get_temp::<Vec<String>>(key));
        if listing.is_none() || ui.small_button("Refresh files").clicked() {
            match fs::read_dir(root) {
                Ok(entries) => {
                    let mut names: Vec<_> = entries
                        .filter_map(Result::ok)
                        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
                        .filter_map(|entry| entry.file_name().into_string().ok())
                        .filter(|name| !name.starts_with('.') && !name.chars().any(char::is_control))
                        .collect();
                    names.extend(recovery_files(root));
                    names.sort_unstable();
                    ui.ctx().data_mut(|data| data.insert_temp(key, names.clone()));
                    listing = Some(names);
                }
                Err(error) => {
                    ui.label(error.to_string());
                }
            }
        }
        if let Some(files) = listing.as_deref() {
            if files.is_empty() {
                ui.label("Save a file in this workspace first.");
            }
            let height = ui.spacing().interact_size.y;
            egui::ScrollArea::vertical().id_salt("copy-file-list").max_height(100.0).show_rows(ui, height, files.len(), |ui, rows| {
                for name in files.get(rows).unwrap_or_default() {
                    let label = Path::new(name).file_name().and_then(|name| name.to_str()).unwrap_or(name);
                    if ui.add(egui::Button::new(label).truncate()).on_hover_text(name).clicked() {
                        let message = copy_to_files(root, name).err().map(|error| error.to_string());
                        ui.ctx().data_mut(|data| data.insert_temp(key.with("error"), message));
                    }
                }
            });
        }
        if let Some(Some(error)) = ui.ctx().data_mut(|data| data.get_temp::<Option<String>>(key.with("error"))) {
            ui.label(error);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_and_answer_preserve_case_and_reject_unrelated_paths() {
        let base = std::env::temp_dir().join(format!("artcraft-files-test-{}", std::process::id()));
        let root = base.join("Projects");
        fs::create_dir_all(&root).unwrap();
        let pending = FilesOpen::start(&root, false, vec!["pcraft".into()]).unwrap();
        let request = fs::read_to_string(base.join("AndroidFiles/request")).unwrap();
        fs::remove_file(base.join("AndroidFiles/request")).unwrap();
        assert!(request.ends_with("\nProjects\none\n"));
        assert!(pending.poll().is_none());
        fs::create_dir_all(&pending.imports).unwrap();
        let selected = pending.imports.join("Spring.PCRAFT");
        fs::write(&selected, b"project").unwrap();
        assert!(pending.selected_paths(root.to_str().unwrap()).is_err());
        let unsupported = pending.imports.join("wrong.txt");
        fs::write(&unsupported, []).unwrap();
        assert!(pending.selected_paths(unsupported.to_str().unwrap()).is_err());
        fs::write(&pending.answer, []).unwrap();
        assert!(pending.poll().unwrap().unwrap().is_empty());
        fs::write(&pending.answer, selected.to_str().unwrap()).unwrap();
        assert_eq!(pending.poll().unwrap().unwrap(), [selected.canonicalize().unwrap().to_str().unwrap()]);
        fs::write(root.join("Finished.png"), b"export").unwrap();
        assert!(copy_to_files(&root, "../bad.png").is_err());
        copy_to_files(&root, "Finished.png").unwrap();
        let request = fs::read_to_string(base.join("AndroidFiles/request")).unwrap();
        fs::remove_file(base.join("AndroidFiles/request")).unwrap();
        assert!(request.ends_with("\nProjects\ncopy\nFinished.png\n"));
        let tree = FilesOpen::start_tree(&root, vec!["pcraft".into()]).unwrap();
        assert!(tree.is_tree());
        let nested = tree.imports.join("nested");
        fs::create_dir_all(&nested).unwrap();
        let path = nested.join("project.pcraft");
        fs::write(&path, b"project").unwrap();
        fs::write(&tree.answer, path.to_str().unwrap()).unwrap();
        assert_eq!(tree.poll().unwrap().unwrap(), [path.canonicalize().unwrap().to_str().unwrap()]);
        fs::remove_file(base.join("AndroidFiles/request")).unwrap();
        let path = provider_save_path(&root, "output.png").unwrap();
        fs::write(&path, b"latest export").unwrap();
        provider_save_finished(&path).unwrap();
        let request = fs::read_to_string(base.join("AndroidFiles/request")).unwrap();
        assert!(request.contains("\nProjects\nsave\nAndroid Exports/"));
        assert!(request.ends_with("/output.png\n"));
        assert_eq!(fs::read(&path).unwrap(), b"latest export");
        fs::remove_file(base.join("AndroidFiles/request")).unwrap();
        let directory = provider_export_dir(&root).unwrap();
        fs::write(directory.join("frame-001.png"), b"one").unwrap();
        fs::write(directory.join("frame-002.png"), b"two").unwrap();
        provider_export_finished(&directory).unwrap();
        let request = fs::read_to_string(base.join("AndroidFiles/request")).unwrap();
        assert!(request.contains("\nProjects\npublish-folder\n"));
        assert_eq!(fs::read(directory.join("frame-001.png")).unwrap(), b"one");
        assert_eq!(fs::read(directory.join("frame-002.png")).unwrap(), b"two");
        fs::remove_dir_all(base).unwrap();
    }
}
