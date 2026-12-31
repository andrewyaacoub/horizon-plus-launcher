//! The app-private launch protocol, independent of the game and Android lifecycle.
use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

const MAX_ARGUMENT_BYTES: u64 = 1024 * 1024;

pub(super) struct Session {
    folder: PathBuf,
}

impl Session {
    /// An activity can consume only the play folder the launcher controls. Canonicalize
    /// both sides so relative paths and a redirected play symlink cannot select a peer.
    pub(super) fn open(home: &Path, folder: &Path) -> io::Result<Self> {
        if !home.is_absolute() || !folder.is_absolute() {
            return Err(io::Error::other("Android game folders must be absolute"));
        }
        let home = home.canonicalize()?;
        let folder = folder.canonicalize()?;
        if folder != home.join("play") || !folder.is_dir() {
            return Err(io::Error::other(
                "Android game folder is outside private play",
            ));
        }
        Ok(Self { folder })
    }

    pub(super) fn game_dir(&self) -> PathBuf {
        self.folder.join("game")
    }

    /// JSON keeps whitespace and non-ASCII paths intact. Append the app-owned folder
    /// arguments last, giving them the same precedence as the launcher command parser.
    pub(super) fn arguments(&self) -> io::Result<Vec<String>> {
        let mut bytes = Vec::new();
        fs::File::open(self.folder.join("arguments.json"))?
            .take(MAX_ARGUMENT_BYTES + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_ARGUMENT_BYTES {
            return Err(io::Error::other("Android game arguments exceed 1 MiB"));
        }
        let mut args: Vec<String> = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
        if args.iter().any(|arg| arg.contains('\0')) {
            return Err(io::Error::other(
                "Android game arguments contain a NUL byte",
            ));
        }
        for (option, folder) in [
            ("--resources", "resources"),
            ("--game-dir", "game"),
            ("--home", "home"),
        ] {
            args.push(option.to_owned());
            args.push(self.folder.join(folder).to_string_lossy().into_owned());
        }
        Ok(args)
    }

    pub(super) fn started(&self) -> io::Result<()> {
        self.marker("started", &std::process::id().to_string())
    }

    pub(super) fn ended(&self, code: i32) -> io::Result<()> {
        if !(0..=255).contains(&code) {
            return Err(io::Error::other("invalid Android game exit code"));
        }
        self.marker("ended", &code.to_string())
    }

    /// Readers see either no marker or its complete contents, including on slow storage.
    fn marker(&self, name: &str, value: &str) -> io::Result<()> {
        let temporary = self.folder.join(format!(".{name}-{}", std::process::id()));
        let mut file = private_file(&temporary)?;
        file.write_all(value.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(temporary, self.folder.join(name))
    }

    /// The monitor executable forwards these streams through its ordinary child pipes.
    pub(super) fn redirect_output(&self) -> io::Result<()> {
        use std::os::fd::{AsRawFd, IntoRawFd};
        for (name, target) in [
            ("stdout.log", libc::STDOUT_FILENO),
            ("stderr.log", libc::STDERR_FILENO),
        ] {
            let file = private_file(&self.folder.join(name))?;
            let descriptor = file.as_raw_fd();
            // SAFETY: `file` owns an open descriptor and target is one of the two standard
            // output descriptors. dup2 replaces only this dedicated game process stream.
            if unsafe { libc::dup2(descriptor, target) } == -1 {
                return Err(io::Error::last_os_error());
            }
            if descriptor == target {
                // The original stream could have been closed before NativeActivity began.
                // In that case the new File already owns the destination descriptor.
                let _ = file.into_raw_fd();
            }
        }
        Ok(())
    }
}

fn private_file(path: &Path) -> io::Result<fs::File> {
    let file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    file.set_permissions(fs::Permissions::from_mode(0o600))?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    struct Scratch(PathBuf);
    impl Scratch {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "horizon-game-host-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(path.join("play")).unwrap();
            Self(path)
        }
        fn session(&self) -> Session {
            Session::open(&self.0, &self.0.join("play")).unwrap()
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn activity_cannot_select_another_folder_or_follow_play_outside_home() {
        let scratch = Scratch::new();
        assert!(Session::open(Path::new("relative"), &scratch.0.join("play")).is_err());
        assert!(Session::open(&scratch.0, &scratch.0).is_err());
        let other = Scratch::new();
        fs::remove_dir(scratch.0.join("play")).unwrap();
        std::os::unix::fs::symlink(other.0.join("play"), scratch.0.join("play")).unwrap();
        assert!(Session::open(&scratch.0, &scratch.0.join("play")).is_err());
    }

    #[test]
    fn arguments_preserve_spaces_newlines_and_unicode_and_append_app_folders() {
        let scratch = Scratch::new();
        let session = scratch.session();
        fs::write(
            session.folder.join("arguments.json"),
            serde_json::to_vec(&["--username", "اسم لاعب\nثاني", "--fullscreen"]).unwrap(),
        )
        .unwrap();
        let args = session.arguments().unwrap();
        assert_eq!(&args[..3], &["--username", "اسم لاعب\nثاني", "--fullscreen"]);
        assert_eq!(args[3], "--resources");
        assert_eq!(Path::new(&args[4]), session.folder.join("resources"));
        assert_eq!(args[5], "--game-dir");
        assert_eq!(Path::new(&args[6]), session.game_dir());
        assert_eq!(args[7], "--home");
        assert_eq!(Path::new(&args[8]), session.folder.join("home"));
        for bytes in [b"[1]".as_slice(), b"[\"\\u0000\"]", b"{}"] {
            fs::write(session.folder.join("arguments.json"), bytes).unwrap();
            assert!(session.arguments().is_err());
        }
        fs::write(
            session.folder.join("arguments.json"),
            vec![b' '; MAX_ARGUMENT_BYTES as usize + 1],
        )
        .unwrap();
        assert!(session.arguments().is_err());
    }

    #[test]
    fn completion_keeps_real_status_and_private_permissions() {
        let scratch = Scratch::new();
        let session = scratch.session();
        session.started().unwrap();
        assert_eq!(
            fs::read_to_string(session.folder.join("started")).unwrap(),
            std::process::id().to_string()
        );
        for code in [0, 1, 101, 255] {
            session.ended(code).unwrap();
            let marker = session.folder.join("ended");
            assert_eq!(fs::read_to_string(&marker).unwrap(), code.to_string());
            assert_eq!(
                fs::metadata(marker).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        assert!(session.ended(-1).is_err());
        assert!(session.ended(256).is_err());
        assert_eq!(fs::read_dir(&session.folder).unwrap().count(), 2);
    }

    #[test]
    fn output_is_redirected_in_the_game_process_with_private_files() {
        const CHILD: &str = "HORIZON_ANDROID_HOST_STREAM_TEST";
        if let Some(home) = std::env::var_os(CHILD) {
            let home = Path::new(&home);
            let session = Session::open(home, &home.join("play")).unwrap();
            session.redirect_output().unwrap();
            io::stdout().write_all(b"native game stdout\n").unwrap();
            io::stderr().write_all(b"native game stderr\n").unwrap();
            return;
        }
        let scratch = Scratch::new();
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "session::tests::output_is_redirected_in_the_game_process_with_private_files",
                "--nocapture",
            ])
            .env(CHILD, &scratch.0)
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        for (name, expected) in [
            ("stdout.log", "native game stdout\n"),
            ("stderr.log", "native game stderr\n"),
        ] {
            let path = scratch.0.join("play").join(name);
            assert!(fs::read_to_string(&path).unwrap().contains(expected));
            assert_eq!(
                fs::metadata(path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
    }
}
