//! One GPUI frame per Android display tick, requested only while there is work.

use std::cell::Cell;
use std::ffi::{c_long, c_void};
use std::rc::Rc;
use std::time::{Duration, Instant};

const FALLBACK_INTERVAL: Duration = Duration::from_nanos(16_666_667);

#[derive(Default)]
struct Signal {
    pending: Cell<bool>,
    ready: Cell<bool>,
}

impl Signal {
    fn request(&self) -> bool {
        if self.pending.get() || self.ready.get() {
            return false;
        }
        self.pending.set(true);
        true
    }

    fn delivered(&self) {
        self.pending.set(false);
        self.ready.set(true);
    }

    fn take(&self) -> bool {
        self.ready.replace(false)
    }
}

#[link(name = "android")]
extern "C" {
    fn AChoreographer_getInstance() -> *mut c_void;
    fn AChoreographer_postFrameCallback(
        choreographer: *mut c_void,
        callback: unsafe extern "C" fn(c_long, *mut c_void),
        data: *mut c_void,
    );
}

unsafe extern "C" fn display_tick(_: c_long, data: *mut c_void) {
    // SAFETY: request transfers exactly one Rc to this one-shot callback. Android invokes it
    // on the same looper thread that owns the cells, even if the window has gone away meanwhile.
    let signal = unsafe { Rc::from_raw(data.cast::<Signal>()) };
    signal.delivered();
}

pub(super) struct FrameClock {
    choreographer: *mut c_void,
    signal: Rc<Signal>,
    fallback_due: Cell<Option<Instant>>,
}

impl FrameClock {
    pub(super) fn new() -> Self {
        Self {
            // SAFETY: android-activity creates this thread's looper before running the platform.
            // These entry points are available since API 24, below the app's minimum API 26.
            choreographer: unsafe { AChoreographer_getInstance() },
            signal: Rc::default(),
            fallback_due: Cell::new(None),
        }
    }

    /// Arms one callback and tells the event loop how long it can wait. The looper delivers
    /// native Choreographer callbacks inside AndroidApp::poll_events.
    pub(super) fn wait(&self) -> Option<Duration> {
        if self.choreographer.is_null() {
            let due = self.fallback_due.get().unwrap_or_else(|| {
                let due = Instant::now() + FALLBACK_INTERVAL;
                self.fallback_due.set(Some(due));
                due
            });
            return Some(due.saturating_duration_since(Instant::now()));
        }
        if self.signal.request() {
            let data = Rc::into_raw(self.signal.clone())
                .cast_mut()
                .cast::<c_void>();
            // SAFETY: this is the current thread's Choreographer. The callback owns data's Rc.
            unsafe { AChoreographer_postFrameCallback(self.choreographer, display_tick, data) };
        }
        self.signal.ready.get().then_some(Duration::ZERO)
    }

    pub(super) fn take_ready(&self) -> bool {
        if self.choreographer.is_null() {
            let ready = self
                .fallback_due
                .get()
                .is_some_and(|due| Instant::now() >= due);
            if ready {
                self.fallback_due.set(None);
            }
            ready
        } else {
            self.signal.take()
        }
    }

    pub(super) fn idle(&self) {
        self.signal.ready.set(false);
        self.fallback_due.set(None);
    }
}

#[cfg(test)]
mod tests {
    use super::{display_tick, FrameClock, Signal};
    use std::cell::Cell;
    use std::ptr;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    #[test]
    fn coalesces_demand_until_the_display_tick_is_consumed() {
        let signal = Signal::default();
        assert!(signal.request());
        assert!(!signal.request());
        assert!(!signal.take());
        signal.delivered();
        assert!(!signal.request());
        assert!(signal.take());
        assert!(!signal.take());
        assert!(signal.request());
    }

    #[test]
    fn fallback_waits_for_its_deadline_and_idles_without_frames() {
        let clock = FrameClock {
            choreographer: ptr::null_mut(),
            signal: Rc::default(),
            fallback_due: Cell::new(None),
        };
        assert!(!clock.take_ready());
        assert!(clock.wait().unwrap() > Duration::ZERO);
        assert!(!clock.take_ready());
        clock
            .fallback_due
            .set(Some(Instant::now() - Duration::from_millis(1)));
        assert!(clock.take_ready());
        assert!(!clock.take_ready());
        clock.wait();
        clock.idle();
        assert!(!clock.take_ready());
    }

    #[test]
    fn one_shot_callback_releases_its_owned_signal_reference() {
        let signal = Rc::new(Signal::default());
        let data = Rc::into_raw(signal.clone()).cast_mut().cast();
        assert_eq!(Rc::strong_count(&signal), 2);
        // SAFETY: data contains the same owned Rc that Android's one-shot callback receives.
        unsafe { display_tick(0, data) };
        assert_eq!(Rc::strong_count(&signal), 1);
        assert!(signal.take());
    }

    #[test]
    fn idle_callback_does_not_keep_generating_frames() {
        let signal = Signal::default();
        assert!(signal.request());
        signal.delivered();
        assert!(signal.take());
        for _ in 0..10 {
            assert!(!signal.take());
        }
        assert!(signal.request());
        signal.delivered();
        assert!(signal.take());
    }
}
