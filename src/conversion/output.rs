use std::{
    ffi::{OsStr, OsString},
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use tempfile::{Builder, NamedTempFile};

use crate::{
    errors::{ConvertError, Result},
    models::{Format, OutputDestination, OutputOptions},
    processing::CancelToken,
};

pub const TEMPORARY_PREFIX: &str = ".rastershift-";
const TEMPORARY_SUFFIX: &str = ".tmp";
const WRITE_BLOCK: usize = 1 << 20;
const MAX_NAME_ATTEMPTS: u32 = 10_000;

pub fn sanitize_affix(value: &str) -> String {
    value
        .chars()
        .filter(|character| {
            !character.is_control()
                && !matches!(
                    character,
                    '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'
                )
        })
        .collect()
}

pub fn file_name_preview(stem: &str, options: &OutputOptions, format: Format) -> String {
    format!(
        "{}{stem}{}.{}",
        sanitize_affix(&options.prefix),
        sanitize_affix(&options.suffix),
        format.extension()
    )
}

pub fn resolve_directory(source: &Path, options: &OutputOptions) -> Result<PathBuf> {
    match (options.destination, &options.folder) {
        (OutputDestination::BesideOriginal, _) => source
            .parent()
            .map(Path::to_path_buf)
            .ok_or(ConvertError::SourceMissing),
        (OutputDestination::CustomFolder, Some(folder)) => {
            fs::create_dir_all(folder).map_err(ConvertError::from_output_io)?;
            Ok(folder.clone())
        }
        (OutputDestination::CustomFolder, None) => Err(ConvertError::OutputUnavailable(
            io::Error::from(io::ErrorKind::NotFound),
        )),
    }
}

pub fn output_stem(source: &Path, options: &OutputOptions) -> OsString {
    let mut stem = OsString::from(sanitize_affix(&options.prefix));
    stem.push(source.file_stem().unwrap_or_default());
    stem.push(sanitize_affix(&options.suffix));
    stem
}

pub fn write_unique(
    directory: &Path,
    stem: &OsStr,
    extension: &str,
    bytes: &[u8],
    cancel: &CancelToken,
) -> Result<PathBuf> {
    let mut temporary = Builder::new()
        .prefix(TEMPORARY_PREFIX)
        .suffix(TEMPORARY_SUFFIX)
        .tempfile_in(directory)
        .map_err(ConvertError::from_output_io)?;
    for block in bytes.chunks(WRITE_BLOCK) {
        cancel.check()?;
        temporary
            .write_all(block)
            .map_err(ConvertError::from_output_io)?;
    }
    temporary
        .as_file()
        .sync_all()
        .map_err(ConvertError::from_output_io)?;
    cancel.check()?;
    persist_unique(temporary, directory, stem, extension)
}

fn persist_unique(
    mut temporary: NamedTempFile,
    directory: &Path,
    stem: &OsStr,
    extension: &str,
) -> Result<PathBuf> {
    for attempt in 0..MAX_NAME_ATTEMPTS {
        let candidate = directory.join(candidate_name(stem, extension, attempt));
        if candidate.symlink_metadata().is_ok() {
            continue;
        }
        match temporary.persist_noclobber(&candidate) {
            Ok(_) => return Ok(candidate),
            Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => {
                temporary = error.file;
            }
            Err(error) => return Err(ConvertError::from_output_io(error.error)),
        }
    }
    Err(ConvertError::OutputUnavailable(io::Error::from(
        io::ErrorKind::AlreadyExists,
    )))
}

fn candidate_name(stem: &OsStr, extension: &str, attempt: u32) -> OsString {
    let mut name = stem.to_os_string();
    if attempt > 0 {
        name.push(format!(" ({attempt})"));
    }
    name.push(".");
    name.push(extension);
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn affixes_cannot_escape_the_output_folder() {
        assert_eq!(sanitize_affix("../web:"), "..web");
        assert_eq!(sanitize_affix("küçük-ığüşöç"), "küçük-ığüşöç");
    }

    #[test]
    fn existing_files_are_never_replaced() {
        let folder = tempfile::tempdir().unwrap();
        let cancel = CancelToken::default();
        let write = |bytes: &[u8]| {
            write_unique(folder.path(), OsStr::new("photo"), "png", bytes, &cancel).unwrap()
        };
        assert_eq!(write(b"first"), folder.path().join("photo.png"));
        assert_eq!(write(b"second"), folder.path().join("photo (1).png"));
        assert_eq!(write(b"third"), folder.path().join("photo (2).png"));
        assert_eq!(fs::read(folder.path().join("photo.png")).unwrap(), b"first");
    }

    #[test]
    fn cancelled_writes_leave_nothing_behind() {
        let folder = tempfile::tempdir().unwrap();
        let cancel = CancelToken::default();
        cancel.cancel();
        let result = write_unique(folder.path(), OsStr::new("photo"), "png", b"data", &cancel);
        assert!(matches!(result, Err(ConvertError::Cancelled)));
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
    }
}
