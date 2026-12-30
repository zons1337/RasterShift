mod common;

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    time::Duration,
};

use common::{file_names, options, photo, save, workspace};
use rastershift_core::{
    errors::{ConvertError, Result},
    models::{ConversionReport, Effort, Format, ItemStatus, OutputOptions, Queue},
    processing::{
        BatchEvent, BatchHandle, BatchRequest, ImportEvent, Job, PerformanceMode, PreviewLoader,
        PreviewRequest, ThumbnailLoader, ThumbnailRequest, start_batch, start_import,
    },
};

const TIMEOUT: Duration = Duration::from_secs(60);

fn request(sources: &[PathBuf], format: Format, mode: PerformanceMode) -> BatchRequest {
    BatchRequest {
        jobs: sources
            .iter()
            .enumerate()
            .map(|(index, source)| Job {
                id: index as u64,
                source: source.clone(),
            })
            .collect(),
        options: options(format),
        output: OutputOptions::default(),
        mode,
    }
}

fn start(request: BatchRequest) -> (BatchHandle, Receiver<BatchEvent>) {
    let (sender, receiver) = mpsc::channel();
    let handle = start_batch(request, move |event| {
        let _ = sender.send(event);
    })
    .unwrap();
    (handle, receiver)
}

fn collect(events: &Receiver<BatchEvent>) -> HashMap<u64, Result<ConversionReport>> {
    let mut results = HashMap::new();
    loop {
        match events.recv_timeout(TIMEOUT).expect("batch makes progress") {
            BatchEvent::Finished { id, result } => {
                assert!(results.insert(id, result).is_none());
            }
            BatchEvent::Progress { .. } => {}
            BatchEvent::Completed => return results,
        }
    }
}

fn import(paths: Vec<PathBuf>, include_subfolders: bool) -> (Vec<String>, usize) {
    let (sender, receiver) = mpsc::channel();
    start_import(paths, include_subfolders, move |event| {
        let _ = sender.send(event);
    })
    .unwrap();
    let mut names = Vec::new();
    loop {
        match receiver.recv_timeout(TIMEOUT).unwrap() {
            ImportEvent::Files(files) => names.extend(files.iter().map(|file| {
                file.path
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })),
            ImportEvent::Completed { skipped } => return (names, skipped),
        }
    }
}

fn has_temporary_files(folder: &Path) -> bool {
    file_names(folder).iter().any(|name| name.ends_with(".tmp"))
}

#[test]
fn one_failure_does_not_stop_the_batch() {
    for mode in [PerformanceMode::Balanced, PerformanceMode::LowResource] {
        let folder = workspace();
        let mut sources: Vec<_> = (0..12)
            .map(|index| save(folder.path(), &format!("{index}.png"), &photo(60, 40)))
            .collect();
        fs::write(&sources[3], b"damaged").unwrap();
        sources.push(folder.path().join("missing.png"));

        let (_handle, events) = start(request(&sources, Format::WebP, mode));
        let results = collect(&events);
        assert_eq!(results.len(), 13);
        assert_eq!(results.values().filter(|result| result.is_ok()).count(), 11);
        assert!(matches!(results[&3], Err(ConvertError::UnsupportedFormat)));
        assert!(matches!(results[&12], Err(ConvertError::SourceMissing)));
        assert!(!has_temporary_files(folder.path()));
    }
}

#[test]
fn equal_output_names_never_collide_in_parallel() {
    let folder = workspace();
    let target = folder.path().join("out");
    let sources: Vec<_> = (0..16)
        .map(|index| {
            let nested = folder.path().join(index.to_string());
            fs::create_dir(&nested).unwrap();
            save(&nested, "same.png", &photo(16, 16))
        })
        .collect();
    let mut request = request(&sources, Format::Bmp, PerformanceMode::Balanced);
    request.output.destination = rastershift_core::models::OutputDestination::CustomFolder;
    request.output.folder = Some(target.clone());
    let (_handle, events) = start(request);
    assert!(collect(&events).values().all(Result::is_ok));
    assert_eq!(file_names(&target).len(), 16);
}

#[test]
fn cancellation_settles_every_job_and_cleans_up() {
    let folder = workspace();
    let image = photo(900, 700);
    let first = save(folder.path(), "0.png", &image);
    let sources: Vec<_> = std::iter::once(first.clone())
        .chain((1..40).map(|index| {
            let path = folder.path().join(format!("{index}.png"));
            fs::copy(&first, &path).unwrap();
            path
        }))
        .collect();
    let mut request = request(&sources, Format::Png, PerformanceMode::Balanced);
    request.options.png.effort = Effort::Smallest;
    let (handle, events) = start(request);
    assert!(matches!(
        events.recv_timeout(TIMEOUT).unwrap(),
        BatchEvent::Progress { .. }
    ));
    handle.cancel();
    let results = collect(&events);
    assert!(handle.wait(TIMEOUT));
    assert_eq!(results.len(), 40);
    let cancelled = results
        .values()
        .filter(|result| matches!(result, Err(ConvertError::Cancelled)))
        .count();
    let completed = results.values().filter(|result| result.is_ok()).count();
    assert!(cancelled >= 30);
    assert_eq!(cancelled + completed, 40);
    assert!(!has_temporary_files(folder.path()));
    assert_eq!(file_names(folder.path()).len(), 40 + completed);
}

#[test]
fn folders_are_scanned_for_supported_contents() {
    let folder = workspace();
    let nested = folder.path().join("nested");
    fs::create_dir(&nested).unwrap();
    save(folder.path(), "a.png", &photo(8, 8));
    save(&nested, "b.jpg", &photo(8, 8));
    fs::write(folder.path().join("readme.txt"), "text").unwrap();
    let text = folder.path().join("fake.png");
    fs::write(&text, "text").unwrap();

    let root = folder.path().to_path_buf();
    assert_eq!(
        import(vec![root.clone()], true),
        (vec!["a.png".into(), "b.jpg".into()], 1)
    );
    assert_eq!(import(vec![root], false), (vec!["a.png".into()], 1));
    assert_eq!(import(vec![text], false), (Vec::new(), 1));
}

#[test]
fn queue_tracks_duplicates_and_statistics() {
    let folder = workspace();
    let source = save(folder.path(), "a.png", &photo(300, 200));
    let info = rastershift_core::conversion::probe(&source).unwrap();
    let mut queue = Queue::default();
    assert_eq!(queue.push(source.clone(), Ok(info.clone())), Some(0));
    assert_eq!(queue.push(source.clone(), Ok(info)), None);
    queue.push(
        folder.path().join("broken.png"),
        Err(ConvertError::Corrupted("test".into())),
    );
    assert_eq!(queue.failed_ids(), [1]);

    let report = common::convert(&source, &options(Format::WebP)).unwrap();
    queue.set_status(0, ItemStatus::Completed(report.into()));
    let statistics = queue.statistics();
    assert_eq!((statistics.completed, statistics.failed), (1, 1));
    assert!(statistics.savings_ratio().unwrap() > 0.0);
    assert_eq!(queue.remaining_ids(), [1]);

    assert_eq!(queue.remove(0), Some(0));
    assert_eq!(queue.find(1).unwrap().0, 0);
    assert!(queue.push(source, Err(ConvertError::Internal)).is_some());
}

#[test]
fn thumbnails_fit_their_bounds() {
    let folder = workspace();
    let source = save(folder.path(), "wide.png", &photo(400, 100));
    let (sender, receiver) = mpsc::channel();
    let loader = ThumbnailLoader::start(move |id, thumbnail| {
        let _ = sender.send((id, thumbnail));
    })
    .unwrap();
    loader.request([
        ThumbnailRequest {
            id: 7,
            path: source,
            max_width: 40,
            max_height: 40,
        },
        ThumbnailRequest {
            id: 8,
            path: folder.path().join("missing.png"),
            max_width: 40,
            max_height: 40,
        },
    ]);
    let (id, thumbnail) = receiver.recv_timeout(TIMEOUT).unwrap();
    let thumbnail = thumbnail.unwrap();
    assert_eq!((id, thumbnail.width, thumbnail.height), (7, 40, 10));
    assert_eq!(receiver.recv_timeout(TIMEOUT).unwrap(), (8, None));
    drop(loader);
    assert!(receiver.recv_timeout(TIMEOUT).is_err());
}

#[test]
fn only_the_latest_preview_is_delivered() {
    let folder = workspace();
    let source = save(folder.path(), "photo.png", &photo(300, 200));
    let (sender, receiver) = mpsc::channel();
    let loader = PreviewLoader::start(move |revision, result| {
        let _ = sender.send((revision, result.is_ok()));
    })
    .unwrap();
    let request = |revision, path: &Path| PreviewRequest {
        revision,
        path: path.to_path_buf(),
        options: options(Format::Jpeg),
        settle: Duration::from_millis(150),
    };
    for revision in 1..=5 {
        loader.request(request(revision, &source));
    }
    assert_eq!(receiver.recv_timeout(TIMEOUT).unwrap(), (5, true));

    loader.request(request(6, &source));
    loader.clear();
    loader.request(request(7, &folder.path().join("missing.png")));
    assert_eq!(receiver.recv_timeout(TIMEOUT).unwrap(), (7, false));
    drop(loader);
    assert!(receiver.recv_timeout(TIMEOUT).is_err());
}
