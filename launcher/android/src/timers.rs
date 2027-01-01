//! Delayed work must run when due, even while new timers keep arriving.

use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Instant;

pub(crate) fn run<T>(asked: Receiver<(Instant, T)>, mut run: impl FnMut(T)) {
    // Deadline first, then request order for equal deadlines.
    let mut waiting = BTreeMap::new();
    let mut sequence = 0_u64;
    loop {
        let next = waiting
            .first_key_value()
            .map(|(&(due, _), _): (&(Instant, u64), _)| due);
        if next.is_some_and(|due| due <= Instant::now()) {
            // Receiving first lets a busy channel indefinitely postpone overdue work:
            // even recv_timeout(Duration::ZERO) returns queued messages before Timeout.
            if let Some((_, task)) = waiting.pop_first() {
                run(task);
            }
            continue;
        }
        let answer = match next {
            Some(due) => asked.recv_timeout(due.saturating_duration_since(Instant::now())),
            None => asked.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match answer {
            Ok((due, task)) => {
                waiting.insert((due, sequence), task);
                sequence = sequence.wrapping_add(1);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::run;
    use std::sync::mpsc::channel;
    use std::time::{Duration, Instant};

    #[test]
    fn due_work_runs_before_accepting_the_rest_of_a_busy_timer_channel() {
        let (send, receive) = channel();
        let now = Instant::now();
        send.send((now - Duration::from_secs(1), 0)).unwrap();
        for later in 1..1000 {
            send.send((now + Duration::from_secs(3600), later)).unwrap();
        }
        drop(send);
        let mut completed = Vec::new();
        run(receive, |task| completed.push(task));
        // The timer must fire while the channel still has later requests to receive.
        // Closing the sender must not make the queued, overdue timer disappear.
        assert_eq!(completed, [0]);
    }
}
