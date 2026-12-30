use std::{
    io,
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread,
    time::Duration,
};

use super::CancelToken;
use crate::{
    conversion::{Preview, render_preview},
    errors::{ConvertError, Result},
    models::ConversionOptions,
    platform::{self, ThreadPriority},
};

#[derive(Clone, Debug)]
pub struct PreviewRequest {
    pub revision: u64,
    pub path: PathBuf,
    pub options: ConversionOptions,
    pub settle: Duration,
}

#[derive(Default)]
struct State {
    pending: Option<PreviewRequest>,
    current: CancelToken,
    closed: bool,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

pub struct PreviewLoader {
    shared: Arc<Shared>,
}

impl PreviewLoader {
    pub fn start(sink: impl Fn(u64, Result<Preview>) + Send + 'static) -> io::Result<Self> {
        let shared = Arc::new(Shared::default());
        let worker = Arc::clone(&shared);
        thread::Builder::new()
            .name("preview".into())
            .spawn(move || {
                platform::set_thread_priority(ThreadPriority::BelowNormal);
                while let Some((request, cancel)) = worker.next() {
                    let result = catch_unwind(AssertUnwindSafe(|| {
                        render_preview(&request.path, &request.options, &cancel)
                    }))
                    .unwrap_or(Err(ConvertError::Internal));
                    if !cancel.is_cancelled() {
                        sink(request.revision, result);
                    }
                }
            })?;
        Ok(Self { shared })
    }

    pub fn request(&self, request: PreviewRequest) {
        self.replace(Some(request));
    }

    pub fn clear(&self) {
        self.replace(None);
    }

    fn replace(&self, request: Option<PreviewRequest>) {
        let mut state = self.shared.lock();
        state.current.cancel();
        state.pending = request;
        self.shared.changed.notify_one();
    }
}

impl Drop for PreviewLoader {
    fn drop(&mut self) {
        self.shared.lock().closed = true;
        self.clear();
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn next(&self) -> Option<(PreviewRequest, CancelToken)> {
        let mut state = self.lock();
        loop {
            if state.closed {
                return None;
            }
            let Some((revision, settle)) = state
                .pending
                .as_ref()
                .map(|request| (request.revision, request.settle))
            else {
                state = self
                    .changed
                    .wait(state)
                    .unwrap_or_else(PoisonError::into_inner);
                continue;
            };
            let (settled, timeout) = self
                .changed
                .wait_timeout_while(state, settle, |state| {
                    !state.closed
                        && state
                            .pending
                            .as_ref()
                            .is_some_and(|request| request.revision == revision)
                })
                .unwrap_or_else(PoisonError::into_inner);
            state = settled;
            if timeout.timed_out()
                && let Some(request) = state.pending.take()
            {
                state.current = CancelToken::default();
                return Some((request, state.current.clone()));
            }
        }
    }
}
