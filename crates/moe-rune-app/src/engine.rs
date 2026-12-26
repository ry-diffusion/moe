//! The engine of the browser (ADR 0194) as this window has it: the setting and the download. Its pages are the owner's (ADR 0197).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use moe_engine::install::{self, Pin};
use moe_rune::browser::{Engine, EngineHas};
use rune::Waker;

/// What a download is at.
#[derive(Default)]
enum Job {
    #[default]
    Idle,
    Getting(u64),
    Failed(String),
}

pub(crate) struct Files {
    root: PathBuf,
    data: PathBuf,
    pin: Option<Pin>,
    /// The folder with the engine's programs, when this Moe carries them.
    programs: Option<PathBuf>,
    job: Arc<Mutex<Job>>,
    cancel: Arc<AtomicBool>,
}

fn job(job: &Mutex<Job>) -> MutexGuard<'_, Job> {
    job.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Files {
    pub(crate) fn new(data: &Path) -> Self {
        Self {
            root: install::root(data),
            data: data.to_path_buf(),
            pin: install::pin(),
            programs: moe_daemon::views::carried_programs(),
            job: Arc::default(),
            cancel: Arc::default(),
        }
    }
}

impl Engine for Files {
    fn has(&self) -> EngineHas {
        let Some(pin) = self.pin else {
            return EngineHas::Unsupported;
        };
        let (download, disk) = (pin.bytes, pin.unpacked);
        match &*job(&self.job) {
            Job::Getting(done) => {
                return EngineHas::Getting {
                    done: *done,
                    total: pin.bytes,
                };
            }
            Job::Failed(why) => {
                let why = why.clone();
                return EngineHas::Failed {
                    why,
                    download,
                    disk,
                };
            }
            Job::Idle => {}
        }
        // A Moe that carries no programs does not run the ones that are there.
        if self.programs.is_none() {
            EngineHas::NoPrograms
        } else if install::installed(&self.root, &pin).is_some() {
            EngineHas::Installed {
                version: pin.version.into(),
            }
        } else {
            EngineHas::Absent { download, disk }
        }
    }

    fn on(&self) -> bool {
        install::enabled(&self.data)
    }

    fn set_on(&self, on: bool) {
        if let Err(e) = install::set_enabled(&self.data, on) {
            tracing::warn!(error = %e, on, "the browser engine setting was not kept");
        }
    }

    fn install(&self, news: Waker) {
        let (Some(pin), Some(programs)) = (self.pin, self.programs.clone()) else {
            return;
        };
        {
            let mut at = job(&self.job);
            if matches!(*at, Job::Getting(_)) {
                return;
            }
            *at = Job::Getting(0);
        }
        self.cancel.store(false, Ordering::Relaxed);
        let (root, at, cancel) = (self.root.clone(), self.job.clone(), self.cancel.clone());
        let download = std::thread::Builder::new().name("moe-engine-download".into());
        let started = download.spawn(move || {
            let done = install::install(&root, &pin, &programs, &cancel, &|done| {
                *job(&at) = Job::Getting(done);
                news();
            });
            *job(&at) = match done {
                Ok(_) | Err(install::Error::Canceled) => Job::Idle,
                Err(e) => {
                    tracing::warn!(error = %e, "the browser engine was not installed");
                    Job::Failed(e.to_string())
                }
            };
            news();
        });
        if let Err(e) = started {
            *job(&self.job) = Job::Failed(e.to_string());
        }
    }

    fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    fn remove(&self) {
        if let Err(e) = install::remove(&self.root) {
            *job(&self.job) = Job::Failed(e.to_string());
        }
    }
}
