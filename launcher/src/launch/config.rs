//! Saved launch settings remain portable between desktop and Android instances.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Launch {
    /// A shell command run in the instance's folder before the game; the game starts only if it
    /// succeeds.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub pre_launch: String,
    /// A command line the game runs through, such as `nice -n 5` (quotes group a word).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub wrapper: String,
    /// A shell command run in the instance's folder after the game exits, whatever its exit.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub post_exit: String,
    /// Environment variables for the game (and the two commands above).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    /// Linux: run the game through Feral's GameMode (`gamemoderun`), when it is installed.
    #[serde(default, skip_serializing_if = "is_false")]
    pub gamemode: bool,
    /// Linux: MangoHud's overlay (`mangohud`), when it is installed.
    #[serde(default, skip_serializing_if = "is_false")]
    pub mangohud: bool,
    /// Linux: the dedicated graphics card of a computer with two (PRIME render offload).
    #[serde(default, skip_serializing_if = "is_false")]
    pub dedicated_gpu: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

impl Launch {
    /// Android starts the native activity directly. Desktop shell hooks, wrappers and
    /// Linux GPU tools cannot surround it. Keep the stored settings unchanged so an
    /// exported instance still has its desktop configuration.
    #[cfg(any(target_os = "android", test))]
    pub(super) fn for_android(&self) -> Self {
        Self {
            env: self.env.clone(),
            ..Self::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn android_launch_keeps_environment_without_desktop_commands() {
        let saved = Launch {
            pre_launch: "./backup.sh".into(),
            wrapper: "nice -n 5".into(),
            post_exit: "./sync.sh".into(),
            env: BTreeMap::from([("HORIZON_TEST".into(), "two words".into())]),
            gamemode: true,
            mangohud: true,
            dedicated_gpu: true,
        };
        let effective = saved.for_android();
        assert_eq!(effective.env["HORIZON_TEST"], "two words");
        assert!(effective.pre_launch.is_empty());
        assert!(effective.wrapper.is_empty());
        assert!(effective.post_exit.is_empty());
        assert!(!effective.gamemode);
        assert!(!effective.mangohud);
        assert!(!effective.dedicated_gpu);
        assert_eq!(saved.pre_launch, "./backup.sh");
        assert_eq!(saved.wrapper, "nice -n 5");
        assert_eq!(saved.post_exit, "./sync.sh");
        assert!(saved.gamemode && saved.mangohud && saved.dedicated_gpu);
    }
}
