use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

pub type Progress = Arc<Mutex<String>>;

// Native workers attach once. Reused MCP workers reset their message for each observed request.
thread_local! {static STATUS: RefCell<Option<Progress>> = const {RefCell::new(None)};}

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
    STATUS.with_borrow(Clone::clone)
}

pub fn attach(status: Progress) {
    STATUS.set(Some(status));
}

pub(crate) fn with_progress<T>(status: Progress, run: impl FnOnce() -> T) -> T {
    struct Restore(Option<Progress>);
    impl Drop for Restore {
        fn drop(&mut self) {
            STATUS.set(self.0.take());
        }
    }
    let _restore = Restore(STATUS.replace(Some(status)));
    run()
}

pub fn report(message: std::fmt::Arguments<'_>) {
    STATUS.with_borrow(|slot| {
        if let Some(status) = slot {
            use std::fmt::Write;
            // Reuse capacity across per-asset reports, including the changing counters.
            let mut text = status.lock().unwrap_or_else(|e| e.into_inner());
            text.clear();
            text.write_fmt(message).expect("formatting progress failed");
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
                report(format_args!("Saving project {}", 1));
                let capacity = status.lock().unwrap().capacity();
                report(format_args!("Saving {}", 2));
                assert_eq!(status.lock().unwrap().capacity(), capacity);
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
const STOP_AFTER_COMMIT: u8 = COMMITTING | CANCELLED;
thread_local! { static CANCELLATION: RefCell<Option<Cancellation>> = const {RefCell::new(None)}; }

impl Cancellation {
    pub fn current() -> Option<Self> {
        CANCELLATION.with_borrow(Clone::clone)
    }
    pub fn attach(self) {
        assert!(CANCELLATION.replace(Some(self)).is_none());
    }
    pub fn cancel(&self) {
        // Finish an active publication, but remember cancellation for the next batch step.
        self.0.fetch_or(CANCELLED, Ordering::AcqRel);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire) == CANCELLED
    }
    pub fn status(&self) -> Option<&'static str> {
        match self.0.load(Ordering::Acquire) {
            CANCELLED => Some("Cancelling…"),
            COMMITTING | STOP_AFTER_COMMIT => Some("Finishing…"),
            _ => None,
        }
    }
}

pub(crate) fn next_batch_step() -> anyhow::Result<()> {
    CANCELLATION.with_borrow(|slot| {
        if let Some(token) = slot {
            token.0.fetch_and(!COMMITTING, Ordering::AcqRel);
        }
    });
    checkpoint()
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
thread_local! { static STAGING: RefCell<Option<PathBuf>> = const { RefCell::new(None) }; }

pub(crate) fn staging_destination() -> Option<PathBuf> {
    STAGING.with_borrow(Clone::clone)
}

pub(crate) fn private_stage<T>(destination: &Path, run: impl FnOnce() -> T) -> T {
    struct Restore(Option<PathBuf>);
    impl Drop for Restore {
        fn drop(&mut self) {
            STAGING.set(self.0.take());
        }
    }
    let _restore = Restore(STAGING.replace(Some(destination.to_owned())));
    run()
}

// Only one of cancellation and publication can win.
pub fn begin_commit() -> anyhow::Result<()> {
    if STAGING.with_borrow(Option::is_some) {
        return checkpoint();
    }
    CANCELLATION.with_borrow(|slot| {
        if let Some(c) = slot {
            anyhow::ensure!(
                // Import may already have published the project before opening it.
                matches!(
                    c.0.compare_exchange(RUNNING, COMMITTING, Ordering::AcqRel, Ordering::Acquire),
                    Ok(_) | Err(COMMITTING | STOP_AFTER_COMMIT)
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
            private_stage(Path::new("outer"), || {
                private_stage(Path::new("inner"), begin_commit).unwrap();
                assert_eq!(staging_destination().as_deref(), Some(Path::new("outer")));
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

#[test]
fn cancellation_during_publication_blocks_the_next_batch_step() {
    let token = Cancellation::default();
    with_cancellation(Some(token.clone()), || {
        begin_commit().unwrap();
        next_batch_step().unwrap();
        assert_eq!(token.status(), None);
        begin_commit().unwrap();
        token.cancel();
        begin_commit().unwrap();
        checkpoint().unwrap();
        assert!(next_batch_step().is_err());
        assert!(begin_commit().is_err());
    });
}
