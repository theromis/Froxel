//! A value built once on its own thread, for work too long for the window's:
//! a phone's driver takes seconds to compile the path tracer's shaders. A
//! browser has no thread for it and builds the value between two frames.

use std::sync::mpsc::{channel, Receiver, TryRecvError};

#[derive(Default)]
pub(crate) enum Background<T> {
    #[default]
    Idle,
    Building(Receiver<T>),
    Ready(T),
    /// The build panicked, came to nothing, or did not start. It is not
    /// retried.
    Failed,
}

#[cfg(not(target_arch = "wasm32"))]
impl<T: Send + 'static> Background<T> {
    /// Start `build` on the first call, then take its value once it is done.
    /// `wake` runs on that thread after the build, also after a panic, so an
    /// idle window comes back for the result.
    pub(crate) fn poll(
        &mut self,
        build: impl FnOnce() -> T + Send + 'static,
        wake: impl FnOnce() + Send + 'static,
    ) {
        match self {
            Self::Idle => {
                let (send, receive) = channel();
                let spawned = std::thread::Builder::new()
                    .name("froxel-render-setup".into())
                    // Shader compilers recurse deeply.
                    .stack_size(8 << 20)
                    .spawn(move || {
                        // Dropped last to first: the wake follows the value or,
                        // after a panic, the hang-up.
                        let _wake = Wake(Some(wake));
                        let send = send;
                        let _ = send.send(build());
                    });
                *self = match spawned {
                    Ok(_) => Self::Building(receive),
                    Err(_) => Self::Failed,
                };
            }
            _ => self.receive(),
        }
    }
}

#[cfg(target_arch = "wasm32")]
impl<T: 'static> Background<T> {
    /// Start `build` on the first call, then take its value once it is done.
    /// `None` from it is a failure. `wake` runs after it.
    pub(crate) fn poll(
        &mut self,
        build: impl std::future::Future<Output = Option<T>> + 'static,
        wake: impl FnOnce() + 'static,
    ) {
        if !matches!(self, Self::Idle) {
            return self.receive();
        }
        let (send, receive) = channel();
        wasm_bindgen_futures::spawn_local(async move {
            // Dropped last to first, as on a thread.
            let _wake = Wake(Some(wake));
            let send = send;
            if let Some(value) = build.await {
                let _ = send.send(value);
            }
        });
        *self = Self::Building(receive);
    }
}

impl<T> Background<T> {
    /// Take the value if the build has ended.
    fn receive(&mut self) {
        if let Self::Building(receive) = self {
            match receive.try_recv() {
                Ok(value) => *self = Self::Ready(value),
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => *self = Self::Failed,
            }
        }
    }

    pub(crate) fn is_building(&self) -> bool {
        matches!(self, Self::Building(_))
    }

    pub(crate) fn ready(&mut self) -> Option<&mut T> {
        match self {
            Self::Ready(value) => Some(value),
            _ => None,
        }
    }
}

/// Calls its function when dropped, so an unwinding build wakes the window.
struct Wake<F: FnOnce()>(Option<F>);

impl<F: FnOnce()> Drop for Wake<F> {
    fn drop(&mut self) {
        if let Some(wake) = self.0.take() {
            wake();
        }
    }
}

#[cfg(test)]
#[path = "../tests/background.rs"]
mod tests;
