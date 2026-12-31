//! 0627 全局函数在 Citris-60 的调用入口。显式借用现有受体、时钟和控制端环境。
//! 登记号、签名与实现范围见 docs/skill-architecture/0627-rust.tsv。
#![allow(non_snake_case)]

pub mod animation;
pub mod attack;
pub mod effects;
pub mod input;
pub mod motion;
pub mod network;
pub mod object;
pub mod projectile;
pub mod skill;
pub mod state;
pub mod status;

pub mod math;
pub mod particle;
pub mod stage;
#[cfg(test)]
#[path = "global_test.rs"]
mod tests;
