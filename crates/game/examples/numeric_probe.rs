//! 用位模式传入任意 f64，避免 JSON 丢失非有限数或极小值。
use anyhow::Result;
use dnf_game::numeric::truncate_i32;
use std::io::{self, Read};
/// 返回实际公共转换器处理每个原始浮点位模式的整数结果。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let bits: Vec<u64> = serde_json::from_str(&raw)?;
    let output: Vec<_> = bits
        .into_iter()
        .map(|bits| truncate_i32(f64::from_bits(bits)))
        .collect();
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
