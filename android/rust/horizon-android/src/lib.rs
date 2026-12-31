//! The game in the APK, opened by GameActivity in the dedicated `:game` process.
//! Each activity process runs one winit event loop, records completion, then exits.
//! Native mod builds require their own matching host and are rejected by the launcher.

#[cfg(any(target_os = "android", test))]
mod session;

/// Identifies this library as the bundled game, just as the executable identifies itself.
#[cfg(target_os = "android")]
static GAME_IDENTITY: [u8; horizon_game::GAME_IDENTITY.len()] = horizon_game::GAME_IDENTITY;

/// NativeActivity calls this on its Rust thread, whose stack GameActivity reserves before
/// `super.onCreate`. Keep the AndroidApp and the event loop on this same thread.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub fn android_main(app: horizon_client::entry::AndroidApp) {
    use std::io::Write;
    use std::path::PathBuf;

    let paths = (
        std::env::var_os("HOME").map(PathBuf::from),
        std::env::var_os("HORIZON_ANDROID_PLAY").map(PathBuf::from),
    );
    let session = match paths {
        (Some(home), Some(play)) => session::Session::open(&home, &play),
        _ => Err(std::io::Error::other(
            "GameActivity did not provide its private game folders",
        )),
    };
    let session = match session {
        Ok(session) => session,
        Err(error) => {
            eprintln!("Android game startup failed: {error}");
            std::process::exit(1);
        }
    };
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        session.redirect_output()?;
        session.started()?;
        let args = session.arguments()?;
        std::env::set_current_dir(session.game_dir())?;
        horizon_client::entry::set_android_app(app);
        horizon_client::entry::set_args(args);
        std::hint::black_box(&GAME_IDENTITY);
        // Includes the actual guest-stack check, menu look, platform hooks and startup
        // validation. Do not substitute a second event loop or a smaller worker stack.
        horizon_game::main();
        Ok::<(), std::io::Error>(())
    }));
    let code = match outcome {
        Ok(Ok(())) => 0,
        Ok(Err(error)) => {
            eprintln!("Android game startup failed: {error}");
            1
        }
        Err(payload) => {
            let message = payload
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| payload.downcast_ref::<&str>().copied())
                .unwrap_or("the native game thread panicked");
            eprintln!("Android game stopped: {message}");
            101
        }
    };
    let _ = std::io::stdout().flush();
    let _ = std::io::stderr().flush();
    let code = match session.ended(code) {
        Ok(()) => code,
        Err(error) => {
            eprintln!("Could not record Android game completion: {error}");
            1
        }
    };
    // A later Play needs a fresh process because winit and engine globals initialize once.
    // Engine process::exit calls and fatal signals bypass this marker, so the monitor
    // treats them as abnormal termination instead of reporting a successful game.
    std::process::exit(code);
}
