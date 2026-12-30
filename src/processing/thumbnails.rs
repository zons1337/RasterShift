use std::{
    collections::VecDeque,
    io,
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    sync::{Arc, Condvar, Mutex, PoisonError},
    thread,
};

use super::CancelToken;
use crate::{
    conversion::{Bitmap, render_thumbnail},
    models::ItemId,
    platform::{self, ThreadPriority},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThumbnailRequest {
    pub id: ItemId,
    pub path: PathBuf,
    pub max_width: u32,
    pub max_height: u32,
}

#[derive(Default)]
struct Shared {
    pending: Mutex<Option<VecDeque<ThumbnailRequest>>>,
    changed: Condvar,
    cancel: CancelToken,
}

pub struct ThumbnailLoader {
    shared: Arc<Shared>,
}

impl ThumbnailLoader {
    pub fn start(sink: impl Fn(ItemId, Option<Bitmap>) + Send + 'static) -> io::Result<Self> {
        let shared = Arc::new(Shared {
            pending: Mutex::new(Some(VecDeque::new())),
            ..Shared::default()
        });
        let worker = Arc::clone(&shared);
        thread::Builder::new()
            .name("thumbnails".into())
            .spawn(move || {
                platform::set_thread_priority(ThreadPriority::BelowNormal);
                while let Some(request) = worker.next() {
                    let thumbnail = catch_unwind(AssertUnwindSafe(|| {
                        render_thumbnail(
                            &request.path,
                            request.max_width,
                            request.max_height,
                            &worker.cancel,
                        )
                        .ok()
                    }))
                    .unwrap_or_default();
                    sink(request.id, thumbnail);
                }
            })?;
        Ok(Self { shared })
    }

    pub fn request(&self, requests: impl IntoIterator<Item = ThumbnailRequest>) {
        let mut pending = self
            .shared
            .pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(pending) = pending.as_mut() {
            pending.clear();
            pending.extend(requests);
        }
        self.shared.changed.notify_one();
    }
}

impl Drop for ThumbnailLoader {
    fn drop(&mut self) {
        self.shared.cancel.cancel();
        *self
            .shared
            .pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
        self.shared.changed.notify_one();
    }
}

impl Shared {
    fn next(&self) -> Option<ThumbnailRequest> {
        let mut pending = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            match pending.as_mut()?.pop_front() {
                Some(request) => return Some(request),
                None => {
                    pending = self
                        .changed
                        .wait(pending)
                        .unwrap_or_else(PoisonError::into_inner);
                }
            }
        }
    }
}
