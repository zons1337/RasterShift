use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    thread,
    time::Duration,
};

use rastershift_core::{
    conversion::{Bitmap, MAX_THUMBNAIL_SOURCE_BYTES},
    errors::ConvertError,
    format::NumberStyle,
    models::{ItemId, ItemStatus, OutputDestination, Queue},
    platform,
    processing::{
        BatchEvent, BatchHandle, BatchRequest, ImportEvent, ImportHandle, ImportedFile, Job,
        ThumbnailLoader, ThumbnailRequest, start_batch, start_import,
    },
    settings::{Language, Settings, SettingsStore},
};
use rfd::FileDialog;
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, Timer, VecModel, Weak};

use super::{
    events::{BackgroundEvent, EventSender},
    options,
    preview::{self, PreviewPane},
    rows, window,
};
use crate::{
    branding,
    ui::{MainWindow, Metrics, NoticeKind, Options, Preferences, QueueRow, QueueState, Strings},
};

const SAVE_DELAY: Duration = Duration::from_millis(500);
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(5);
const THUMBNAIL_CACHE_SIZE: usize = 256;
const SUPPORTED_EXTENSIONS: [&str; 6] = ["png", "jpg", "jpeg", "jfif", "webp", "bmp"];

struct ActiveBatch {
    handle: BatchHandle,
    progress: HashMap<ItemId, f32>,
    done: usize,
}

pub struct Controller {
    window: Weak<MainWindow>,
    events: EventSender,
    queue: Queue,
    rows: Rc<VecModel<QueueRow>>,
    selection_anchor: usize,
    settings: Settings,
    store: Option<SettingsStore>,
    save_timer: Timer,
    numbers: NumberStyle,
    batch: Option<ActiveBatch>,
    awaiting_confirmation: Vec<ItemId>,
    imports: Vec<ImportHandle>,
    active_imports: usize,
    thumbnails: Option<ThumbnailLoader>,
    cached_thumbnails: VecDeque<ItemId>,
    unavailable_thumbnails: HashSet<ItemId>,
    preview: PreviewPane,
    last_output: Option<PathBuf>,
    dialog_open: bool,
}

impl Controller {
    pub fn new(window: &MainWindow) -> Self {
        let events = EventSender::default();
        let sender = events.clone();
        let thumbnails = ThumbnailLoader::start(move |id, thumbnail| {
            sender.send(BackgroundEvent::Thumbnail(id, thumbnail));
        })
        .ok();
        let preview = PreviewPane::new(&events);
        let store = SettingsStore::for_current_user();
        let settings = store.as_ref().map(SettingsStore::load).unwrap_or_default();
        Self {
            window: window.as_weak(),
            events,
            queue: Queue::default(),
            rows: Rc::new(VecModel::default()),
            selection_anchor: 0,
            settings,
            store,
            save_timer: Timer::default(),
            numbers: NumberStyle::default(),
            batch: None,
            awaiting_confirmation: Vec::new(),
            imports: Vec::new(),
            active_imports: 0,
            thumbnails,
            cached_thumbnails: VecDeque::new(),
            unavailable_thumbnails: HashSet::new(),
            preview,
            last_output: None,
            dialog_open: false,
        }
    }

    pub fn restore(&mut self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let preferences = window.global::<Preferences>();
        preferences.set_app_name(branding::APP_NAME.into());
        preferences.set_app_version(branding::APP_VERSION.into());
        preferences.set_website(branding::WEBSITE.into());
        window
            .global::<QueueState>()
            .set_rows(ModelRc::from(Rc::clone(&self.rows)));
        self.apply_language();
        options::show(&window, &self.settings);
        self.refresh_summary();
    }

    pub fn shut_down(&mut self) {
        for import in &self.imports {
            import.cancel();
        }
        self.thumbnails = None;
        self.preview.shut_down();
        if self.save_timer.running() {
            self.save_timer.stop();
            self.save_settings();
        }
        if let Some(batch) = self.batch.take() {
            batch.handle.cancel();
            batch.handle.wait(SHUTDOWN_TIMEOUT);
        }
    }

    pub fn handle_events(&mut self, events: Vec<BackgroundEvent>) {
        let mut changed = HashSet::new();
        for event in events {
            match event {
                BackgroundEvent::Batch(event) => self.handle_batch_event(event, &mut changed),
                BackgroundEvent::Import(ImportEvent::Files(files)) => self.add_files(files),
                BackgroundEvent::Import(ImportEvent::Completed { skipped }) => {
                    self.finish_import(skipped);
                }
                BackgroundEvent::Thumbnail(id, thumbnail) => self.show_thumbnail(id, thumbnail),
                BackgroundEvent::Preview(revision, result) => {
                    if let Some(window) = self.window.upgrade() {
                        self.preview.finish(&window, revision, result, self.numbers);
                    }
                }
                BackgroundEvent::FilesChosen(paths) => self.import(paths),
                BackgroundEvent::OutputFolderChosen(folder) => self.set_output_folder(folder),
                BackgroundEvent::DialogClosed => self.dialog_open = false,
            }
        }
        for id in changed {
            self.refresh_row(id);
        }
        self.refresh_summary();
        self.refresh_progress();
    }

    pub fn import(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        self.set_notice(NoticeKind::None, 0);
        let sender = self.events.clone();
        let started = start_import(paths, self.settings.include_subfolders, move |event| {
            sender.send(BackgroundEvent::Import(event));
        });
        if let Ok(import) = started {
            self.imports.push(import);
            self.active_imports += 1;
            self.with_state(|state| state.set_importing(true));
        }
    }

    pub fn choose_files(&mut self) {
        let title = self.text(|strings| strings.get_add_files());
        let filter = self.text(|strings| strings.get_image_files());
        self.open_dialog(
            move |dialog| {
                dialog
                    .set_title(title)
                    .add_filter(filter, &SUPPORTED_EXTENSIONS)
                    .pick_files()
            },
            BackgroundEvent::FilesChosen,
        );
    }

    pub fn choose_folder(&mut self) {
        let title = self.text(|strings| strings.get_add_folder());
        self.open_dialog(
            move |dialog| dialog.set_title(title).pick_folders(),
            BackgroundEvent::FilesChosen,
        );
    }

    pub fn choose_output_folder(&mut self) {
        let title = self.text(|strings| strings.get_output());
        let current = self.settings.output.folder.clone();
        self.open_dialog(
            move |dialog| {
                let dialog = dialog.set_title(title);
                match current.filter(|folder| folder.is_dir()) {
                    Some(folder) => dialog.set_directory(folder),
                    None => dialog,
                }
                .pick_folder()
            },
            BackgroundEvent::OutputFolderChosen,
        );
    }

    pub fn click_row(&mut self, index: i32, extend: bool, toggle: bool) {
        let Some(index) = self.valid_index(index) else {
            return;
        };
        if extend {
            self.queue.select_range(self.selection_anchor, index);
        } else if toggle {
            self.toggle_selection(index);
        } else {
            let only_selected =
                self.queue.items()[index].selected && self.queue.statistics().selected == 1;
            self.queue.set_all_selected(false);
            self.queue.set_selected(index, !only_selected);
            self.selection_anchor = index;
        }
        self.refresh_selection();
    }

    pub fn toggle_row(&mut self, index: i32) {
        if let Some(index) = self.valid_index(index) {
            self.toggle_selection(index);
            self.refresh_selection();
        }
    }

    pub fn toggle_all_rows(&mut self) {
        let statistics = self.queue.statistics();
        self.queue
            .set_all_selected(statistics.selected < statistics.total);
        self.refresh_selection();
    }

    pub fn remove_row(&mut self, index: i32) {
        if let Some(index) = self.valid_index(index) {
            self.remove_item(self.queue.items()[index].id);
            self.refresh_summary();
        }
    }

    pub fn remove_selected_rows(&mut self) {
        for id in self.queue.selected_ids().into_iter().rev() {
            self.remove_item(id);
        }
        self.refresh_summary();
    }

    pub fn clear_queue(&mut self) {
        if self.batch.is_some() {
            return;
        }
        for import in self.imports.drain(..) {
            import.cancel();
        }
        self.queue.clear();
        self.rows.set_vec(Vec::new());
        self.cached_thumbnails.clear();
        self.unavailable_thumbnails.clear();
        self.last_output = None;
        self.set_notice(NoticeKind::None, 0);
        self.refresh_summary();
    }

    pub fn reveal_output(&mut self, index: i32) {
        let output =
            self.valid_index(index)
                .and_then(|index| match &self.queue.items()[index].status {
                    ItemStatus::Completed(report) => Some(report.output.clone()),
                    _ => None,
                });
        if output.is_some_and(|output| platform::reveal_file(&output).is_err()) {
            self.set_notice(NoticeKind::FolderNotOpened, 0);
        }
    }

    pub fn show_preview(&mut self, index: i32) {
        if self.batch.is_some() {
            return;
        }
        if let (Some(index), Some(window)) = (self.valid_index(index), self.window.upgrade()) {
            let item = &self.queue.items()[index];
            self.preview.open(&window, item, &self.settings.conversion);
        }
    }

    pub fn close_preview(&mut self) {
        if let Some(window) = self.window.upgrade() {
            self.preview.close(&window);
        }
    }

    pub fn resize_preview(&mut self, width: i32, height: i32) {
        if let Some(window) = self.window.upgrade() {
            self.preview.resize(&window, width, height);
        }
    }

    pub fn change_preview_scale(&mut self) {
        if let Some(window) = self.window.upgrade() {
            self.preview.change_scale(&window);
        }
    }

    pub fn pan_preview(&mut self, x: i32, y: i32) {
        if let Some(window) = self.window.upgrade() {
            self.preview.pan(&window, x, y);
        }
    }

    pub fn open_output(&mut self) {
        let opened = self
            .last_output
            .as_deref()
            .and_then(|output| output.parent())
            .is_some_and(|folder| platform::open_folder(folder).is_ok());
        if !opened {
            self.set_notice(NoticeKind::FolderNotOpened, 0);
        }
    }

    pub fn load_thumbnails(&mut self, first: i32, count: i32) {
        let (Some(loader), Some(window)) = (&self.thumbnails, self.window.upgrade()) else {
            return;
        };
        let size = window.global::<Metrics>().get_thumbnail_size() * window.window().scale_factor();
        let size = (size.round() as u32).max(1);
        let first = usize::try_from(first).unwrap_or_default();
        let count = usize::try_from(count).unwrap_or_default();
        let mut requests = Vec::new();
        for item in self.queue.items().iter().skip(first).take(count) {
            if let Some(position) = self.cached_thumbnails.iter().position(|&id| id == item.id) {
                self.cached_thumbnails.remove(position);
                self.cached_thumbnails.push_back(item.id);
                continue;
            }
            let renderable = item
                .info
                .as_ref()
                .is_some_and(|info| info.decoded_bytes <= MAX_THUMBNAIL_SOURCE_BYTES);
            if renderable && !self.unavailable_thumbnails.contains(&item.id) {
                requests.push(ThumbnailRequest {
                    id: item.id,
                    path: item.path.clone(),
                    max_width: size,
                    max_height: size,
                });
            }
        }
        loader.request(requests);
    }

    pub fn convert(&mut self, selected_only: bool) {
        let ids = if selected_only {
            self.queue.selected_ids()
        } else {
            let remaining = self.queue.remaining_ids();
            if remaining.is_empty() {
                self.queue.all_ids()
            } else {
                remaining
            }
        };
        self.request_conversion(ids);
    }

    pub fn retry_failed(&mut self) {
        self.request_conversion(self.queue.failed_ids());
    }

    pub fn confirm_animated(&mut self, skip: bool) {
        self.with_state(|state| state.set_animated_count(0));
        let mut ids = std::mem::take(&mut self.awaiting_confirmation);
        if skip {
            ids.retain(|&id| !self.is_animated(id));
        }
        self.start_conversion(ids);
    }

    pub fn cancel(&mut self) {
        let Some(batch) = &self.batch else {
            return;
        };
        batch.handle.cancel();
        self.with_state(|state| state.set_cancelling(true));
        let waiting: Vec<_> = self
            .queue
            .items()
            .iter()
            .filter(|item| matches!(item.status, ItemStatus::Waiting))
            .map(|item| item.id)
            .collect();
        for id in waiting {
            self.queue.set_status(id, ItemStatus::Cancelled);
            self.refresh_row(id);
        }
    }

    pub fn options_changed(&mut self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        self.settings = options::read(&window, self.settings.output.folder.clone());
        options::show_output(&window, &self.settings);
        self.preview
            .options_changed(&window, &self.settings.conversion);
        self.schedule_save();
    }

    pub fn set_background_code(&mut self, code: SharedString) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let current = self.settings.conversion.background;
        let color = options::parse_color(&code).unwrap_or(current);
        options::show_background(&window.global::<Options>(), color);
        if color != current {
            self.options_changed();
        }
    }

    pub fn preferences_changed(&mut self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let previous = self.settings.clone();
        self.settings = options::read(&window, previous.output.folder);
        if self.settings.theme != previous.theme {
            self.apply_title_bar_theme();
        }
        if self.settings.language != previous.language {
            self.apply_language();
            options::show_output(&window, &self.settings);
            self.refresh_all_rows();
            self.refresh_summary();
        }
        self.schedule_save();
    }

    pub fn apply_title_bar_theme(&self) {
        if let Some(window) = self.window.upgrade() {
            window::set_title_bar_theme(&window, self.settings.theme);
        }
    }

    fn apply_language(&mut self) {
        let turkish = match self.settings.language {
            Language::Turkish => true,
            Language::English => false,
            Language::System => {
                sys_locale::get_locale().is_some_and(|locale| locale.starts_with("tr"))
            }
        };
        let selected = slint::select_bundled_translation(if turkish { "tr" } else { "" });
        self.numbers = if turkish && selected.is_ok() {
            NumberStyle::TURKISH
        } else {
            NumberStyle::ENGLISH
        };
    }

    fn open_dialog<T: 'static>(
        &mut self,
        pick: impl FnOnce(FileDialog) -> Option<T> + Send + 'static,
        chosen: impl FnOnce(T) -> BackgroundEvent + Send + 'static,
    ) {
        if self.dialog_open {
            return;
        }
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let dialog = FileDialog::new().set_parent(&window.window().window_handle());
        let sender = self.events.clone();
        self.dialog_open = thread::Builder::new()
            .name("dialog".into())
            .spawn(move || {
                if let Some(choice) = pick(dialog) {
                    sender.send(chosen(choice));
                }
                sender.send(BackgroundEvent::DialogClosed);
            })
            .is_ok();
    }

    fn set_output_folder(&mut self, folder: PathBuf) {
        self.settings.output.folder = Some(folder);
        self.settings.output.destination = OutputDestination::CustomFolder;
        if let Some(window) = self.window.upgrade() {
            window.global::<Options>().set_custom_folder(true);
            options::show_output(&window, &self.settings);
        }
        self.schedule_save();
    }

    fn add_files(&mut self, files: Vec<ImportedFile>) {
        for file in files {
            if let Some(index) = self.queue.push(file.path, file.source)
                && let Some(row) = self.build_row(index, Image::default())
            {
                self.rows.push(row);
            }
        }
    }

    fn finish_import(&mut self, skipped: usize) {
        self.active_imports = self.active_imports.saturating_sub(1);
        if self.active_imports == 0 {
            self.imports.clear();
            self.with_state(|state| state.set_importing(false));
        }
        if skipped > 0 {
            self.set_notice(NoticeKind::FilesSkipped, skipped);
        }
    }

    fn request_conversion(&mut self, ids: Vec<ItemId>) {
        if self.batch.is_some() {
            return;
        }
        let animated = ids.iter().filter(|&&id| self.is_animated(id)).count();
        if animated > 0 {
            self.awaiting_confirmation = ids;
            let count = i32::try_from(animated).unwrap_or(i32::MAX);
            self.with_state(|state| state.set_animated_count(count));
        } else {
            self.start_conversion(ids);
        }
    }

    fn start_conversion(&mut self, ids: Vec<ItemId>) {
        if ids.is_empty() || self.batch.is_some() {
            return;
        }
        self.set_notice(NoticeKind::None, 0);
        let jobs: Vec<_> = ids
            .iter()
            .filter_map(|&id| {
                let (_, item) = self.queue.find(id)?;
                Some(Job {
                    id,
                    source: item.path.clone(),
                })
            })
            .collect();
        let request = BatchRequest {
            jobs,
            options: self.settings.conversion.clone(),
            output: self.settings.output.clone(),
            mode: self.settings.performance,
        };
        let sender = self.events.clone();
        let Ok(handle) = start_batch(request, move |event| {
            sender.send(BackgroundEvent::Batch(event));
        }) else {
            self.set_notice(NoticeKind::BatchNotStarted, 0);
            return;
        };
        for &id in &ids {
            self.queue.set_status(id, ItemStatus::Waiting);
            self.refresh_row(id);
        }
        self.batch = Some(ActiveBatch {
            handle,
            progress: ids.into_iter().map(|id| (id, 0.0)).collect(),
            done: 0,
        });
        self.with_state(|state| {
            state.set_cancelling(false);
            state.set_processing(true);
        });
        self.refresh_summary();
        self.refresh_progress();
    }

    fn handle_batch_event(&mut self, event: BatchEvent, changed: &mut HashSet<ItemId>) {
        let Some(batch) = &mut self.batch else {
            return;
        };
        match event {
            BatchEvent::Progress { id, stage } => {
                batch.progress.insert(id, stage.progress());
                self.queue.set_status(id, ItemStatus::Converting(stage));
                changed.insert(id);
            }
            BatchEvent::Finished { id, result } => {
                batch.progress.insert(id, 1.0);
                batch.done += 1;
                let status = match result {
                    Ok(report) => {
                        self.last_output = Some(report.output.clone());
                        ItemStatus::Completed(Arc::new(report))
                    }
                    Err(ConvertError::Cancelled) => ItemStatus::Cancelled,
                    Err(error) => ItemStatus::Failed(Arc::new(error)),
                };
                self.queue.set_status(id, status);
                changed.insert(id);
            }
            BatchEvent::Completed => {
                self.batch = None;
                self.with_state(|state| {
                    state.set_processing(false);
                    state.set_cancelling(false);
                });
            }
        }
    }

    fn show_thumbnail(&mut self, id: ItemId, thumbnail: Option<Bitmap>) {
        let Some((index, _)) = self.queue.find(id) else {
            return;
        };
        let Some(thumbnail) = thumbnail else {
            self.unavailable_thumbnails.insert(id);
            return;
        };
        if self.cached_thumbnails.contains(&id) {
            return;
        }
        self.set_row_thumbnail(index, preview::to_image(&thumbnail));
        self.cached_thumbnails.push_back(id);
        if self.cached_thumbnails.len() > THUMBNAIL_CACHE_SIZE
            && let Some(evicted) = self.cached_thumbnails.pop_front()
            && let Some((index, _)) = self.queue.find(evicted)
        {
            self.set_row_thumbnail(index, Image::default());
        }
    }

    fn set_row_thumbnail(&self, index: usize, image: Image) {
        if let Some(mut row) = self.rows.row_data(index) {
            row.thumbnail = image;
            self.rows.set_row_data(index, row);
        }
    }

    fn remove_item(&mut self, id: ItemId) {
        if let Some(index) = self.queue.remove(id) {
            self.rows.remove(index);
            self.cached_thumbnails.retain(|&cached| cached != id);
            self.unavailable_thumbnails.remove(&id);
            self.selection_anchor = 0;
        }
    }

    fn toggle_selection(&mut self, index: usize) {
        let selected = self.queue.items()[index].selected;
        self.queue.set_selected(index, !selected);
        self.selection_anchor = index;
    }

    fn is_animated(&self, id: ItemId) -> bool {
        self.queue
            .find(id)
            .and_then(|(_, item)| item.info.as_ref())
            .is_some_and(|info| info.animated)
    }

    fn valid_index(&self, index: i32) -> Option<usize> {
        usize::try_from(index)
            .ok()
            .filter(|&index| index < self.queue.items().len())
    }

    fn build_row(&self, index: usize, thumbnail: Image) -> Option<QueueRow> {
        let window = self.window.upgrade()?;
        let item = self.queue.get(index)?;
        Some(rows::build(
            item,
            thumbnail,
            &window.global::<Strings>(),
            self.numbers,
        ))
    }

    fn refresh_row(&self, id: ItemId) {
        if let Some((index, _)) = self.queue.find(id) {
            self.refresh_row_at(index);
        }
    }

    fn refresh_row_at(&self, index: usize) {
        let thumbnail = self
            .rows
            .row_data(index)
            .map(|row| row.thumbnail)
            .unwrap_or_default();
        if let Some(row) = self.build_row(index, thumbnail) {
            self.rows.set_row_data(index, row);
        }
    }

    fn refresh_all_rows(&self) {
        for index in 0..self.queue.items().len() {
            self.refresh_row_at(index);
        }
    }

    fn refresh_selection(&self) {
        for (index, item) in self.queue.items().iter().enumerate() {
            if let Some(mut row) = self.rows.row_data(index)
                && row.selected != item.selected
            {
                row.selected = item.selected;
                self.rows.set_row_data(index, row);
            }
        }
        self.refresh_summary();
    }

    fn refresh_summary(&self) {
        let summary = rows::summarize(&self.queue, self.numbers);
        self.with_state(|state| {
            state.set_summary(summary);
            state.set_can_open_output(self.last_output.is_some());
        });
    }

    fn refresh_progress(&self) {
        let Some(batch) = &self.batch else {
            return;
        };
        let total = batch.progress.len();
        let progress = batch.progress.values().sum::<f32>() / total.max(1) as f32;
        self.with_state(|state| {
            state.set_batch_total(i32::try_from(total).unwrap_or(i32::MAX));
            state.set_batch_done(i32::try_from(batch.done).unwrap_or(i32::MAX));
            state.set_progress(progress);
        });
    }

    fn schedule_save(&self) {
        let weak = self.window.clone();
        let settings = self.settings.clone();
        let store = self.store.clone();
        self.save_timer
            .start(slint::TimerMode::SingleShot, SAVE_DELAY, move || {
                let saved = store
                    .as_ref()
                    .is_some_and(|store| store.save(&settings).is_ok());
                if let Some(window) = weak.upgrade()
                    && !saved
                {
                    let state = window.global::<QueueState>();
                    state.set_notice_count(0);
                    state.set_notice(NoticeKind::SettingsNotSaved);
                }
            });
    }

    fn save_settings(&self) {
        if let Some(store) = &self.store {
            let _ = store.save(&self.settings);
        }
    }

    fn set_notice(&self, kind: NoticeKind, count: usize) {
        self.with_state(|state| {
            state.set_notice_count(i32::try_from(count).unwrap_or(i32::MAX));
            state.set_notice(kind);
        });
    }

    fn text(&self, read: impl FnOnce(&Strings) -> SharedString) -> String {
        self.window
            .upgrade()
            .map(|window| read(&window.global::<Strings>()).into())
            .unwrap_or_default()
    }

    fn with_state(&self, update: impl FnOnce(&QueueState)) {
        if let Some(window) = self.window.upgrade() {
            update(&window.global::<QueueState>());
        }
    }
}
