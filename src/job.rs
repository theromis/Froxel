//! Work off the window's thread: a thread with a name, and in the browser,
//! where the page has only one, work that waits until the window has drawn
//! that it is busy ([`waiting`]).

#[cfg(target_arch = "wasm32")]
pub(crate) use waiting::{next_frame, spawn, Job};

/// Work on its own thread.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct Job<T>(std::thread::JoinHandle<T>);

/// Start `run`. `stack` is the thread's stack in bytes, for work that
/// recurses deeply.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn spawn<T: Send + 'static>(
    name: &str,
    stack: Option<usize>,
    run: impl FnOnce() -> T + Send + 'static,
) -> std::io::Result<Job<T>> {
    let mut thread = std::thread::Builder::new().name(name.into());
    if let Some(stack) = stack {
        thread = thread.stack_size(stack);
    }
    thread.spawn(run).map(Job)
}

#[cfg(not(target_arch = "wasm32"))]
impl<T> Job<T> {
    pub(crate) fn is_finished(&self) -> bool {
        self.0.is_finished()
    }

    /// The result; `Err` when the work panicked.
    pub(crate) fn join(self) -> std::thread::Result<T> {
        self.0.join()
    }
}

/// The browser's jobs. Asking [`Job::is_finished`] runs the work once the
/// window has drawn a frame since the start, so a spinner is on screen while
/// the page stands still. A dropped job never runs: of a dragged slider's
/// jobs only the last one does.
#[cfg(any(target_arch = "wasm32", test))]
mod waiting {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Mutex, MutexGuard, PoisonError};

    static FRAME: AtomicU64 = AtomicU64::new(0);

    /// The window begins a frame.
    pub(crate) fn next_frame() {
        FRAME.fetch_add(1, Ordering::Relaxed);
    }

    enum Step<T> {
        Waiting(Box<dyn FnOnce() -> T + Send>),
        Running,
        Done(T),
    }

    pub(crate) struct Job<T> {
        /// The frame that started it.
        from: u64,
        step: Mutex<Step<T>>,
    }

    pub(crate) fn spawn<T: Send + 'static>(
        _name: &str,
        _stack: Option<usize>,
        run: impl FnOnce() -> T + Send + 'static,
    ) -> std::io::Result<Job<T>> {
        Ok(Job {
            from: FRAME.load(Ordering::Relaxed),
            step: Mutex::new(Step::Waiting(Box::new(run))),
        })
    }

    impl<T> Job<T> {
        fn step(&self) -> MutexGuard<'_, Step<T>> {
            self.step.lock().unwrap_or_else(PoisonError::into_inner)
        }

        pub(crate) fn is_finished(&self) -> bool {
            let mut step = self.step();
            if matches!(*step, Step::Waiting(_)) {
                // The frame that started it may run inside an input event,
                // which draws nothing yet.
                if FRAME.load(Ordering::Relaxed) < self.from + 2 {
                    return false;
                }
                // The work runs without the lock, for what it may ask itself.
                let work = std::mem::replace(&mut *step, Step::Running);
                drop(step);
                let done = finish(work);
                *self.step() = done;
                return true;
            }
            matches!(*step, Step::Done(_))
        }

        /// The result, worked out now when it is still waiting.
        pub(crate) fn join(self) -> std::thread::Result<T> {
            let step = self.step.into_inner();
            match finish(step.unwrap_or_else(PoisonError::into_inner)) {
                Step::Done(value) => Ok(value),
                _ => Err(Box::new("the work is still running")),
            }
        }
    }

    fn finish<T>(step: Step<T>) -> Step<T> {
        match step {
            Step::Waiting(run) => Step::Done(run()),
            step => step,
        }
    }
}

#[cfg(test)]
#[path = "../tests/job.rs"]
mod tests;
