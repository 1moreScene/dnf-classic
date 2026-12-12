//! 公共角色输入、移动与状态请求机制；不把当前创建界面开放的职业视为公共实现边界。
pub mod action_entry;
pub mod actions;
pub mod character_entry;
pub mod ground_motion;
pub mod input;
pub mod lifecycle;
pub mod motion_player;
pub mod movement;
pub mod movement_control;
pub mod player_skill_environment;
pub mod runtime;
pub mod runtime_resources;
pub mod skill_availability;
pub mod skill_control;
pub mod skill_use;
pub mod state;
mod state_requests;
pub use state_requests::{StateRequest, StateRequestQueue};
