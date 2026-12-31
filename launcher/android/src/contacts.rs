//! Android reuses pointer IDs after lift. GPUI requires a new ID for every contact,
//! even when two taps arrive in the same input batch.

#[derive(Default)]
pub(crate) struct Contacts<P> {
    next: u64,
    active: Vec<Contact<P>>,
}

struct Contact<P> {
    pointer: i32,
    id: u64,
    position: P,
}

impl<P> Contacts<P> {
    /// The caller cancels a stale gesture before accepting a fresh Android DOWN.
    /// After cancellation, ignore all POINTER_DOWN events until that fresh DOWN.
    pub(crate) fn start(&mut self, pointer: i32, position: P, first: bool) -> Option<u64> {
        if first != self.active.is_empty() || self.active.iter().any(|c| c.pointer == pointer) {
            return None;
        }
        self.next = self.next.checked_add(1)?;
        self.active.push(Contact {
            pointer,
            id: self.next,
            position,
        });
        Some(self.next)
    }

    pub(crate) fn moved(&mut self, pointer: i32, position: P) -> Option<u64> {
        let contact = self.active.iter_mut().find(|c| c.pointer == pointer)?;
        contact.position = position;
        Some(contact.id)
    }

    pub(crate) fn end(&mut self, pointer: i32) -> Option<u64> {
        let index = self.active.iter().position(|c| c.pointer == pointer)?;
        Some(self.active.remove(index).id)
    }

    /// Some lifecycle transitions arrive without ACTION_CANCEL. Unwind every finger
    /// at its last known position in the original surface's coordinate system.
    pub(crate) fn cancel(&mut self) -> impl Iterator<Item = (u64, P)> + '_ {
        self.active.drain(..).map(|c| (c.id, c.position))
    }
}

#[cfg(test)]
mod tests {
    use super::Contacts;

    #[test]
    fn repeated_taps_get_distinct_touch_ids() {
        let mut fingers = Contacts::default();
        let first = fingers.start(0, (10, 20), true).unwrap();
        assert_eq!(fingers.end(0), Some(first));
        let second = fingers.start(0, (10, 20), true).unwrap();
        assert_ne!(second, first);
    }

    #[test]
    fn lifting_one_finger_keeps_the_other_even_when_indices_shift() {
        let mut fingers = Contacts::default();
        let first = fingers.start(8, (1, 2), true).unwrap();
        let second = fingers.start(2, (4, 5), false).unwrap();
        assert_ne!(first, second);
        assert_eq!(fingers.start(2, (5, 6), false), None);
        assert_eq!(fingers.end(8), Some(first));
        assert_eq!(fingers.moved(2, (5, 6)), Some(second));
        assert_eq!(fingers.end(2), Some(second));
        assert_eq!(fingers.cancel().count(), 0);
    }

    #[test]
    fn interrupted_gestures_cancel_once_and_cannot_resume_or_click() {
        let mut fingers = Contacts::default();
        let first = fingers.start(0, (10, 20), true).unwrap();
        let second = fingers.start(1, (80, 90), false).unwrap();
        fingers.moved(0, (20, 35));
        assert_eq!(
            fingers.cancel().collect::<Vec<_>>(),
            [(first, (20, 35)), (second, (80, 90))]
        );
        assert_eq!(fingers.cancel().count(), 0);
        assert_eq!(fingers.moved(1, (81, 92)), None);
        assert_eq!(fingers.start(2, (5, 6), false), None);
        assert_eq!(fingers.end(0), None);
        let fresh = fingers.start(0, (7, 8), true).unwrap();
        assert!(![first, second].contains(&fresh));
    }
}
