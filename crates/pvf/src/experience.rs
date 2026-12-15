//! Citris 的角色累计经验阈值和服务端 [sp table]。
use crate::script::{TokenKind, text_and_tokens};
use anyhow::{Result, ensure};

/// 读取整张 ExpTable.tbl。Citris 尾部用十进制负数表示相同位型的无符号阈值。
pub fn experience_levels(raw: &[u8]) -> Result<Vec<u32>> {
    let (_, _, script) = text_and_tokens(raw)?;
    let mut values = Vec::new();
    for token in script.tokens {
        ensure!(token.kind == TokenKind::Atom, "invalid experience token");
        let value = if token.value.starts_with('-') {
            token.value.parse::<i32>()? as u32
        } else {
            token.value.parse::<u32>()?
        };
        ensure!(
            value > values.last().copied().unwrap_or(0),
            "unordered experience table"
        );
        values.push(value);
    }
    ensure!(
        !values.is_empty() && values.len() < usize::from(u8::MAX),
        "invalid experience table size"
    );
    Ok(values)
}

/// [sp table] 每行给出到达该等级的 SP，首行必须是一级零点。
pub fn skill_point_table(raw: &[u8]) -> Result<Vec<u16>> {
    let (text, _, _) = text_and_tokens(raw)?;
    let mut lines = text
        .lines()
        .map(|line| line.split("//").next().unwrap_or("").trim())
        .filter(|line| !line.is_empty());
    ensure!(lines.next() == Some("[sp table]"), "missing [sp table]");
    let mut points = Vec::new();
    while let Some(line) = lines.next() {
        if line == "[/sp table]" {
            ensure!(
                lines.next().is_none() && points.len() >= 2 && points[0] == 0,
                "invalid SP table"
            );
            return Ok(points);
        }
        let fields = line.split_ascii_whitespace().collect::<Vec<_>>();
        ensure!(
            fields.len() == 2 && usize::from(fields[0].parse::<u8>()?) == points.len() + 1,
            "invalid SP row: {line}"
        );
        points.push(fields[1].parse::<u16>()?);
    }
    anyhow::bail!("missing [/sp table]")
}
