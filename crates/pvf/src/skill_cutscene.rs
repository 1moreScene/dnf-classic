//! 8BE020 读取技能插图的职业、技能号、播放限制和移动段。
use crate::{reader::Reader, script::TokenKind};
use anyhow::{Result, bail, ensure};

pub const TABLE: &str = "etc/UltimateSkillCutScene.etc";

#[derive(Debug)]
pub enum MoveDir {
    Move {
        target: [i32; 2],
        speed: i32,
        angle: i32,
    },
    Wait(i32),
}

#[derive(Debug, Default)]
pub struct SkillCutScene {
    pub job: i32,
    pub skill: i32,
    pub onair_only: bool,
    pub flip_type: i32,
    pub start: [i32; 2],
    pub ani_file: String,
    pub moves: Vec<MoveDir>,
}

/// 按原序保存条目，ACD849 在首个职业和技能号都匹配的记录处停止。
pub fn parse(raw: &[u8]) -> Result<Vec<SkillCutScene>> {
    let mut r = Reader::new(raw)?;
    let mut rows = Vec::new();
    while r.more() {
        ensure!(r.exact_tag()? == "[SKILL INDEX]", "missing [SKILL INDEX]");
        let [job, skill] = r.integers()?;
        let mut row = SkillCutScene {
            job,
            skill,
            ..Default::default()
        };
        while r.peek().is_some_and(|v| v.value != "[SKILL INDEX]") {
            match r.exact_tag()?.as_str() {
                "[ONAIR ONLY]" => row.onair_only = r.integer()? == 1,
                "[FLIP TYPE]" => row.flip_type = r.integer()?,
                "[START POSITION]" => row.start = r.integers()?,
                "[ANI FILE]" => row.ani_file = r.string()?,
                "[MOVE DIR]" => {
                    let mut from = row.start;
                    while r.peek().is_some_and(|v| v.kind == TokenKind::Atom) {
                        let target = r.integers()?;
                        let value = r.integer()?;
                        // 8BE304..8BE38B 同点读等待时间，异点用 atan2(Δx, Δy) 转为整数度。
                        row.moves.push(if target == from {
                            MoveDir::Wait(value)
                        } else {
                            let dx = f64::from(target[0]) - f64::from(from[0]);
                            let dy = f64::from(target[1]) - f64::from(from[1]);
                            let angle = ((dx.atan2(dy) * 57.29578226691561) as i32).rem_euclid(360);
                            MoveDir::Move {
                                target,
                                speed: value,
                                angle,
                            }
                        });
                        from = target;
                    }
                    ensure!(r.exact_tag()? == "[/MOVE DIR]", "missing [/MOVE DIR]");
                }
                tag => bail!("unknown skill cutscene tag {tag}"),
            }
        }
        ensure!(
            !row.ani_file.is_empty() && !row.moves.is_empty(),
            "incomplete skill cutscene {job}/{skill}"
        );
        rows.push(row);
    }
    Ok(rows)
}
