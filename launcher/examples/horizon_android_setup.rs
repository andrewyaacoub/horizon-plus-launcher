//! Installed as libhorizon_setup.so. Combines the APK's computed tables with the player's own
//! pinned Minecraft files, using the same ownership gate as desktop downloads and no JVM.

#[cfg(all(target_os = "android", not(test)))]
fn main() {
    if let Err(error) = setup::run() {
        setup::report("error", &error);
        std::process::exit(1);
    }
}

#[cfg(all(not(target_os = "android"), not(test)))]
fn main() {
    eprintln!(
        "{}",
        horizon_launcher::i18n::tr("This helper requires Android.")
    );
    std::process::exit(2);
}

#[cfg(any(target_os = "android", test))]
mod setup {
    use serde_json::Value;
    use sha1::{Digest, Sha1};
    use std::ffi::OsString;
    use std::fs;
    use std::io::{self, BufReader, Read, Seek, Write};
    use std::path::{Component, Path, PathBuf};

    #[cfg(not(test))]
    use horizon_launcher::i18n::{tr, trf};

    // Focused tests isolate localization only. Parsing, archive reads and digest validation
    // below are the same functions the installed helper uses.
    #[cfg(test)]
    fn tr(text: &str) -> &str {
        text
    }
    #[cfg(test)]
    fn trf(text: &str, args: &[(&str, &str)]) -> String {
        args.iter().fold(text.to_string(), |text, (name, value)| {
            text.replace(&format!("{{{name}}}"), value)
        })
    }

    const FACTS: &str = "assets/horizon-facts.zip";
    const LOCK: &str = "assets/research-lock.json";
    const MAX_LOCK: u64 = 1 << 20;
    const MAX_FACTS: u64 = 2 << 30;
    const MAX_INDEX: u64 = 64 << 20;

    struct Arguments {
        files: PathBuf,
        apk: PathBuf,
    }

    impl Arguments {
        fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Self, String> {
            let mut args = args.into_iter();
            let mut files = None;
            let mut apk = None;
            while let Some(name) = args.next() {
                let slot = match name.to_str() {
                    Some("--files") => &mut files,
                    Some("--apk") => &mut apk,
                    _ => return Err(Self::invalid()),
                };
                if slot.is_some() {
                    return Err(Self::invalid());
                }
                let path = args.next().map(PathBuf::from).ok_or_else(Self::invalid)?;
                if !path.is_absolute() {
                    return Err(Self::invalid());
                }
                *slot = Some(path);
            }
            Ok(Self {
                files: files.ok_or_else(Self::invalid)?,
                apk: apk.ok_or_else(Self::invalid)?,
            })
        }

        fn invalid() -> String {
            tr("Android setup needs --files and --apk once each, with absolute paths.").into()
        }
    }

    fn failed(path: &Path, error: impl std::fmt::Display) -> String {
        trf(
            "Could not read {path} ({error}).",
            &[
                ("path", &path.display().to_string()),
                ("error", &error.to_string()),
            ],
        )
    }

    fn read_bounded(mut source: impl Read, max: u64) -> Result<Vec<u8>, String> {
        let mut data = Vec::new();
        source
            .by_ref()
            .take(max + 1)
            .read_to_end(&mut data)
            .map_err(|e| e.to_string())?;
        if data.len() as u64 > max {
            return Err(tr("The Android setup file exceeds its size limit.").into());
        }
        Ok(data)
    }

    fn packaged_facts<R: Read + Seek>(
        apk: &mut zip::ZipArchive<R>,
        out: &mut impl Write,
    ) -> Result<(), String> {
        let mut entry = apk.by_name(FACTS).map_err(|_| {
            tr("This app package does not include the computed game tables. Package the matching horizon-facts.zip with the Android source before building the APK.").to_string()
        })?;
        if !entry.is_file() || entry.size() > MAX_FACTS {
            return Err(tr("The packaged game tables exceed their size limit.").into());
        }
        let copied =
            io::copy(&mut entry.by_ref().take(MAX_FACTS + 1), out).map_err(|e| e.to_string())?;
        if copied > MAX_FACTS {
            return Err(tr("The packaged game tables exceed their size limit.").into());
        }
        Ok(())
    }

    fn one_component(name: &str) -> bool {
        !name.contains(['/', '\\'])
            && name != "."
            && name != ".."
            && matches!(
                Path::new(name).components().collect::<Vec<_>>().as_slice(),
                [Component::Normal(_)]
            )
    }

    fn checksum(bytes: &[u8]) -> String {
        format!("{:x}", Sha1::digest(bytes))
    }

    /// The checked version manifest supplies both the asset-index name and its checksum.
    /// Importing a jar never makes an arbitrary neighboring JSON file trusted metadata.
    fn asset_index(base: &Path, manifest: &Path, lock: &Value) -> Result<PathBuf, String> {
        let bytes = read_bounded(
            fs::File::open(manifest).map_err(|e| failed(manifest, e))?,
            MAX_LOCK,
        )?;
        let hash = checksum(&bytes);
        let game = &lock["minecraft"];
        let accepted = game["manifest_sha1"].as_str() == Some(hash.as_str())
            || game["accepted_manifest_sha1"]
                .as_array()
                .is_some_and(|list| list.iter().any(|v| v.as_str() == Some(hash.as_str())));
        if !accepted {
            return Err(
                tr("The imported version manifest does not match the bundled game.").into(),
            );
        }
        let manifest: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        let info = &manifest["assetIndex"];
        let id = info["id"]
            .as_str()
            .filter(|id| one_component(id))
            .ok_or_else(|| tr("The game manifest has an invalid asset-index name.").to_string())?;
        let expected = info["sha1"]
            .as_str()
            .ok_or_else(|| tr("The game manifest has no asset-index checksum.").to_string())?;
        let index = base.join("assets/indexes").join(format!("{id}.json"));
        let actual = checksum(&read_bounded(
            fs::File::open(&index).map_err(|e| failed(&index, e))?,
            MAX_INDEX,
        )?);
        let accepted = actual == expected
            || game["accepted_asset_index_sha1"]
                .as_array()
                .is_some_and(|list| list.iter().any(|v| v.as_str() == Some(actual.as_str())));
        if !accepted {
            return Err(
                tr("The asset index is damaged or belongs to another game version.").into(),
            );
        }
        Ok(index)
    }

    fn facts_match(path: &Path, version: &str) -> Result<(), String> {
        let file = fs::File::open(path).map_err(|e| failed(path, e))?;
        let mut facts = zip::ZipArchive::new(BufReader::new(file)).map_err(|e| e.to_string())?;
        let index = facts
            .by_name("horizon-facts.json")
            .map_err(|e| e.to_string())?;
        let index: Value =
            serde_json::from_slice(&read_bounded(index, 16 << 20)?).map_err(|e| e.to_string())?;
        let client = index["manifest"]["client_sha256"].as_str();
        if index["minecraft"].as_str() != Some(version)
            || !client.is_some_and(|value| {
                value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
            })
        {
            return Err(tr(
                "The packaged game tables do not identify the bundled Minecraft client.",
            )
            .into());
        }
        // assemble validates the schema, output version, required table list and every table's
        // SHA-256 again before touching prepared resources.
        Ok(())
    }

    #[cfg(not(test))]
    pub(super) fn report(kind: &str, message: &str) {
        let stdout = io::stdout();
        let mut out = stdout.lock();
        for line in message.lines() {
            let _ = writeln!(out, "{kind} {line}");
        }
        let _ = out.flush();
    }

    #[cfg(not(test))]
    pub(super) fn run() -> Result<(), String> {
        use horizon_launcher::{backend, sources};
        use horizon_platform::prepare;
        use std::os::unix::fs::OpenOptionsExt;

        let settings = backend::Settings::load();
        if let Some(language) = settings.language {
            horizon_launcher::i18n::set(language);
        }
        let args = Arguments::parse(std::env::args_os().skip(1))?;
        let same = |path: &Path, key: &str| {
            std::env::var_os(key)
                .and_then(|expected| fs::canonicalize(expected).ok())
                .is_some_and(|expected| fs::canonicalize(path).ok().as_ref() == Some(&expected))
        };
        if !same(&args.files, "HOME") || !same(&args.apk, "HORIZON_ANDROID_APK") {
            return Err(tr("Android setup received paths outside the active app package.").into());
        }
        // One writer for the shared prepared resources, including between launcher processes.
        let lock_path = args.files.join(".horizon-android-setup.lock");
        let _lock = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(&lock_path)
            .map_err(|e| failed(&lock_path, e))?;
        _lock.lock().map_err(|e| e.to_string())?;
        let scratch = tempfile::Builder::new()
            .prefix(".horizon-android-setup-")
            .tempdir_in(&args.files)
            .map_err(|e| e.to_string())?;
        let file = fs::File::open(&args.apk).map_err(|e| failed(&args.apk, e))?;
        let mut apk = zip::ZipArchive::new(BufReader::new(file)).map_err(|e| e.to_string())?;
        let lock_bytes = read_bounded(apk.by_name(LOCK).map_err(|e| e.to_string())?, MAX_LOCK)?;
        let lock: Value = serde_json::from_slice(&lock_bytes).map_err(|e| e.to_string())?;
        let pins = sources::Pins::read(&lock)
            .filter(|pins| one_component(&pins.version))
            .ok_or_else(|| {
                tr("This app package has no valid Minecraft resource pins.").to_string()
            })?;
        fs::write(scratch.path().join("research-lock.json"), &lock_bytes)
            .map_err(|e| e.to_string())?;
        let facts = scratch.path().join("horizon-facts.zip");
        let mut output = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&facts)
            .map_err(|e| failed(&facts, e))?;
        packaged_facts(&mut apk, &mut output)?;
        output.flush().map_err(|e| e.to_string())?;
        drop(output);
        drop(apk);
        facts_match(&facts, &pins.version)?;

        report("step", "minecraft");
        report("progress", "1");
        let log = |line: String| report("log", &line);
        let chosen = prepare::artifacts::minecraft_dir(settings.minecraft_dir.as_deref());
        let own = backend::data_dir().join("minecraft");
        let found = [chosen, own]
            .iter()
            .filter_map(|dir| sources::find(dir, &pins).ok())
            .find(|found| found.manifest.is_some());
        let found = match found {
            Some(found) => found,
            None => {
                // The public download path revalidates ownership now. A cached launch session
                // or the mere presence of imported files cannot authorize Mojang downloads.
                let dir =
                    backend::download_version_for_owner(&pins.version, &pins.manifests[0], &log)?;
                sources::find(&dir, &pins)?
            }
        };
        let manifest = found.manifest.as_deref().ok_or_else(|| {
            tr("The Minecraft files have no checked version manifest.").to_string()
        })?;
        let index = asset_index(&found.base, manifest, &lock)?;
        let resources = args.files.join("resources");
        report("step", "prepare");
        let assets = found.base.join("assets");
        prepare::facts::assemble(
            &prepare::facts::Sources {
                facts: &facts,
                client_jar: &found.client,
                asset_index: &index,
                assets_dir: Some(&assets),
            },
            &resources,
            &|line| report("log", line),
            &|fraction| {
                report(
                    "progress",
                    &((fraction.clamp(0., 1.) * 999.) as u32 + 1).to_string(),
                )
            },
        )?;
        for missing in prepare::check(scratch.path(), &resources)? {
            report("log", &missing);
        }
        report("progress", "1000");
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn args(values: &[&str]) -> Result<Arguments, String> {
            Arguments::parse(values.iter().map(OsString::from))
        }

        #[test]
        fn setup_accepts_only_complete_absolute_named_paths() {
            let valid = args(&["--apk", "/private/base.apk", "--files", "/private/files"]).unwrap();
            assert_eq!(valid.files, Path::new("/private/files"));
            assert_eq!(valid.apk, Path::new("/private/base.apk"));
            for invalid in [
                vec![],
                vec!["--files", "/private/files"],
                vec!["--files", "relative", "--apk", "/base.apk"],
                vec![
                    "--files",
                    "/files",
                    "--files",
                    "/other",
                    "--apk",
                    "/base.apk",
                ],
                vec!["--files", "/files", "--apk", "/base.apk", "--extra"],
            ] {
                assert!(args(&invalid).is_err());
            }
        }

        #[test]
        fn absent_facts_and_oversized_metadata_cannot_prepare() {
            let mut zip = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
            zip.start_file(LOCK, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(b"{}").unwrap();
            let mut apk = zip::ZipArchive::new(zip.finish().unwrap()).unwrap();
            let mut out = Vec::new();
            assert!(packaged_facts(&mut apk, &mut out).is_err());
            assert!(out.is_empty());
            assert!(read_bounded(io::Cursor::new(b"12345"), 4).is_err());
            assert_eq!(read_bounded(io::Cursor::new(b"1234"), 4).unwrap(), b"1234");
        }

        #[test]
        fn asset_index_requires_checked_metadata_and_contents() {
            let temp = tempfile::tempdir().unwrap();
            let indexes = temp.path().join("assets/indexes");
            fs::create_dir_all(&indexes).unwrap();
            let index = indexes.join("v1.json");
            fs::write(&index, b"{\"objects\":{}}").unwrap();
            let manifest = temp.path().join("version.json");
            let json = serde_json::json!({"assetIndex": {"id": "v1", "sha1": checksum(b"{\"objects\":{}}")}});
            let bytes = serde_json::to_vec(&json).unwrap();
            fs::write(&manifest, &bytes).unwrap();
            let lock = serde_json::json!({"minecraft": {"manifest_sha1": checksum(&bytes)}});
            assert_eq!(asset_index(temp.path(), &manifest, &lock).unwrap(), index);
            fs::write(&index, b"changed").unwrap();
            assert!(asset_index(temp.path(), &manifest, &lock).is_err());
            fs::write(&manifest, b"{}").unwrap();
            assert!(asset_index(temp.path(), &manifest, &lock).is_err());
            for unsafe_name in [
                "",
                ".",
                "..",
                "../outside",
                "/absolute",
                "x/y",
                "x\\y",
                "v1/",
            ] {
                assert!(!one_component(unsafe_name));
            }
        }

        #[test]
        fn facts_must_identify_the_selected_version_and_client() {
            let temp = tempfile::tempdir().unwrap();
            let path = temp.path().join("facts.zip");
            let mut zip = zip::ZipWriter::new(fs::File::create(&path).unwrap());
            zip.start_file(
                "horizon-facts.json",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            let metadata =
                serde_json::json!({"minecraft":"9.9", "manifest":{"client_sha256":"a".repeat(64)}});
            zip.write_all(&serde_json::to_vec(&metadata).unwrap())
                .unwrap();
            zip.finish().unwrap();
            assert!(facts_match(&path, "9.9").is_ok());
            assert!(facts_match(&path, "9.8").is_err());
        }
    }
}
