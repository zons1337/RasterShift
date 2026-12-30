use std::{
    io,
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    sync::{
        Mutex, PoisonError,
        mpsc::{self, Receiver},
    },
    thread,
    time::Duration,
};

use serde::{Deserialize, Serialize};

use super::{CancelToken, MemoryBudget};
use crate::{
    conversion,
    errors::{ConvertError, Result},
    models::{ConversionOptions, ConversionReport, ItemId, OutputOptions, Stage},
    platform::{self, ThreadPriority},
};

const MIB: u64 = 1024 * 1024;
const MAX_BALANCED_WORKERS: usize = 6;
const LOW_RESOURCE_MEMORY: u64 = 512 * MIB;
const MIN_BALANCED_MEMORY: u64 = 768 * MIB;
const MAX_BALANCED_MEMORY: u64 = 4096 * MIB;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PerformanceMode {
    #[default]
    Balanced,
    LowResource,
}

impl PerformanceMode {
    fn workers(self) -> usize {
        match self {
            Self::LowResource => 1,
            Self::Balanced => {
                let available = thread::available_parallelism().map_or(2, usize::from);
                (available / 2).clamp(1, MAX_BALANCED_WORKERS)
            }
        }
    }

    fn memory(self) -> u64 {
        match self {
            Self::LowResource => LOW_RESOURCE_MEMORY,
            Self::Balanced => platform::physical_memory()
                .map_or(MIN_BALANCED_MEMORY, |total| total / 4)
                .clamp(MIN_BALANCED_MEMORY, MAX_BALANCED_MEMORY),
        }
    }

    fn priority(self) -> ThreadPriority {
        match self {
            Self::LowResource => ThreadPriority::Background,
            Self::Balanced => ThreadPriority::BelowNormal,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Job {
    pub id: ItemId,
    pub source: PathBuf,
}

#[derive(Clone, Debug)]
pub struct BatchRequest {
    pub jobs: Vec<Job>,
    pub options: ConversionOptions,
    pub output: OutputOptions,
    pub mode: PerformanceMode,
}

#[derive(Debug)]
pub enum BatchEvent {
    Progress {
        id: ItemId,
        stage: Stage,
    },
    Finished {
        id: ItemId,
        result: Result<ConversionReport>,
    },
    Completed,
}

#[derive(Debug)]
pub struct BatchHandle {
    cancel: CancelToken,
    completion: Receiver<()>,
}

impl BatchHandle {
    pub fn cancel(&self) {
        self.cancel.cancel();
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }

    pub fn wait(&self, timeout: Duration) -> bool {
        !matches!(
            self.completion.recv_timeout(timeout),
            Err(mpsc::RecvTimeoutError::Timeout)
        )
    }
}

struct WorkerContext<'a> {
    options: &'a ConversionOptions,
    output: &'a OutputOptions,
    budget: &'a MemoryBudget,
    cancel: &'a CancelToken,
    sink: &'a (dyn Fn(BatchEvent) + Send + Sync),
}

pub fn start_batch(
    request: BatchRequest,
    sink: impl Fn(BatchEvent) + Send + Sync + 'static,
) -> io::Result<BatchHandle> {
    let cancel = CancelToken::default();
    let (completed, completion) = mpsc::channel();
    let token = cancel.clone();
    thread::Builder::new().name("batch".into()).spawn(move || {
        run_batch(request, &token, &sink);
        sink(BatchEvent::Completed);
        let _ = completed.send(());
    })?;
    Ok(BatchHandle { cancel, completion })
}

fn run_batch(
    request: BatchRequest,
    cancel: &CancelToken,
    sink: &(dyn Fn(BatchEvent) + Send + Sync),
) {
    let worker_count = request.mode.workers().min(request.jobs.len());
    let budget = MemoryBudget::new(request.mode.memory());
    let context = WorkerContext {
        options: &request.options,
        output: &request.output,
        budget: &budget,
        cancel,
        sink,
    };
    let (sender, receiver) = mpsc::sync_channel::<Job>(worker_count);
    let receiver = Mutex::new(receiver);
    let priority = request.mode.priority();

    thread::scope(|scope| {
        let spawned = (0..worker_count)
            .filter(|index| {
                thread::Builder::new()
                    .name(format!("convert-{index}"))
                    .spawn_scoped(scope, || {
                        platform::set_thread_priority(priority);
                        run_worker(&receiver, &context);
                    })
                    .is_ok()
            })
            .count();
        for job in request.jobs {
            if spawned == 0 {
                process_job(&job, &context);
            } else if let Err(mpsc::SendError(job)) = sender.send(job) {
                (context.sink)(BatchEvent::Finished {
                    id: job.id,
                    result: Err(ConvertError::Internal),
                });
            }
        }
        drop(sender);
    });
}

fn run_worker(receiver: &Mutex<Receiver<Job>>, context: &WorkerContext) {
    loop {
        let next = receiver
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .recv();
        match next {
            Ok(job) => process_job(&job, context),
            Err(mpsc::RecvError) => return,
        }
    }
}

fn process_job(job: &Job, context: &WorkerContext) {
    let result = catch_unwind(AssertUnwindSafe(|| convert(job, context)))
        .unwrap_or(Err(ConvertError::Internal));
    (context.sink)(BatchEvent::Finished { id: job.id, result });
}

fn convert(job: &Job, context: &WorkerContext) -> Result<ConversionReport> {
    context.cancel.check()?;
    let info = conversion::probe(&job.source)?;
    let estimate = conversion::estimate_memory(&info, context.options);
    let _permit = context.budget.acquire(estimate, context.cancel)?;
    conversion::convert_file(
        &job.source,
        context.options,
        context.output,
        context.cancel,
        &|stage| (context.sink)(BatchEvent::Progress { id: job.id, stage }),
    )
}
