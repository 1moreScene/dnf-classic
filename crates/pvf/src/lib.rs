//! Citris 60 PVF 原格式读写、文本词法识别、二进制 ANI 与 UI 控件记录解析。
//! 各类型脚本和运行时消费者的支持范围见独立验证文档。

pub mod ani;
mod archive;
pub mod script;
pub mod ui;

pub use archive::{Archive, Entry, Header, KeyMaterial, normalize_path};
