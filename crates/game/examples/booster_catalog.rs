//! 逐编号输出与本机及频道相同的开包判定，供独立脚本核对。
use anyhow::{Context, Result};
use dnf_game::inventory::{booster_info, unix_seconds};
use dnf_pvf::{Archive, equipment::Catalog};

/// 逐条记录首个阻断原因，清单不参与运行时选择。
fn main() -> Result<()> {
    let archive = Archive::from_bytes(
        std::fs::read(std::env::args().nth(1).context("PVF")?)?,
        &Default::default(),
    )?;
    let catalog = Catalog::load_runtime(&archive)?;
    let now = unix_seconds();
    for (&id, stk) in &catalog.1.stackables {
        if matches!(stk.kind.as_str(), "[booster]" | "[booster random]") {
            let reason = booster_info(&catalog, &archive, id, now)
                .err()
                .map(|e| e.to_string());
            println!("{}", serde_json::to_string(&(id, reason, &stk.booster))?);
        }
    }
    Ok(())
}
