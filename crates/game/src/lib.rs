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
pub mod creature;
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

#[cfg(test)]
include!("archive_test.rs");
