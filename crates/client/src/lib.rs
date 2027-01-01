//! Citris 60 UI 公共控件、资源、输入和软件渲染接口；窗口入口复用同一实现。

// devicectl 断开控制台后，iOS 进程的标准错误管道会关闭。标准 eprintln! 在写入失败时
// 会 panic，无法越过 UIKit 的回调边界。保留各模块的诊断内容，允许没有日志接收端。
#[cfg(target_os = "ios")]
macro_rules! eprintln {
    ($($args:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stderr().lock(), $($args)*);
    }};
}

#[cfg(any(test, not(feature = "packaged"), feature = "probe"))]
#[path = "diagnostics/action.rs"]
pub mod action_test;
pub mod active_character;
mod actor_hit;
mod damage_number;
mod actor_view;
mod shadow;
pub mod animation;
pub mod appearance;
pub mod assets;
pub mod audio;
pub mod canvas;
pub mod characters;
mod control_windows;
mod controls;
mod creature;
pub mod cursor;
pub mod dialog;
mod dungeon;
#[cfg(feature="probe")]
pub use dungeon::live_benchmark::run_battle_benchmark;
pub mod edit;
pub mod font;
#[cfg(not(target_env = "ohos"))]
mod frame_profile;
pub mod game_ui;
pub mod global;
pub mod help;
mod hit_layers;
#[cfg(any(test, not(feature = "packaged"), feature = "probe"))]
#[path = "diagnostics/hit.rs"]
mod hit_test;
mod input;
pub mod layout;
pub mod map_objects;
pub mod replay;
pub mod scene;
pub mod strings;
pub mod tabs;
mod touch_pad;
pub mod town;
mod video;
pub mod window;
pub mod worldmap;
