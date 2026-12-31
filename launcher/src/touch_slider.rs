//! Claim a direct drag only when a finger lands on a live slider. GPUI would
//! otherwise interpret movement as scrolling, or synthesize a click on lift.
use super::*;
use gpui::{canvas, HitboxBehavior, TouchDragEvent, TouchPhase};
use std::{cell::Cell, rc::Rc};

/// Keep the original value with this control across repaints, including when
/// the finger moves outside the track. The caller restores it on cancellation.
pub(super) fn track<T: 'static>(
    key: &'static str,
    area: Rc<Cell<Option<Bounds<Pixels>>>>,
    enabled: bool,
    cx: &Context<Launcher>,
    begin: impl Fn(&mut Launcher, Point<Pixels>) -> T + 'static,
    update: impl Fn(&mut Launcher, &TouchDragEvent, &T, &mut Window, &mut Context<Launcher>) + 'static,
) -> impl IntoElement {
    let view = cx.weak_entity();
    canvas(
        move |bounds, window, cx| {
            area.set(Some(bounds));
            let hit = window.insert_hitbox(bounds, HitboxBehavior::Normal);
            let original = window.use_keyed_state(key, cx, |_, _| Cell::new(None::<T>));
            (hit, original)
        },
        move |_, (hit, original), window, _| {
            window.on_mouse_event(move |ev: &TouchDragEvent, phase, window, cx| {
                if !phase.bubble() {
                    return;
                }
                let value = if ev.phase == TouchPhase::Started {
                    if !enabled || !hit.is_hovered_at(ev.start_position, window) {
                        return;
                    }
                    window.prevent_default();
                    window.blur(cx);
                    view.update(cx, |this, _| begin(this, ev.start_position))
                        .ok()
                } else {
                    original.read(cx).take()
                };
                let Some(value) = value else { return };
                cx.stop_propagation();
                let _ = view.update(cx, |this, cx| update(this, ev, &value, window, cx));
                if matches!(ev.phase, TouchPhase::Started | TouchPhase::Moved) {
                    original.read(cx).set(Some(value));
                }
            });
        },
    )
    .absolute()
    .size_full()
}
