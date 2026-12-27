//! The files behind the page: what is open, and reading, writing and
//! finding others. Only templates and data, by extension, so that the page
//! cannot be talked into touching anything else.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

const TEMPLATE: &str = "plyt";
const DATA: &str = "json";

/// Entries listed per folder; a folder with more is not where reports are.
const MAX_ENTRIES: usize = 2000;

pub struct Session {
    pub template_path: PathBuf,
    pub data_path: PathBuf,
    /// Whether the page is allowed to write files.
    pub writable: bool,
}

impl Session {
    pub fn new(template: PathBuf, data: PathBuf, writable: bool) -> Session {
        Session {
            template_path: template,
            data_path: data,
            writable,
        }
    }

    /// Where a template's `file:` paths start from.
    pub fn base(&self) -> PathBuf {
        let parent = self.template_path.parent().unwrap_or(Path::new("."));
        parent.to_path_buf()
    }

    pub fn read(&self) -> Result<(String, String), String> {
        Ok((read(&self.template_path)?, read(&self.data_path)?))
    }

    pub fn describe(&self) -> Result<Value, String> {
        let (template, data) = self.read()?;
        Ok(json!({
            "template": template,
            "data": data,
            "path": shown(&self.template_path),
            "dataPath": shown(&self.data_path),
            "writable": self.writable,
        }))
    }

    /// Open another template, with the data beside it under the same name.
    /// Without one, the data already open stays.
    pub fn open(&mut self, path: &str) -> Result<(), String> {
        let path = PathBuf::from(path);
        match extension(&path).as_deref() {
            Some(TEMPLATE) => {
                read(&path)?;
                let beside = path.with_extension(DATA);
                if beside.is_file() {
                    self.data_path = beside;
                }
                self.template_path = path;
            }
            Some(DATA) => {
                read(&path)?;
                self.data_path = path;
            }
            _ => return Err("only .plyt and .json files can be opened".into()),
        }
        Ok(())
    }

    /// Write the two texts, to where they were opened or to a new place.
    /// Saving as a new template keeps its data beside it, under its name.
    pub fn write(&mut self, template: &str, data: &str, path: Option<&str>) -> Result<(), String> {
        if !self.writable {
            return Err("this studio was started read-only; restart it with --write".into());
        }
        if let Some(path) = path {
            let mut path = PathBuf::from(path);
            if extension(&path).as_deref() != Some(TEMPLATE) {
                // Appended, not replaced: `fattura.2026` keeps its year.
                let mut name = path.into_os_string();
                name.push(".plyt");
                path = name.into();
            }
            write(&path, template)?;
            self.data_path = path.with_extension(DATA);
            self.template_path = path;
        } else {
            write(&self.template_path, template)?;
        }
        write(&self.data_path, data)
    }
}

/// The folders and report files of a directory, for the page's file dialog.
pub fn list(dir: &str) -> Result<Value, String> {
    let dir = std::fs::canonicalize(dir).map_err(|e| format!("{dir}: {e}"))?;
    let entries = std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", shown(&dir)))?;
    let (mut folders, mut files) = (Vec::new(), Vec::new());
    for entry in entries.flatten().take(MAX_ENTRIES) {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name.starts_with('$') {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            folders.push(json!({ "name": name, "path": shown(&path) }));
        } else if matches!(extension(&path).as_deref(), Some(TEMPLATE | DATA)) {
            files.push(json!({ "name": name, "path": shown(&path) }));
        }
    }
    for l in [&mut folders, &mut files] {
        l.sort_by_key(|v| v["name"].as_str().unwrap_or_default().to_lowercase());
    }
    Ok(json!({
        "dir": shown(&dir),
        "parent": dir.parent().map(shown),
        "separator": std::path::MAIN_SEPARATOR.to_string(),
        "folders": folders,
        "files": files,
    }))
}

fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", shown(path)))
}

/// Written beside the file and then moved over it, so a full disk or a crash
/// halfway leaves the old report and not half of the new one.
fn write(path: &Path, text: &str) -> Result<(), String> {
    let mut partial = path.as_os_str().to_owned();
    partial.push(".partial");
    let partial = PathBuf::from(partial);
    std::fs::write(&partial, text.as_bytes())
        .and_then(|()| std::fs::rename(&partial, path))
        .map_err(|e| {
            let _ = std::fs::remove_file(&partial);
            format!("{}: {e}", shown(path))
        })
}

fn extension(path: &Path) -> Option<String> {
    Some(path.extension()?.to_str()?.to_ascii_lowercase())
}

/// Windows' `canonicalize` answers `\\?\C:\…`, which nobody types.
fn shown(path: impl AsRef<Path>) -> String {
    let s = path.as_ref().display().to_string();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => rest.to_string(),
        _ => s,
    }
}
