//! GPUI on Android: one window on the surface of `LauncherActivity`, a `NativeActivity`, drawn with
//! wgpu as on Linux. GPUI itself turns touches into taps, scrolling and flings.
#![cfg(target_os = "android")]

mod contacts;
mod dispatcher;
mod field;
mod input;
mod java;
pub mod pad;
mod platform;
mod queue;
mod timers;
mod window;

use std::sync::atomic::{AtomicU32, Ordering};

// Image requests can precede window creation. Stay within wgpu's baseline until the
// renderer has reported the device's actual limit.
static RENDERER_TEXTURE_LIMIT: AtomicU32 = AtomicU32::new(2048);

/// The largest image side the launcher's current GPU accepts, in physical pixels.
pub fn renderer_texture_limit() -> u32 {
    RENDERER_TEXTURE_LIMIT.load(Ordering::Relaxed)
}

pub(crate) fn set_renderer_texture_limit(limit: u32) {
    RENDERER_TEXTURE_LIMIT.store(limit, Ordering::Relaxed);
}

pub use android_activity::AndroidApp;
pub use field::Field;
pub use java::{activity, crash, on_opened, open_game, safe_insets, working};

/// The application on `app`'s surface. `scale` answers how many of the surface's pixels a logical
/// one is, from the surface's size and the screen's density (1 for 160 dots per inch).
pub fn application(app: AndroidApp, scale: fn((f32, f32), f32) -> f32) -> gpui::Application {
    gpui::Application::with_platform(platform::AndroidPlatform::new(app, scale))
}
