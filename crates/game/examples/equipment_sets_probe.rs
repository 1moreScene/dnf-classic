//! Python 套装回归入口；从正式归档解析并调用生产实例选择器。
use anyhow::{Context, Result};
use dnf_game::character::equipment_sets;
use dnf_protocol::player::EquippedItem;
use dnf_pvf::{Archive, equipment::Catalog};
use std::io::{BufRead, Write};

/// 同进程重复穿脱和损坏检查，借用同一注册表验证没有累积或修改声明。
fn main() -> Result<()> {
    let archive = Archive::from_bytes(
        std::fs::read(std::env::args().nth(1).context("PVF")?)?,
        &Default::default(),
    )?;
    let catalog = Catalog::load(&archive)?;
    let skill_data = std::env::args().nth(2).as_deref() == Some("skill-data");
    let output = std::io::stdout();
    let mut output = std::io::BufWriter::new(output.lock());
    for line in std::io::stdin().lock().lines() {
        let worn: Vec<EquippedItem> = serde_json::from_str(&line?)?;
        let selected = if skill_data {
            equipment_sets::skill_data(&catalog, &worn)?
        } else {
            equipment_sets::collect(&catalog, &worn)?
        };
        serde_json::to_writer(&mut output, &selected)?;
        writeln!(output)?;
    }
    Ok(())
}
