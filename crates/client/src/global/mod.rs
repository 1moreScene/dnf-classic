//! 客户端全局函数显式接收当前界面、画布和窗口管理器。
#![allow(non_snake_case)]

pub mod draw;
pub mod window;

#[cfg(test)]
#[path = "global_test.rs"]
mod tests;
pub mod stage;
