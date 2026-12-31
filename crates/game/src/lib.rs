//! 不依赖窗口与网络传输的游戏执行机制；原名可确认时保留原类名。
pub mod action;
pub mod age_type;
pub mod ai_character;
pub mod animation;
pub mod attack;
pub mod character;
pub mod collision;
pub mod combat;
pub mod command;
pub mod dungeon;
pub mod global;
pub mod input;
pub mod inventory;
pub(crate) mod interval_timer;
pub mod item;
pub mod jobs;
pub mod numeric;
mod object_events;
mod object_feedback;
pub mod particle;
pub mod particle_quality;
pub mod particle_scene;
pub mod passive_object;
pub mod physics;
#[cfg(feature = "probe")]
mod probe;
pub mod random;
pub mod skill;
pub(crate) mod timer;
pub mod town;
pub mod virtual_character;
pub mod world;

/// Android 的独立测试进程在设备工作目录读取同一版本的运行档，其他目标沿用工程路径。
#[cfg(test)]
pub(crate) fn test_archive() -> anyhow::Result<dnf_pvf::Archive> {
    let path = if cfg!(target_os = "android") {
        "dnf-client/Script.pvf"
    } else {
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf")
    };
    dnf_pvf::Archive::open(path, &Default::default())
}
