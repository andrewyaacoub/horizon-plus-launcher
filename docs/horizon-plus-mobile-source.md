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

Language menus scroll within the safe viewport, including short landscape screens, and
touch popovers clamp their width to the available space. Android image browsing uses a
64 MiB decoded-image cache target, one concurrent decode and a 64 MiB whole-image decode
limit. Image sizing follows the active renderer's texture limit. Delayed Android tasks run
when due even while new timer requests keep arriving.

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

The Android Gradle project now packages the launcher library, a game-session monitor, a
preparation helper and the native game library. The non-exported `GameActivity` starts the
linked game in a separate `:game` process with its own Android window and lifecycle. Private
session files carry JSON arguments, a filtered environment, output logs and completion status.
The launcher reports a missing completion status as an abnormal exit. Desktop shell hooks,
wrapper programs, GPU tools, desktop shortcuts and agent setup controls are bypassed or hidden
on Android. Imported desktop launch metadata remains intact for portable instances.

Preparation combines the player's validated client and assets with matching computed game
tables through the upstream Java-free assembler. New Mojang downloads retain the Microsoft
ownership check. The optional build property `-PhorizonFacts=/absolute/path/horizon-facts.zip`
packages those tables; see [Preparing without Java](prepare-without-java.md). No matching
archive is available in this source workspace. An APK built without it cannot complete game
preparation: the helper returns an explicit error before starting downloads. Minecraft files
and computed game tables are excluded from the source repository and source ZIP.
Android's native route downloads the client and assets without desktop Java libraries or
Log4j configuration files; desktop downloads retain their existing library selection.

The app still has no Java runtime, on-device native mod compiler kit or separately compiled
native-mod game host. Java instances and separately compiled native mods are therefore not
supported by this package. The original catalogs and content-management checks remain visible;
their presence does not establish runtime compatibility. Touch controls inside the game have
not been added. The native execution path still requires verification on a device.

Android account persistence uses the launcher's existing encrypted file store under the app's
private `HOME/.horizon-accounts` directory. The encryption key is local to that directory; this
is not an Android Keystore integration. Missing or relative `HOME` fails credential operations.
Document intents stage imported files in private storage before the existing import handlers
process them.

Microsoft sign-in requires this fork's own approved application registration. The Android
workflow embeds the `HORIZON_MSA_CLIENT_ID` repository variable and reports when it is missing.
An unconfigured APK explains that the maintainer must provide an updated build. Registration,
GitHub configuration and device verification are described in the
[Horizon Plus Microsoft sign-in guide](horizon-plus-microsoft-signin.md).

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

APK builds and their downloadable artifacts are available through the
[Android build workflow](https://github.com/andrewyaacoub/horizon-plus-launcher/actions/workflows/horizon-plus-android.yml).
Rendering, gestures, account sign-in and pack installation still require verification on an
Android device. Development and build instructions are in the [touch guide](../launcher/TOUCH.md).

## Earlier source verification on December 31, 2026

| Check | Result |
| --- | --- |
| Touch layout source tests with warnings denied | 9 passed, repeated with both preview values |
| Android contact lifecycle source tests with warnings denied | 3 passed |
| Android frame-pacing source tests with warnings denied | 4 passed through a module wrapper |
| Guest-stack source tests with the real repository manifest directory | 6 passed with warnings denied |
| Native game host session protocol tests | 4 passed with warnings denied |
| Launcher session protocol tests | 4 passed with warnings denied |
| Java-free setup metadata tests | 4 passed with warnings denied |
| Android and desktop download regression tests | 10 passed with warnings denied; source resolver integration test excluded |
| Android encrypted account persistence tests | 4 passed through a production-fragment harness with warnings denied |
| Android launch configuration source test | 1 passed with warnings denied |
| Android JNI bridge compile-only check | Passed with warnings denied |
| Locked offline Cargo metadata and all declared target paths | Passed for both workspaces |
| Crate layer rules | Passed, 105 crates |
| Modrinth URL and JSON source tests with warnings denied | 7 passed through an isolated Cargo manifest |
| Scene pure-model source tests | 5 passed, dependency-based accent test excluded |
| Kotlin Activity compile-only check against SDK 35 | Passed with source warnings treated as errors |
| Modrinth public API search probes | HTTP 200 for all five content kinds |
| Changed Rust formatting, Arabic JSON/placeholders, Android XML and documentation links | Passed |

The standalone checks reference repository source files directly, except the account harness,
which uses synchronized production fragments with isolated keychain and UI dependencies.
They bypass unavailable workspace dependencies and do not replace full launcher integration tests. The
scene harness includes the source model and pixel tests, excluding the GPUI renderer and
the accent test that needs the theme dependency. The Kotlin check used the locally available
Kotlin 2.4.21 compiler and Java 21. The Android cloud configuration still pins Kotlin 2.0.21
and Java 17. The local compiler also printed a nonfatal Jansi environment diagnostic.

The full launcher Cargo check did not reach launcher source checking. The system terminated
dependency compilation processes with SIGKILL. A separate root-workspace offline test was
blocked by the uncached `wat` package. Full GPUI layout tests and the release-catalog
regression test therefore remain unexecuted. No physical-device performance, rotation,
sign-in, game execution or pack-installation result is asserted by these checks.
