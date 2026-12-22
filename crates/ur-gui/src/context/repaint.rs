use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// When the next frame is needed. Until then nothing changes, and the application can sleep.
/// Input always calls for a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repaint {
    /// Right away: something is moving, or has not found its final place yet.
    Now,
    /// After this time.
    After(Duration),
    /// Only on input.
    Idle,
}

/// Collects what a frame asks for.
#[derive(Debug, Default)]
pub(crate) struct RepaintRequests {
    now: bool,
    /// In seconds.
    after: Option<f32>,
}

impl RepaintRequests {
    pub fn now(&mut self) {
        self.now = true;
    }

    pub fn after(&mut self, seconds: f32) {
        let seconds = seconds.max(0.0);
        self.after = Some(self.after.map_or(seconds, |after| after.min(seconds)));
    }

    /// The sum of all requests, which are forgotten.
    pub fn take(&mut self) -> Repaint {
        let Self { now, after } = std::mem::take(self);
        match after {
            _ if now => Repaint::Now,
            // Rounded up, so that the time really is over when the frame comes.
            Some(seconds) => Repaint::After(
                Duration::try_from_secs_f32(seconds + 0.000_5).unwrap_or(Duration::MAX),
            ),
            None => Repaint::Idle,
        }
    }
}

type Waker = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct Shared {
    requested: AtomicBool,
    waker: Mutex<Option<Waker>>,
}

/// Asks for a frame from any thread, for example when a download has made progress. Get one
/// from [`Context::repaint_handle`](super::Context::repaint_handle).
#[derive(Clone, Default)]
pub struct RepaintHandle(Arc<Shared>);

impl fmt::Debug for RepaintHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RepaintHandle")
            .field("requested", &self.0.requested)
            .finish_non_exhaustive()
    }
}

impl RepaintHandle {
    /// Requests a frame. Several requests before the next frame are as good as one.
    pub fn request(&self) {
        if self.0.requested.swap(true, Ordering::AcqRel) {
            return;
        }
        // Not called while holding the lock, since it is the application's code.
        let waker = self.lock().clone();
        if let Some(waker) = waker {
            waker();
        }
    }

    pub(super) fn set_waker(&self, waker: Waker) {
        *self.lock() = Some(waker);
    }

    /// Requests up to now have been taken care of.
    pub(super) fn clear(&self) {
        self.0.requested.store(false, Ordering::Release);
    }

    /// Whether a frame was requested since the last one has started.
    pub fn is_requested(&self) -> bool {
        self.0.requested.load(Ordering::Acquire)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Waker>> {
        self.0.waker.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
