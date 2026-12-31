//! CNChangeStatus 的图标与悬停明细。帧号属于界面，不改变能力的结算方式。
use dnf_game::global::skill::GetSkill;
use super::*;
use dnf_game::{character::attributes::CharacterAttributes, numeric::truncate_i32};
use dnf_pvf::{character::ATTRIBUTE_TAGS, equipment::ChangeStatus};

/// 5B60B0 先向零截断，A42BD0 按有符号整数选帧。74h 表示不登记。
pub(super) fn frame(kind: i32, amount: i32) -> Option<i32> {
    let pair = match kind {
        0 | 4 | 15 => [1, 5],
        1 | 16 | 31 => [2, 6],
        3 | 5 => [3, 7],
        2 | 32 => [4, 8],
        8 | 9 => [0x38, 0x3d],
        10 => [0x37, 0x3c],
        11 => [0x36, 0x3b],
        12 => [0x42, 0x43],
        13 => [0x31; 2],
        14 => [0x40, 0x32],
        20..=23 => [kind - 20 + 0xd, kind - 20 + 0x11],
        24 => [0x56, 0x57],
        26 => [0x58, 0x59],
        27 => [0x70, 0x71],
        29 => [0x41, 0x35],
        33 => return Some(if amount > 0 { 0x6f } else { 0x6e }),
        34 => [0x39, 0x3e],
        38 => [0x5d; 2],
        39 => [0x5b; 2],
        40 => [0x5c; 2],
        41 => [0x72, 0x73],
        42..=45 => [kind - 42 + 0x64, kind - 42 + 0x68],
        46 => [0x6c, 0x6d],
        48 => [0x33, 0x34],
        49 => [0x61; 2],
        _ => return None,
    };
    Some(pair[usize::from(amount < 0)])
}

/// A4E205..A4E46F 的百分比只读对应属性，换算截断为零时仍显示原操作数。
fn value(a: &CharacterAttributes, c: &ChangeStatus, raw: i32) -> Result<i32> {
    if !c.percent {
        return Ok(raw);
    }
    let base = match c.kind {
        0..=3 => a.primary_stats()?[[0, 1, 3, 2][c.kind as usize]],
        4 | 31 => a.weapon_attack[usize::from(c.kind == 31)].integer(),
        5 | 32 => a.equipment_defense[usize::from(c.kind == 32)].integer(),
        8 => a.integer("[jump power]")?,
        10 => a.action_speed("[attack speed]")?,
        11 => a.action_speed("[move speed]")?,
        12 => a.action_speed("[cast speed]")?,
        15 | 16 => {
            return Ok(truncate_i32(
                f64::from(a.critical_hit[(c.kind - 15) as usize]) + f64::from(raw),
            ));
        }
        20..=24 => a.integer(ATTRIBUTE_TAGS[6 + (c.kind as usize - 20) % 4])?,
        41 => a.hit_stun.integer(),
        42..=46 => a.elemental_damage[(c.kind as usize - 42) % 4].integer(),
        _ => return Ok(raw),
    };
    let n = truncate_i32(f64::from(base.wrapping_mul(raw)) * f64::from(0.01f32));
    Ok(if n == 0 { raw } else { n })
}

/// 9E866B..9E8BB9 中同帧的多项能力按调用顺序分行，不把装备攻击和力量合成一个值。
const LABELS: &[(i32, i32)] = &[
    (0, 0x151),
    (4, 0x155),
    (15, 0x526),
    (1, 0x153),
    (31, 0x157),
    (16, 0x1569),
    (3, 0x152),
    (5, 0x156),
    (2, 0x154),
    (32, 0x158),
    (8, 0x177),
    (12, 0x175),
    (11, 0x173),
    (10, 0x174),
    (34, 0x176),
    (20, 0x507),
    (21, 0x508),
    (22, 0x509),
    (23, 0x50a),
    (24, 0x15d),
    (13, 0x1d5b),
    (48, 0x6986),
    (14, 0x1d5c),
    (29, 0x1d5d),
    (26, 0x5477),
    (42, 0x5424),
    (43, 0x5426),
    (44, 0x542a),
    (45, 0x5428),
    (46, 0x5476),
    (33, 0x1000),
    (27, 0xfef),
    (41, 0x537e),
    (49, 0xac73),
];

#[derive(Default)]
pub(super) struct Changes {
    pub frames: Vec<i32>,
    exorcism: Option<i32>,
    totals: Vec<(i32, i32, f32)>,
    /// 每个图标可由多个实际来源叠加。只保留有效的结束时间。
    times: Vec<(i32, i32, Option<i32>)>,
}

impl Changes {
    /// 5B6005 只接收本机角色的已登记属性。定时附加、场地附加和物品共用一次选帧。
    pub fn collect<'a>(
        actor: &'a CharacterRuntime,
        effects: impl Iterator<Item = (StatusIconSource<'a>, i32)>,
        touch: bool,
        dungeon: bool,
    ) -> Result<Self> {
        let mut out = Self::default();
        let now = actor.resources.now_ms;
        if dungeon {
            // 4E7E6E..4E7EBE。两个临界常量均按原单精度比较，9E8A3B 再以扩展精度算百分比。
            if let Some(rate) = actor.attributes.exorcism_multiplier
                && !(0.99_f32..=1.01_f32).contains(&rate)
            {
                let kind = if rate > 1. { 39 } else { 40 };
                if let Some(id) = frame(kind, 0) {
                    out.remember(id, None, None);
                    out.exorcism = Some(truncate_i32((f64::from(rate) - 1.) * 100.));
                }
            }
            for (change, remaining, skill) in actor.status_changes(now) {
                out.add(actor, change, touch.then_some(remaining).flatten(), skill)?;
            }
            if touch {
                for (kind, active) in actor.resources.statuses.active() {
                    if let Some(frame) = icon(kind) {
                        for instance in active
                            .instances
                            .iter()
                            .filter(|instance| instance.level > 0)
                        {
                            out.remember(frame, Some(instance.remaining()), None);
                        }
                    }
                }
            }
        }
        for (source, remaining) in effects {
            let duration = (touch && remaining > 0).then_some(remaining);
            match source {
                StatusIconSource::Change(c) => out.add(actor, c, duration, None)?,
                StatusIconSource::Frame(id) => out.remember(id, duration, None),
            }
        }
        Ok(out)
    }

    /// A4DF90 按能力累计，命中率忽略分组符号，暴击与装备攻击等共用图标但各占一行。
    fn add(
        &mut self,
        actor: &CharacterRuntime,
        c: &ChangeStatus,
        remaining: Option<i32>,
        skill: Option<i32>,
    ) -> Result<()> {
        let raw = truncate_i32(f64::from(c.value));
        let Some(id) = frame(c.kind, raw) else {
            return Ok(());
        };
        self.remember(id, remaining, skill);
        // 9E881D 固定查询正向的 13，9E8ADF 固定查询负向的 49。
        if matches!((c.kind, raw), (13, ..0) | (49, 0..)) {
            return Ok(());
        }
        let n = value(&actor.attributes, c, raw)? as f32;
        if let Some(row) = self
            .totals
            .iter_mut()
            .find(|r| r.1 == c.kind && (c.kind == 33 || r.0 == id))
        {
            row.2 += n;
        } else {
            self.totals.push((id, c.kind, n));
        }
        Ok(())
    }

    /// 没有倒计时的场地附加只登记图标。多项变化共用同一图标和期限时只显示一次。
    fn remember(&mut self, id: i32, remaining: Option<i32>, skill: Option<i32>) {
        if !self.frames.contains(&id) {
            self.frames.push(id);
        }
        if let Some(ms) = remaining {
            let record = (id, ms, skill);
            if !self.times.contains(&record) {
                self.times.push(record);
            }
        }
    }

    /// 多个效果共用一个图标时，先展示即将过期的图标。
    pub(super) fn earliest(&self, id: i32) -> i32 {
        self.times
            .iter()
            .filter(|r| r.0 == id)
            .map(|r| r.1)
            .min()
            .unwrap_or(i32::MAX)
    }

    /// 来源名称沿用技能说明的 PVF 文本，无明确技能来源的状态只展示倒计时。
    pub(super) fn duration(
        &self,
        id: i32,
        actor: &CharacterRuntime,
        assets: &Assets,
    ) -> Result<String> {
        let mut lines = Vec::new();
        for &(_, remaining, skill) in self.times.iter().filter(|r| r.0 == id) {
            let name = skill
                .and_then(|key| GetSkill(&actor.skills, key))
                .and_then(|s| s.data.description.name.as_ref())
                .map(|name| assets.script_text(name))
                .transpose()?;
            let time = format!("{:.1}s", remaining as f64 / 1000.);
            let line = if let Some(name) = name {
                format!("{name}  {time}")
            } else {
                time
            };
            if !lines.contains(&line) {
                lines.push(line);
            }
        }
        Ok(lines.join("\n"))
    }

    /// 9E8370 对回复量换算单位，命中率反号，零值不生成明细。
    pub fn help(&self, id: i32, assets: &Assets) -> Result<String> {
        let mut lines = Vec::new();
        if matches!(id, 0x5b | 0x5c)
            && let Some(percent) = self.exorcism.filter(|&value| value != 0)
        {
            return Ok(format!("{} : {percent:+}%", assets.strings.getStr(0x9c64)?));
        }
        for &(kind, label) in LABELS {
            let Some(row) = self
                .totals
                .iter()
                .find(|r| r.1 == kind && (r.0 == id || (kind == 33 && matches!(id, 0x6e | 0x6f))))
            else {
                continue;
            };
            let n = truncate_i32(f64::from(row.2));
            if n == 0 {
                continue;
            }
            let shown = match kind {
                14 => truncate_i32(f64::from(n) * f64::from(0.59999996f32)),
                29 => n.wrapping_mul(3),
                33 => n.wrapping_neg(),
                _ => n,
            };
            lines.push(format!("{} : {shown:+}", assets.strings.getStr(label)?));
        }
        Ok(lines.join("\n"))
    }
}

/// 实际 DGN 的正负、相等和略高于要求的四种情况。提示按 x87 单精度回读，不能四舍五入。
#[test]
fn status_icon_exorcism_popup() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let assets = Assets::open(&root)?;
    let mut player =
        dnf_game::jobs::player::PlayerCharacter::load_job(&assets.pvf, 0, [0.; 3], 0, 0, 60, 0)?;
    let rule = dnf_pvf::town::dungeon::DungeonScript::load(&assets.pvf, 62)?
        .exorcism()
        .unwrap();
    for (total, expected) in [
        (40, Some((0x5c, -50))),
        (80, None),
        (81, None),
        (120, Some((0x5b, 9))),
        (160, Some((0x5b, 19))),
    ] {
        let r = &mut player.runtime;
        r.attributes.exorcism_multiplier = Some(rule.multiplier(0, total));
        let entries = Changes::collect(r, std::iter::empty(), true, true)?;
        if let Some((frame, percent)) = expected {
            assert_eq!(entries.frames, [frame]);
            assert_eq!(
                entries.help(frame, &assets)?,
                format!("{} : {percent:+}%", assets.strings.getStr(0x9c64)?)
            );
        } else {
            assert!(entries.frames.is_empty());
        }
    }
    Ok(())
}
