//! Where GPUI's tasks run: the event loop's thread, a pool, and a thread that keeps the timers.

use crate::queue::Tasks;
use android_activity::AndroidAppWaker;
use gpui::{PlatformDispatcher, Priority, RunnableVariant};
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use std::thread::{self, ThreadId};
use std::time::{Duration, Instant};

pub(crate) struct Dispatcher {
    main: Arc<Tasks>,
    waker: AndroidAppWaker,
    pool: Arc<Tasks>,
    timers: Sender<(Instant, RunnableVariant)>,
    thread: ThreadId,
}

impl Dispatcher {
    pub(crate) fn new(waker: AndroidAppWaker) -> (Self, Arc<Tasks>) {
        let (main, pool) = (Arc::<Tasks>::default(), Arc::<Tasks>::default());
        let workers = thread::available_parallelism().map_or(2, |n| n.get().max(2));
        for n in 0..workers {
            let pool = pool.clone();
            spawn(format!("worker-{n}"), move || loop {
                pool.wait().run();
            });
        }
        let (timers, asked) = channel::<(Instant, RunnableVariant)>();
        spawn("timers".into(), move || {
            crate::timers::run(asked, |task| task.run());
        });
        let tasks = main.clone();
        let dispatcher = Self {
            main,
            waker,
            pool,
            timers,
            thread: thread::current().id(),
        };
        (dispatcher, tasks)
    }
}

fn spawn(name: String, work: impl FnOnce() + Send + 'static) {
    thread::Builder::new()
        .name(name)
        .spawn(work)
        .expect("a thread");
}

impl PlatformDispatcher for Dispatcher {
    fn is_main_thread(&self) -> bool {
        thread::current().id() == self.thread
    }

    fn dispatch(&self, runnable: RunnableVariant, priority: Priority) {
        self.pool.add(priority, runnable);
    }

    fn dispatch_on_main_thread(&self, runnable: RunnableVariant, priority: Priority) {
        self.main.add(priority, runnable);
        self.waker.wake();
    }

    fn dispatch_after(&self, duration: Duration, runnable: RunnableVariant) {
        if let Err(refused) = self.timers.send((Instant::now() + duration, runnable)) {
            std::mem::forget(refused);
        }
    }

    fn spawn_realtime(&self, f: Box<dyn FnOnce() + Send>) {
        spawn("realtime".into(), f);
    }
}
