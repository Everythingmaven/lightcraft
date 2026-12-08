use std::ffi::OsStr;
use std::io;
use std::path::{Component, Path, PathBuf};

pub fn file_name(name: &str) -> Result<&str, &'static str> {
    let mut components = Path::new(name).components();
    if name.is_empty()
        || name.trim() != name
        || name.starts_with('.')
        || name.contains(['/', '\\'])
        || name.chars().any(char::is_control)
        || !matches!(components.next(), Some(Component::Normal(_)))
        || components.next().is_some()
    {
        return Err("Enter a file name without a folder, leading dot, or control characters.");
    }
    Ok(name)
}

pub fn writable_path(root: &Path, path: &Path) -> io::Result<PathBuf> {
    let name = path.file_name().and_then(OsStr::to_str).and_then(|name| file_name(name).ok());
    let parent = path.parent().map(Path::canonicalize).transpose()?;
    match (parent, name) {
        (Some(parent), Some(name)) if parent.starts_with(root) => {
            let target = parent.join(name);
            match target.symlink_metadata() {
                Ok(metadata) if metadata.is_file() => Ok(target),
                Ok(_) => Err(io::Error::new(io::ErrorKind::InvalidInput, "The destination is not a regular file.")),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(target),
                Err(error) => Err(error),
            }
        }
        _ => Err(io::Error::new(io::ErrorKind::PermissionDenied, "Choose a file in LightCraft Photos.")),
    }
}

pub fn workspace_files(root: &Path, extensions: &[String]) -> io::Result<Vec<String>> {
    let mut files = Vec::new();
    for entry in root.read_dir()? {
        let entry = entry?;
        match entry.file_type() {
            Ok(kind) if kind.is_file() => {}
            Ok(_) => continue,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        }
        let Ok(name) = entry.file_name().into_string() else { continue };
        if file_name(&name).is_err() {
            continue;
        }
        if !extensions.is_empty()
            && !extensions.iter().any(|ext| ext == "*")
            && !Path::new(&name)
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| extensions.iter().any(|allowed| allowed.eq_ignore_ascii_case(ext)))
        {
            continue;
        }
        files.push(name);
    }
    files.sort_unstable();
    Ok(files)
}

pub fn with_save_extension(name: &str, extension: &str) -> String {
    let current = Path::new(name).extension().and_then(|ext| ext.to_str());
    if extension.is_empty() || current.is_some_and(|ext| ext.eq_ignore_ascii_case(extension)) {
        name.to_owned()
    } else {
        format!("{}.{extension}", name.trim_end_matches('.'))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_destination_before_overwrite_confirmation() {
        assert_eq!(with_save_extension("edit", "lcpreset"), "edit.lcpreset");
        assert_eq!(with_save_extension("edit.LCPRESET", "lcpreset"), "edit.LCPRESET");
        assert_eq!(with_save_extension("edit.", "lcpreset"), "edit.lcpreset");
        assert_eq!(with_save_extension("edit.txt", ""), "edit.txt");
    }

    #[test]
    fn accepts_names_with_spaces_and_unicode() {
        assert_eq!(file_name("Lagos at dusk.lcpreset"), Ok("Lagos at dusk.lcpreset"));
        assert_eq!(file_name("作品.lcpreset"), Ok("作品.lcpreset"));
    }

    #[test]
    fn rejects_paths_and_control_characters() {
        for invalid in ["", " ", ".", "..", ".hidden", "/name", "parent/file", "parent\\file", "file\nname", "file "] {
            assert!(file_name(invalid).is_err(), "{invalid:?}");
        }
    }

    #[test]
    fn accepts_a_new_file_in_the_workspace() {
        let root = std::env::current_dir().unwrap().canonicalize().unwrap();
        let file = root.join("new-test-document.lcpreset");
        assert_eq!(writable_path(&root, &file).unwrap(), file);
    }

    #[test]
    fn lists_matching_regular_project_files_in_name_order() {
        let root = std::env::temp_dir().join(format!("lightcraft-photo-list-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        for name in ["Z.lcpreset", "A.LCPRESET", ".hidden.lcpreset", "clip.mp4"] {
            std::fs::write(root.join(name), b"fixture").unwrap();
        }
        std::fs::create_dir(root.join("nested.lcpreset")).unwrap();
        let projects = workspace_files(&root, &["lcpreset".into()]).unwrap();
        let media = workspace_files(&root, &["mp4".into()]).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(projects, ["A.LCPRESET", "Z.lcpreset"]);
        assert_eq!(media, ["clip.mp4"]);
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlinks_to_files_and_directories() {
        let fixture = std::env::temp_dir().join(format!("lightcraft-photo-paths-{}", std::process::id()));
        std::fs::create_dir(&fixture).unwrap();
        let projects = fixture.join("projects");
        std::fs::create_dir(&projects).unwrap();
        let root = projects.canonicalize().unwrap();
        let original = fixture.join("original.lcpreset");
        std::fs::write(&original, b"unchanged").unwrap();
        let file_link = root.join("linked.lcpreset");
        let dir_link = root.join("linked-folder");
        std::os::unix::fs::symlink(&original, &file_link).unwrap();
        std::os::unix::fs::symlink(&fixture, &dir_link).unwrap();

        let file_result = writable_path(&root, &file_link);
        let directory_result = writable_path(&root, &dir_link.join("new.lcpreset"));
        assert_eq!(std::fs::read(&original).unwrap(), b"unchanged");
        std::fs::remove_dir_all(&fixture).unwrap();
        assert_eq!(file_result.unwrap_err().kind(), io::ErrorKind::InvalidInput);
        assert_eq!(directory_result.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn refuses_a_path_outside_the_workspace() {
        let root = std::env::current_dir().unwrap().canonicalize().unwrap();
        let outside = root.parent().unwrap().join("outside.lcpreset");
        assert_eq!(writable_path(&root, &outside).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    }
}
