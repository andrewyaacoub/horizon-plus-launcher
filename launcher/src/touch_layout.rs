//! Launcher geometry in logical pixels. The platform already accounts for display density.
use std::cell::Cell;

/// Controls stay clear of a display cutout while the scene fills the surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SafeArea {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub width: f32,
    pub height: f32,
}

impl SafeArea {
    pub fn new(width: f32, height: f32, scale: f32, insets: [i32; 4]) -> Self {
        let width = width.max(0.);
        let height = height.max(0.);
        let scale = scale.max(1.);
        let [left, top, right, bottom] = insets.map(|v| v.max(0) as f32 / scale);
        let left = left.min(width);
        let top = top.min(height);
        let right = right.min(width - left);
        let bottom = bottom.min(height - top);
        Self {
            left,
            top,
            right,
            bottom,
            width: width - left - right,
            height: height - top - bottom,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Layout {
    pub touch: bool,
    pub narrow: bool,
    pub short: bool,
    pub drawer: bool,
    pub width: f32,
    pub height: f32,
    pub gutter: f32,
    pub rail: f32,
}

impl Layout {
    fn new(width: f32, height: f32, touch: bool, desktop_rail: f32, desktop_gutter: f32) -> Self {
        let short = touch && height < 500.;
        let narrow = touch && width < 600.;
        // Leave at least 744 px for the page when pinning the labelled sidebar.
        let drawer = touch && (width < 1024. || short);
        let rail = if drawer {
            0.
        } else if touch {
            248.
        } else {
            desktop_rail
        };
        let gutter = if !touch {
            desktop_gutter
        } else if narrow || short {
            8.
        } else {
            16.
        };
        Self {
            touch,
            narrow,
            short,
            drawer,
            width,
            height,
            gutter,
            rail,
        }
    }

    pub fn content_width(self) -> f32 {
        (self.width - self.rail - 2. * self.gutter).max(0.)
    }

    pub fn target(self, desktop: f32) -> f32 {
        if self.touch {
            desktop.max(48.)
        } else {
            desktop
        }
    }

    pub fn popup_height(self, top: f32) -> f32 {
        (self.height - top - 8.).max(0.)
    }

    /// Keep a popup inside the safe viewport, including its dismiss margins.
    pub fn popup_width(self, preferred: f32) -> f32 {
        preferred.max(0.).min((self.width - 16.).max(0.))
    }

    /// Touch settings fill the safe viewport. Desktop settings sit inside a capped dialog.
    pub fn settings_pane_width(self, sidebar: bool) -> f32 {
        let margin = if self.touch { self.gutter } else { 24. };
        let inner = if self.touch {
            self.width - 2. * margin
        } else {
            (self.width - 2. * margin).min(960.) - 36.
        };
        (inner - if sidebar { 232. } else { 0. }).max(0.)
    }
}

// Set once per render, like the current glass palette. Each window supplies its own size.
thread_local! {
    static CURRENT: Cell<Layout> = Cell::new(Layout::default());
}

pub(crate) fn current() -> Layout {
    CURRENT.get()
}

pub(crate) fn native_or_preview() -> bool {
    static PREVIEW: std::sync::LazyLock<bool> =
        std::sync::LazyLock::new(|| std::env::var("HORIZON_LAUNCHER_TOUCH").as_deref() == Ok("1"));
    cfg!(any(target_os = "android", target_os = "ios")) || *PREVIEW
}

pub(crate) fn begin(
    width: f32,
    height: f32,
    touch: bool,
    desktop_rail: f32,
    desktop_gutter: f32,
) -> Layout {
    let layout = Layout::new(width, height, touch, desktop_rail, desktop_gutter);
    CURRENT.set(layout);
    layout
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phones_use_the_full_page_and_allow_room_for_a_dismiss_tap() {
        for width in [320., 360., 390., 412., 480.] {
            let layout = begin(width, 780., true, 80., 32.);
            assert!(layout.drawer && layout.narrow && !layout.short);
            assert_eq!(layout.content_width(), width - 16.);
            assert!(width - 248. >= layout.target(32.));
            assert_eq!(current(), layout);
        }
    }

    #[test]
    fn rotation_reflows_even_when_only_height_changes() {
        let tablet = begin(1024., 768., true, 80., 32.);
        assert!(!tablet.drawer && !tablet.short && !tablet.narrow);
        assert_eq!(tablet.content_width(), 744.);
        let split = begin(1024., 360., true, 80., 32.);
        assert!(split.drawer && split.short);
        assert_eq!(split.content_width(), 1008.);
        assert_eq!(split.popup_height(52.), 300.);
        assert_eq!(current(), split);
    }

    #[test]
    fn portrait_tablet_and_landscape_phone_preserve_page_space() {
        for (width, height) in [(800., 1280.), (800., 360.), (600., 960.)] {
            let layout = begin(width, height, true, 248., 32.);
            assert!(layout.drawer && !layout.narrow);
            assert_eq!(
                layout.content_width(),
                width - if height == 360. { 16. } else { 32. }
            );
            assert_eq!(layout.short, height == 360.);
            assert_eq!(layout.target(38.), 48.);
            assert_eq!(layout.target(60.), 60.);
        }
    }

    #[test]
    fn desktop_keeps_its_theme_geometry() {
        for rail in [80., 248.] {
            let layout = begin(1280., 800., false, rail, 32.);
            assert!(!layout.touch && !layout.drawer);
            assert_eq!(layout.content_width(), 1280. - rail - 64.);
            assert_eq!(layout.target(38.), 38.);
        }
    }

    #[test]
    fn detected_platform_uses_the_matching_touch_targets_and_page_geometry() {
        let touch = native_or_preview();
        let layout = begin(390., 844., touch, 80., 32.);
        let expected_touch = cfg!(any(target_os = "android", target_os = "ios"))
            || std::env::var("HORIZON_LAUNCHER_TOUCH").as_deref() == Ok("1");
        assert_eq!(layout.touch, expected_touch);
        assert_eq!(layout.drawer, expected_touch);
        assert_eq!(layout.target(32.), if expected_touch { 48. } else { 32. });
        assert_eq!(
            layout.content_width(),
            if expected_touch { 374. } else { 246. }
        );
    }

    #[test]
    fn cutout_insets_use_logical_pixels_and_preserve_the_remaining_page() {
        let safe = SafeArea::new(800., 360., 3., [96, 0, 0, 0]);
        assert_eq!(safe.left, 32.);
        assert_eq!(safe.width, 768.);
        assert_eq!(safe.height, 360.);
        let layout = begin(safe.width, safe.height, true, 80., 32.);
        assert!(layout.drawer && layout.short);
        assert_eq!(layout.content_width(), 752.);
        let rotated = SafeArea::new(800., 360., 3., [0, 0, 96, 0]);
        assert_eq!(rotated.left, 0.);
        assert_eq!(rotated.right, 32.);
        assert_eq!(rotated.width, 768.);
    }

    #[test]
    fn cutout_insets_cannot_produce_negative_page_geometry_during_resize() {
        let safe = SafeArea::new(0., 0., 0., [96, 48, 96, 48]);
        assert_eq!(safe.width, 0.);
        assert_eq!(safe.height, 0.);
        assert_eq!(safe.left + safe.right + safe.top + safe.bottom, 0.);
        let safe = SafeArea::new(30., 20., 1., [40, -1, 40, 30]);
        assert_eq!(safe.width, 0.);
        assert_eq!(safe.height, 0.);
        assert_eq!(safe.left, 30.);
        assert_eq!(safe.right, 0.);
        assert_eq!(safe.top, 0.);
        assert_eq!(safe.bottom, 20.);
    }

    #[test]
    fn zero_size_during_surface_replacement_does_not_make_negative_boxes() {
        let layout = begin(0., 0., true, 80., 32.);
        assert_eq!(layout.content_width(), 0.);
        assert_eq!(layout.popup_width(220.), 0.);
        assert_eq!(layout.popup_height(52.), 0.);
        assert_eq!(layout.settings_pane_width(false), 0.);
    }

    #[test]
    fn popups_fit_narrow_and_short_safe_viewports() {
        for (width, height, popup_width, popup_height) in [
            (320., 780., 304., 764.),
            (390., 844., 374., 828.),
            (800., 360., 600., 344.),
            (180., 240., 164., 224.),
        ] {
            let layout = begin(width, height, true, 80., 32.);
            assert_eq!(layout.popup_width(600.), popup_width);
            assert_eq!(layout.popup_height(8.), popup_height);
            assert_eq!(layout.popup_width(120.), 120.);
        }
        let safe = SafeArea::new(360., 800., 2., [48, 0, 48, 0]);
        let layout = begin(safe.width, safe.height, true, 80., 32.);
        assert_eq!(layout.popup_width(600.), 296.);
    }

    #[test]
    fn settings_controls_fit_the_pane_after_rotation_and_sidebar_changes() {
        for (width, height, expected) in [
            (320., 780., 304.),
            (390., 844., 374.),
            (800., 360., 784.),
            (800., 1280., 768.),
            (1024., 768., 760.),
            (1280., 800., 1016.),
        ] {
            let layout = begin(width, height, true, 80., 32.);
            let pane = layout.settings_pane_width(!layout.drawer);
            assert_eq!(pane, expected, "{width} × {height}");
            // A 132 px label and a 48 px switch target fit beside each other,
            // including the card, row padding and the space between them.
            assert!(pane >= 12. + 20. + 132. + 12. + 48.);
        }
    }
}
