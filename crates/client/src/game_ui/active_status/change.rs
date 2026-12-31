//! CNChangeStatus 的图标与悬停明细。帧号属于界面，不改变能力的结算方式。
use dnf_pvf::equipment::change_status as stat;
use dnf_game::global::skill::GetSkill;
use super::*;
use dnf_game::{character::attributes::CharacterAttributes, numeric::truncate_i32};
use dnf_pvf::{character::ATTRIBUTE_TAGS, equipment::ChangeStatus};

/// 5B60B0 先向零截断，A42BD0 按有符号整数选帧。74h 表示不登记。
pub(super) fn frame(kind: i32, amount: i32) -> Option<i32> {
    let pair = match kind {
        stat::STRENGTH | stat::PHYSICAL_ATTACK | stat::PHYSICAL_CRITICAL => [1, 5],
        stat::INTELLIGENCE | stat::MAGICAL_CRITICAL | stat::MAGICAL_ATTACK => [2, 6],
        stat::VITALITY | stat::PHYSICAL_DEFENSE => [3, 7],
        stat::SPIRIT | stat::MAGICAL_DEFENSE => [4, 8],
        stat::JUMP_POWER | stat::JUMP_POWER_ICON => [0x38, 0x3d],
        stat::ATTACK_SPEED => [0x37, 0x3c],
        stat::MOVE_SPEED => [0x36, 0x3b],
        stat::CAST_SPEED => [0x42, 0x43],
        stat::HP_MAX => [0x31; 2],
        stat::HP_REGEN => [0x40, 0x32],
        stat::FIRE_RESISTANCE..=stat::LIGHT_RESISTANCE => [
            kind - stat::FIRE_RESISTANCE + 0xd,
            kind - stat::FIRE_RESISTANCE + 0x11,
        ],
        stat::ALL_ELEMENT_RESISTANCE => [0x56, 0x57],
        stat::ALL_ACTIVE_STATUS_RESISTANCE => [0x58, 0x59],
        stat::STUCK_RESISTANCE => [0x70, 0x71],
        stat::MP_REGEN => [0x41, 0x35],
        stat::STUCK => return Some(if amount > 0 { 0x6f } else { 0x6e }),
        stat::HIT_RECOVERY => [0x39, 0x3e],
        stat::DUNGEON_CLEAR_EXP => [0x5d; 2],
        stat::EXORCISM_BONUS => [0x5b; 2],
        stat::EXORCISM_PENALTY => [0x5c; 2],
        stat::RIGIDITY => [0x72, 0x73],
        stat::FIRE_ATTACK..=stat::LIGHT_ATTACK => [
            kind - stat::FIRE_ATTACK + 0x64,
            kind - stat::FIRE_ATTACK + 0x68,
        ],
        stat::ALL_ELEMENT_ATTACK => [0x6c, 0x6d],
        stat::MP_MAX => [0x33, 0x34],
        stat::COOL_TIME => [0x61; 2],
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
        stat::STRENGTH..=stat::VITALITY => a.primary_stats()?[[0, 1, 3, 2][c.kind as usize]],
        stat::PHYSICAL_ATTACK | stat::MAGICAL_ATTACK => a.weapon_attack[usize::from(c.kind == stat::MAGICAL_ATTACK)].integer(),
        stat::PHYSICAL_DEFENSE | stat::MAGICAL_DEFENSE => a.equipment_defense[usize::from(c.kind == stat::MAGICAL_DEFENSE)].integer(),
        stat::JUMP_POWER => a.integer("[jump power]")?,
        stat::ATTACK_SPEED => a.action_speed("[attack speed]")?,
        stat::MOVE_SPEED => a.action_speed("[move speed]")?,
        stat::CAST_SPEED => a.action_speed("[cast speed]")?,
        stat::PHYSICAL_CRITICAL | stat::MAGICAL_CRITICAL => {
            return Ok(truncate_i32(
                f64::from(a.critical_hit[(c.kind - stat::PHYSICAL_CRITICAL) as usize]) + f64::from(raw),
            ));
        }
        stat::FIRE_RESISTANCE..=stat::ALL_ELEMENT_RESISTANCE => a.integer(ATTRIBUTE_TAGS[6 + (c.kind as usize - stat::FIRE_RESISTANCE as usize) % 4])?,
        stat::RIGIDITY => a.hit_stun.integer(),
        stat::FIRE_ATTACK..=stat::ALL_ELEMENT_ATTACK => a.elemental_damage[(c.kind as usize - stat::FIRE_ATTACK as usize) % 4].integer(),
        _ => return Ok(raw),
    };
    let n = truncate_i32(f64::from(base.wrapping_mul(raw)) * f64::from(0.01f32));
    Ok(if n == 0 { raw } else { n })
}

/// 9E866B..9E8BB9 中同帧的多项能力按调用顺序分行，不把装备攻击和力量合成一个值。
const LABELS: &[(i32, i32)] = &[
    (stat::STRENGTH, 0x151),
    (stat::PHYSICAL_ATTACK, 0x155),
    (stat::PHYSICAL_CRITICAL, 0x526),
    (stat::INTELLIGENCE, 0x153),
    (stat::MAGICAL_ATTACK, 0x157),
    (stat::MAGICAL_CRITICAL, 0x1569),
    (stat::VITALITY, 0x152),
    (stat::PHYSICAL_DEFENSE, 0x156),
    (stat::SPIRIT, 0x154),
    (stat::MAGICAL_DEFENSE, 0x158),
    (stat::JUMP_POWER, 0x177),
    (stat::CAST_SPEED, 0x175),
    (stat::MOVE_SPEED, 0x173),
    (stat::ATTACK_SPEED, 0x174),
    (stat::HIT_RECOVERY, 0x176),
    (stat::FIRE_RESISTANCE, 0x507),
    (stat::WATER_RESISTANCE, 0x508),
    (stat::DARK_RESISTANCE, 0x509),
    (stat::LIGHT_RESISTANCE, 0x50a),
    (stat::ALL_ELEMENT_RESISTANCE, 0x15d),
    (stat::HP_MAX, 0x1d5b),
    (stat::MP_MAX, 0x6986),
    (stat::HP_REGEN, 0x1d5c),
    (stat::MP_REGEN, 0x1d5d),
    (stat::ALL_ACTIVE_STATUS_RESISTANCE, 0x5477),
    (stat::FIRE_ATTACK, 0x5424),
    (stat::WATER_ATTACK, 0x5426),
    (stat::DARK_ATTACK, 0x542a),
    (stat::LIGHT_ATTACK, 0x5428),
    (stat::ALL_ELEMENT_ATTACK, 0x5476),
    (stat::STUCK, 0x1000),
    (stat::STUCK_RESISTANCE, 0xfef),
    (stat::RIGIDITY, 0x537e),
    (stat::COOL_TIME, 0xac73),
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
                let kind = if rate > 1. { stat::EXORCISM_BONUS } else { stat::EXORCISM_PENALTY };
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
        if matches!((c.kind, raw), (stat::HP_MAX, ..0) | (stat::COOL_TIME, 0..)) {
            return Ok(());
        }
        let n = value(&actor.attributes, c, raw)? as f32;
        if let Some(row) = self
            .totals
            .iter_mut()
            .find(|r| r.1 == c.kind && (c.kind == stat::STUCK || r.0 == id))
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
                .find(|r| r.1 == kind && (r.0 == id || (kind == stat::STUCK && matches!(id, 0x6e | 0x6f))))
            else {
                continue;
            };
            let n = truncate_i32(f64::from(row.2));
            if n == 0 {
                continue;
            }
            let shown = match kind {
                stat::HP_REGEN => truncate_i32(f64::from(n) * f64::from(0.59999996f32)),
                stat::MP_REGEN => n.wrapping_mul(3),
                stat::STUCK => n.wrapping_neg(),
                _ => n,
            };
            lines.push(format!("{} : {shown:+}", assets.strings.getStr(label)?));
        }
        Ok(lines.join("\n"))
    }
}

#[cfg(test)]
include!("change_test.rs");
