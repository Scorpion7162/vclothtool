use std::{
    cell::{Cell, OnceCell, RefCell},
    sync::{Arc, Mutex},
};

pub type Progress = Arc<Mutex<String>>;

// Each native worker lives for one operation. MCP and tests have no observer.
thread_local! {static STATUS: OnceCell<Progress>=const {OnceCell::new()};}

pub(crate) fn pool(max_workers: usize) -> anyhow::Result<rayon::ThreadPool> {
    let cancel = Cancellation::current();
    let snapshot = crate::snapshot::current();
    let workers = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(max_workers);
    Ok(rayon::ThreadPoolBuilder::new()
        .num_threads(workers)
        .start_handler(move |_| {
            crate::snapshot::attach(snapshot.clone());
            if let Some(token) = cancel.clone() {
                token.attach();
            }
        })
        .build()?)
}

pub fn current() -> Option<Progress> {
    STATUS.with(|slot| slot.get().cloned())
}

pub fn attach(status: Progress) {
    STATUS.with(|slot| {
        let _ = slot.set(status);
    });
}

pub fn report(message: std::fmt::Arguments<'_>) {
    STATUS.with(|slot| {
        if let Some(status) = slot.get() {
            *status.lock().unwrap_or_else(|e| e.into_inner()) = message.to_string();
        }
    })
}

#[test]
fn progress_is_local_to_each_worker() {
    let status = Progress::default();
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                attach(status.clone());
                report(format_args!("Saving {}", 1));
                report(format_args!("Saving {}", 2));
            })
            .join()
            .unwrap(); // Wait for the worker's thread-local destructor.
    });
    report(format_args!("Other operation"));
    assert_eq!(*status.lock().unwrap(), "Saving 2");
    assert_eq!(Arc::strong_count(&status), 1);
}

use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Default)]
pub struct Cancellation(Arc<AtomicU8>);
const RUNNING: u8 = 0;
const CANCELLED: u8 = 1;
const COMMITTING: u8 = 2;
thread_local! { static CANCELLATION: RefCell<Option<Cancellation>> = const {RefCell::new(None)}; }

impl Cancellation {
    pub fn current() -> Option<Self> {
        CANCELLATION.with_borrow(Clone::clone)
    }
    pub fn attach(self) {
        assert!(CANCELLATION.replace(Some(self)).is_none());
    }
    pub fn cancel(&self) {
        let _ = self
            .0
            .compare_exchange(RUNNING, CANCELLED, Ordering::AcqRel, Ordering::Acquire);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire) == CANCELLED
    }
    pub fn status(&self) -> Option<&'static str> {
        match self.0.load(Ordering::Acquire) {
            CANCELLED => Some("Cancelling…"),
            COMMITTING => Some("Finishing…"),
            _ => None,
        }
    }
}

pub(crate) fn copy(
    mut input: impl std::io::Read,
    mut output: impl std::io::Write,
) -> anyhow::Result<u64> {
    let mut buffer = [0u8; 65536];
    let mut total = 0;
    loop {
        checkpoint()?;
        match input.read(&mut buffer) {
            Ok(0) => return Ok(total),
            Ok(n) => {
                output.write_all(&buffer[..n])?;
                total += n as u64;
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error.into()),
        }
    }
}

// A Rayon worker may handle several projects, or nested work while waiting.
pub(crate) fn with_cancellation<T>(token: Option<Cancellation>, run: impl FnOnce() -> T) -> T {
    struct Restore(Option<Cancellation>);
    impl Drop for Restore {
        fn drop(&mut self) {
            CANCELLATION.replace(self.0.take());
        }
    }
    let _restore = Restore(CANCELLATION.replace(token));
    run()
}

pub fn checkpoint() -> anyhow::Result<()> {
    CANCELLATION.with_borrow(|slot| {
        anyhow::ensure!(
            !slot.as_ref().is_some_and(Cancellation::is_cancelled),
            "Cancelled. Project unchanged."
        );
        Ok(())
    })
}

// Nested importers rename their results into a private temporary directory.
// That rename must still respect cancellation without committing the outer job.
thread_local! { static STAGING: Cell<bool> = const { Cell::new(false) }; }

pub(crate) fn private_stage<T>(run: impl FnOnce() -> T) -> T {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            STAGING.set(self.0);
        }
    }
    let _restore = Restore(STAGING.replace(true));
    run()
}

// Only one of cancellation and publication can win.
pub fn begin_commit() -> anyhow::Result<()> {
    if STAGING.get() {
        return checkpoint();
    }
    CANCELLATION.with_borrow(|slot| {
        if let Some(c) = slot {
            anyhow::ensure!(
                // Import may already have published the project before opening it.
                matches!(
                    c.0.compare_exchange(RUNNING, COMMITTING, Ordering::AcqRel, Ordering::Acquire),
                    Ok(_) | Err(COMMITTING)
                ),
                "Cancelled. Project unchanged."
            );
        }
        Ok(())
    })
}

#[test]
fn nested_private_publication_preserves_cancellation_until_outer_commit() {
    for cancel in [true, false] {
        let token = Cancellation::default();
        with_cancellation(Some(token.clone()), || {
            private_stage(|| {
                private_stage(begin_commit).unwrap();
                begin_commit().unwrap();
                assert!(token.status().is_none());
                if cancel {
                    token.cancel();
                    assert!(begin_commit().is_err());
                }
            });
            assert_eq!(begin_commit().is_err(), cancel);
            token.cancel();
            assert_eq!(token.is_cancelled(), cancel);
        });
    }
}

#[test]
fn cancellation_cannot_race_publication() {
    for cancel_first in [true, false] {
        std::thread::spawn(move || {
            let handle = Cancellation::default();
            handle.clone().attach();
            checkpoint().unwrap();
            if cancel_first {
                handle.cancel();
            }
            assert_eq!(begin_commit().is_err(), cancel_first);
            handle.cancel();
            assert_eq!(checkpoint().is_err(), cancel_first);
            assert_eq!(begin_commit().is_err(), cancel_first);
        })
        .join()
        .unwrap();
    }
}

#[test]
fn reused_worker_restores_cancellation_after_each_batch() {
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .unwrap();
    let stopped = Cancellation::default();
    stopped.cancel();
    pool.install(|| {
        with_cancellation(Some(stopped), || {
            assert!(checkpoint().is_err());
            with_cancellation(None, || assert!(checkpoint().is_ok()));
            assert!(checkpoint().is_err());
        });
    });
    pool.install(|| assert!(Cancellation::current().is_none()));
}
