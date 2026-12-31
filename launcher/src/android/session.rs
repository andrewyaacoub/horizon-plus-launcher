//! The files shared with the separate Android game activity.
use std::fs;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

/// Environment passed to the game, without Android bootstrap or native-loader settings.
pub(super) fn game_environment(name: &str) -> bool {
    (name.starts_with("HORIZON_")
        && name != "HORIZON_HOME"
        && !name.starts_with("HORIZON_ANDROID_")
        && !name.starts_with("HORIZON_LAUNCHER_"))
        || name.starts_with("INST_")
        || name.starts_with("WGPU_")
        || name == "RUST_LOG"
}

/// A completed game records its real exit code. Partial or damaged markers are errors.
pub(super) fn exit_code(text: &str) -> io::Result<i32> {
    text.trim()
        .parse::<i32>()
        .ok()
        .filter(|code| (0..=255).contains(code))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid Android game exit code"))
}

/// Files can hold account-session paths and game arguments. Keep their mode private even
/// when a previous interrupted launch left a file behind.
pub(super) fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    file.set_permissions(fs::Permissions::from_mode(0o600))?;
    file.write_all(bytes)
}

/// Publish a complete status in one rename so the monitor cannot observe a partial code.
pub(super) fn finish(folder: &Path, code: i32) -> io::Result<()> {
    let temporary = folder.join(format!("ended.{}.tmp", std::process::id()));
    write_private(&temporary, code.to_string().as_bytes())?;
    fs::rename(temporary, folder.join("ended"))
}

/// Relay a bounded chunk of the activity's output into the monitored helper's pipe.
/// Files may appear after the helper starts. A missing stream is retried next time.
pub(super) fn relay(path: &Path, offset: &mut u64, output: &mut impl Write) -> io::Result<()> {
    let mut file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    if file.metadata()?.len() < *offset {
        *offset = 0;
    }
    file.seek(SeekFrom::Start(*offset))?;
    let mut bytes = [0u8; 64 * 1024];
    let count = file.read(&mut bytes)?;
    output.write_all(&bytes[..count])?;
    *offset += count as u64;
    output.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_game_environment_reaches_the_activity() {
        for name in [
            "HORIZON_NO_AUDIO",
            "HORIZON_ACCOUNT_SESSIONS",
            "INST_DIR",
            "WGPU_BACKEND",
            "RUST_LOG",
        ] {
            assert!(game_environment(name), "{name}");
        }
        for name in [
            "HORIZON_HOME",
            "HORIZON_ANDROID_PLAY",
            "HORIZON_LAUNCHER_HOME",
            "LD_PRELOAD",
            "LD_LIBRARY_PATH",
            "HOME",
            "TMPDIR",
            "RUST_MIN_STACK",
            "JAVA_HOME",
        ] {
            assert!(!game_environment(name), "{name}");
        }
    }

    #[test]
    fn damaged_or_missing_exit_status_cannot_report_success() {
        assert_eq!(exit_code("0\n").unwrap(), 0);
        assert_eq!(exit_code("71").unwrap(), 71);
        for text in ["", "partial", "-1", "256", "0\n1"] {
            assert!(exit_code(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn completion_replaces_the_previous_status_as_one_file() {
        let dir =
            std::env::temp_dir().join(format!("horizon-android-status-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        finish(&dir, 71).unwrap();
        assert_eq!(
            exit_code(&fs::read_to_string(dir.join("ended")).unwrap()).unwrap(),
            71
        );
        finish(&dir, 0).unwrap();
        assert_eq!(
            exit_code(&fs::read_to_string(dir.join("ended")).unwrap()).unwrap(),
            0
        );
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn output_is_forwarded_once_and_can_resume_after_truncation() {
        let dir =
            std::env::temp_dir().join(format!("horizon-android-relay-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("stdout.log");
        let mut position = 0;
        let mut out = Vec::new();
        relay(&path, &mut position, &mut out).unwrap();
        write_private(&path, b"first\n").unwrap();
        relay(&path, &mut position, &mut out).unwrap();
        relay(&path, &mut position, &mut out).unwrap();
        assert_eq!(out, b"first\n");
        let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
        file.write_all(b"second\n").unwrap();
        relay(&path, &mut position, &mut out).unwrap();
        assert_eq!(out, b"first\nsecond\n");
        write_private(&path, b"new\n").unwrap();
        relay(&path, &mut position, &mut out).unwrap();
        assert_eq!(out, b"first\nsecond\nnew\n");
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        fs::remove_dir_all(&dir).unwrap();
    }
}
