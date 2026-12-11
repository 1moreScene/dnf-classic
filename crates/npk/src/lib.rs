//! 依据固定 Citris 60 EXE 静态证据实现 NPK 目录和 IMG 像素读取。
//! 不执行客户端，不猜测未确认的压缩分支或修复来源文件。

mod archive;
pub mod img;

pub use archive::{Archive, Entry, FILENAME_KEY, normalize_path};

/// 读取器的资源上限；调用方可根据可信来源显式调整。
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub max_entries: usize,
    pub max_entry_bytes: usize,
    pub max_frames: usize,
    pub max_pixel_bytes: usize,
}

impl Default for Limits {
    /// 设置足以读取当前 Citris 资源且限制异常输入分配的默认上限。
    fn default() -> Self {
        Self {
            max_entries: 1_000_000,
            max_entry_bytes: 256 * 1024 * 1024,
            max_frames: 1_000_000,
            max_pixel_bytes: 64 * 1024 * 1024,
        }
    }
}

/// 检查上限并以可报告失败的方式分配字节缓冲区。
fn buffer(length: usize, limit: usize, purpose: &str) -> anyhow::Result<Vec<u8>> {
    anyhow::ensure!(length <= limit, "{purpose} exceeds configured byte limit");
    let mut result = Vec::new();
    result.try_reserve_exact(length)?;
    result.resize(length, 0);
    Ok(result)
}
