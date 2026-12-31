Horizon Plus Launcher is an Android ARM64 adaptation of the Horizon 0.2.168 launcher source.
The display name applies to the launcher. Horizon game names, crate names, storage paths,
protocol identifiers and upstream project attribution retain their existing names.

The Android Gradle project packages the launcher interface as a NativeActivity library.
It supports portrait and landscape layouts while respecting the system's rotation lock.
It uses the same Rust launcher pages, account flows, instances, Versions catalog and Mods
catalog as the desktop source. The app uses
Android's document picker for file import and export. Folder selection is limited to
the app's private storage.

Touch layouts adapt their navigation, spacing, tabs, dialogs and popup sizes to the available
width and height. Larger controls remain available after touch input. The mobile frame uses
lighter scenery and avoids visual effects that require expensive repeated rendering.
These changes require device verification for performance and gesture behavior.

The Versions page reads the upstream signed release catalog on Android. Releases remain
visible when there is no archive for the current platform. Download and automatic update
checks require an archive for that platform. The catalog currently declares desktop game
archives, so these Android rows show that a build is unavailable. Game build import and
automatic installation controls remain visible on Android with their original handlers.
Automatic installation requires a platform archive. Import keeps its existing base-build,
executable identity and explicit trust checks. The page explains the runtime limit.

The Mods page retains the upstream catalog sources, search, filters, project details,
pagination, checksum verification and installed pack management. The five content tabs
remain visible through wrapping on touch layouts. The existing Horizon and Modrinth source
choices follow the selected content kind and instance. Supported pack operations
write into the selected instance or world in the app's storage. On narrow touch layouts,
tapping a search result opens its project page. Resource packs, shader packs, data packs,
modpacks and mods retain their existing compatibility checks and instance restrictions.
Those checks describe the selected game build. They do not establish Android runtime
compatibility. A data pack still requires an existing world.

This Android app project packages no game activity, game preparation executable, game
library, Java runtime, Minecraft assets or native mod compiler kit. Playing a native game
or Java instance and compiling native mods require further platform integration. Catalog
browsing and pack file management do not supply those components. The original GitHub native
mod panel remains available with its source handlers and checks. Compiling a native mod still
requires the missing platform compiler kit. These source changes
do not change controls inside the game.

On a mobile device without a saved Performance mode preference, the launcher starts with
Performance mode enabled. An existing choice is preserved. Touch Settings uses an opaque
page over the full safe viewport with a Close control. Covered page builders are skipped
and scenery stops scheduling animation frames until Settings closes. Unchanged settings
avoid disk writes. Actual changes and
failed-save retries keep the existing synchronous, checked saving behavior.

The source retains upstream licensing and contributor attribution. The project's original
work is covered by [LGPL version 3 or later](../LICENSE). Earlier MIT contributions retain
their [MIT license](../LICENSES/MIT.txt), and dependency licenses are recorded in the
[third party notices](../THIRD_PARTY_NOTICES.md).

No APK build, cloud build, workflow dispatch or installation on a device was performed for
this source revision. Rendering, gestures, account sign-in and pack installation still
require verification on an Android device. Development and later build instructions are
in the [touch guide](../launcher/TOUCH.md).

## Source verification on December 31, 2026

| Check | Result |
| --- | --- |
| Touch layout source tests with warnings denied | 9 passed, repeated with both preview values |
| Android contact lifecycle source tests with warnings denied | 3 passed |
| Android frame-pacing source tests with warnings denied | 4 passed through a module wrapper |
| Guest-stack source tests with the real repository manifest directory | 5 passed with warnings denied |
| Modrinth URL and JSON source tests with warnings denied | 7 passed through an isolated Cargo manifest |
| Scene pure-model source tests | 5 passed, dependency-based accent test excluded |
| Kotlin Activity compile-only check against SDK 35 | Passed with source warnings treated as errors |
| Modrinth public API search probes | HTTP 200 for all five content kinds |
| Changed Rust formatting, Arabic JSON/placeholders, Android XML and documentation links | Passed |

The standalone Cargo manifests reference the repository source files directly. They bypass
unavailable workspace dependencies and do not replace full launcher integration tests. The
scene harness includes the source model and pixel tests, excluding the GPUI renderer and
the accent test that needs the theme dependency. The Kotlin check used the locally available
Kotlin 2.4.21 compiler and Java 21. The Android cloud configuration still pins Kotlin 2.0.21
and Java 17. The local compiler also printed a nonfatal Jansi environment diagnostic.

The full launcher Cargo check did not reach launcher source checking. The system terminated
dependency compilation processes with SIGKILL. A separate root-workspace offline test was
blocked by the uncached `wat` package. Full GPUI layout tests and the release-catalog
regression test therefore remain unexecuted. No physical-device performance, rotation,
sign-in, game execution or pack-installation result is asserted by these checks.
