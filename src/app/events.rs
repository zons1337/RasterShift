use std::{
    cell::RefCell,
    path::PathBuf,
    rc::{Rc, Weak},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use rastershift_core::{
    conversion::{Bitmap, Preview},
    errors::Result,
    models::ItemId,
    processing::{BatchEvent, ImportEvent},
};
use slint::{ComponentHandle, Timer};

use super::controller::Controller;
use crate::ui::{MainWindow, Options, Preferences, Preview as PreviewState, QueueState};

const DELIVERY_INTERVAL: Duration = Duration::from_millis(40);

thread_local! {
    static CONTROLLER: RefCell<Weak<RefCell<Controller>>> = const { RefCell::new(Weak::new()) };
}

pub enum BackgroundEvent {
    Batch(BatchEvent),
    Import(ImportEvent),
    Thumbnail(ItemId, Option<Bitmap>),
    Preview(u64, Result<Box<Preview>>),
    FilesChosen(Vec<PathBuf>),
    OutputFolderChosen(PathBuf),
    DialogClosed,
}

#[derive(Clone, Default)]
pub struct EventSender(Arc<EventQueue>);

#[derive(Default)]
struct EventQueue {
    events: Mutex<Vec<BackgroundEvent>>,
    scheduled: AtomicBool,
}

impl EventSender {
    pub fn send(&self, event: BackgroundEvent) {
        self.lock().push(event);
        if self.0.scheduled.swap(true, Ordering::AcqRel) {
            return;
        }
        let sender = self.clone();
        let scheduled = slint::invoke_from_event_loop(move || {
            Timer::single_shot(DELIVERY_INTERVAL, move || sender.deliver());
        });
        if scheduled.is_err() {
            self.0.scheduled.store(false, Ordering::Release);
        }
    }

    fn deliver(&self) {
        self.0.scheduled.store(false, Ordering::Release);
        let events = std::mem::take(&mut *self.lock());
        let controller = CONTROLLER.with_borrow(Weak::upgrade);
        if let Some(controller) = controller {
            controller.borrow_mut().handle_events(events);
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<BackgroundEvent>> {
        self.0.events.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub fn connect(window: &MainWindow, controller: &Rc<RefCell<Controller>>) {
    CONTROLLER.set(Rc::downgrade(controller));

    macro_rules! forward {
        ($global:ident, $register:ident, $method:ident($($argument:ident),*)) => {
            window.global::<$global>().$register({
                let controller = Rc::downgrade(controller);
                move |$($argument),*| {
                    if let Some(controller) = controller.upgrade() {
                        controller.borrow_mut().$method($($argument),*);
                    }
                }
            });
        };
    }

    forward!(QueueState, on_add_files, choose_files());
    forward!(QueueState, on_add_folder, choose_folder());
    forward!(QueueState, on_clicked, click_row(index, extend, toggle));
    forward!(QueueState, on_toggle, toggle_row(index));
    forward!(QueueState, on_toggle_all, toggle_all_rows());
    forward!(QueueState, on_remove, remove_row(index));
    forward!(QueueState, on_remove_selected, remove_selected_rows());
    forward!(QueueState, on_clear, clear_queue());
    forward!(QueueState, on_reveal, reveal_output(index));
    forward!(
        QueueState,
        on_visible_range_changed,
        load_thumbnails(first, count)
    );
    forward!(QueueState, on_convert, convert(selected_only));
    forward!(QueueState, on_confirm_animated, confirm_animated(skip));
    forward!(QueueState, on_retry_failed, retry_failed());
    forward!(QueueState, on_cancel, cancel());
    forward!(QueueState, on_open_output, open_output());
    forward!(Options, on_changed, options_changed());
    forward!(Options, on_choose_folder, choose_output_folder());
    forward!(Options, on_set_background_code, set_background_code(code));
    forward!(PreviewState, on_show, show_preview(index));
    forward!(PreviewState, on_close, close_preview());
    forward!(
        PreviewState,
        on_viewport_changed,
        resize_preview(width, height)
    );
    forward!(PreviewState, on_scale_changed, change_preview_scale());
    forward!(PreviewState, on_pan, pan_preview(x, y));
    forward!(Preferences, on_changed, preferences_changed());
}
