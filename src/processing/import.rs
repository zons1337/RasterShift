use std::{
    fs, io,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use super::CancelToken;
use crate::{conversion, errors::ConvertError, models::SourceInfo};

const CHUNK_SIZE: usize = 64;
const CHUNK_INTERVAL: Duration = Duration::from_millis(120);
const MAX_FOLDER_DEPTH: usize = 32;

#[derive(Debug)]
pub struct ImportedFile {
    pub path: PathBuf,
    pub source: Result<SourceInfo, ConvertError>,
}

#[derive(Debug)]
pub enum ImportEvent {
    Files(Vec<ImportedFile>),
    Completed { skipped: usize },
}

#[derive(Debug)]
pub struct ImportHandle {
    cancel: CancelToken,
}

impl ImportHandle {
    pub fn cancel(&self) {
        self.cancel.cancel();
    }
}

struct Importer<F> {
    cancel: CancelToken,
    include_subfolders: bool,
    pending: Vec<ImportedFile>,
    last_flush: Instant,
    skipped: usize,
    sink: F,
}

pub fn start_import(
    paths: Vec<PathBuf>,
    include_subfolders: bool,
    sink: impl Fn(ImportEvent) + Send + 'static,
) -> io::Result<ImportHandle> {
    let cancel = CancelToken::default();
    let token = cancel.clone();
    thread::Builder::new()
        .name("import".into())
        .spawn(move || {
            let mut importer = Importer {
                cancel: token,
                include_subfolders,
                pending: Vec::new(),
                last_flush: Instant::now(),
                skipped: 0,
                sink,
            };
            for path in paths {
                if path.is_dir() {
                    importer.add_folder(&path, 0);
                } else {
                    importer.add_file(path, true);
                }
            }
            importer.finish();
        })?;
    Ok(ImportHandle { cancel })
}

impl<F: Fn(ImportEvent)> Importer<F> {
    fn add_folder(&mut self, folder: &Path, depth: usize) {
        let Ok(entries) = fs::read_dir(folder) else {
            self.skipped += 1;
            return;
        };
        let mut files = Vec::new();
        let mut folders = Vec::new();
        for entry in entries.flatten() {
            match entry.file_type() {
                Ok(kind) if kind.is_file() => files.push(entry.path()),
                Ok(kind) if kind.is_dir() => folders.push(entry.path()),
                _ => {}
            }
        }
        files.sort();
        folders.sort();
        for file in files {
            if self.cancel.is_cancelled() {
                return;
            }
            let expected = has_image_extension(&file);
            self.add_file(file, expected);
        }
        if self.include_subfolders && depth < MAX_FOLDER_DEPTH {
            for folder in folders {
                if self.cancel.is_cancelled() {
                    return;
                }
                self.add_folder(&folder, depth + 1);
            }
        }
    }

    fn add_file(&mut self, path: PathBuf, report_unsupported: bool) {
        match conversion::probe(&path) {
            Err(ConvertError::UnsupportedFormat) => self.skipped += usize::from(report_unsupported),
            source => self.pending.push(ImportedFile { path, source }),
        }
        if self.pending.len() >= CHUNK_SIZE || self.last_flush.elapsed() >= CHUNK_INTERVAL {
            self.flush();
        }
    }

    fn flush(&mut self) {
        if !self.pending.is_empty() && !self.cancel.is_cancelled() {
            (self.sink)(ImportEvent::Files(std::mem::take(&mut self.pending)));
        }
        self.last_flush = Instant::now();
    }

    fn finish(mut self) {
        self.flush();
        (self.sink)(ImportEvent::Completed {
            skipped: self.skipped,
        });
    }
}

fn has_image_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            ["png", "jpg", "jpeg", "webp", "bmp"]
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
}
