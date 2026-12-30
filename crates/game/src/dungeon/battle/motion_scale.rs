//! 470DA0 的参数由派生初始化提供。模板动作、装备框、首帧尺寸和绘制共用一次求值。
use super::*;

mod factory;

enum Source {
    Fixed(f32),
    Percent(usize),
    Health(usize, usize),
    DefaultPercent(usize, f32),
    Summon(usize),
}

/// +1D8 按零基列取本次登记的 MOB。只有携带召唤等级的实例走 +664 和 BC7400。
pub(super) fn initial(mob: &Doc, index: u16, summon_level: u8) -> Result<f32> {
    let percent = match factory::source(index) {
        None => return Ok(1.),
        Some(Source::Fixed(rate)) => return Ok(rate),
        Some(Source::Health(col, _) | Source::Percent(col)) => {
            mob.field("[int data]")?.integer(col)?
        }
        Some(Source::DefaultPercent(col, default)) => {
            match mob
                .last("[int data]")
                .map(|row| row.integer(col))
                .transpose()?
            {
                Some(value) if value != 0 => value,
                _ => return Ok(default),
            }
        }
        Some(Source::Summon(_)) if summon_level == 0 => return Ok(1.),
        Some(Source::Summon(first)) => {
            let ints = mob.field("[int data]")?;
            crate::numeric::truncate_i32(crate::random::interpolate_range(
                ints.integer(first)? as f32,
                ints.integer(first + 1)? as f32,
                summon_level.into(),
                30,
            ))
        }
    };
    Ok(percent as f32 * 0.01)
}

/// 7EB949 的第二列只供后续 AD7B20 的图像下限使用。
pub(super) fn minimum_image_rate(mob: &Doc, index: u16) -> Result<Option<f32>> {
    let Some(Source::Health(_, col)) = factory::source(index) else {
        return Ok(None);
    };
    Ok(Some(mob.field("[int data]")?.integer(col)? as f32 * 0.01))
}

impl Monster {
    /// 7EE8CD…7EE91B 按当前生命占出生上限的比例覆盖动作表图像，保留构造时的判定框。
    pub(super) fn update_health_image_rate(&mut self) {
        let Some(minimum) = self.data.minimum_image_rate else {
            return;
        };
        let ratio = f64::from(self.hp) / f64::from(self.data.hp);
        let rate = ((ratio * f64::from(self.data.motion_scale)) as f32).max(minimum);
        self.animation.image_rate = Some([rate; 2]);
    }
}

/// 7B8CD7 清空累计次数和上一次计数。待处理等级在能访问 PVF 的战斗阶段结算。
#[derive(Default)]
pub(super) struct Growth {
    previous: usize,
    steps: u8,
    pending: u8,
}

impl Monster {
    /// 470DA0 的实例变化不会写回共享模板，也不影响独立准备层。
    pub(super) fn instance_scale(&self) -> f32 {
        if self.rebirth.as_ref().is_some_and(|s| s.weakened) {
            return 1. - 0.1;
        }
        if let Some(z) = &self.zombie {
            return (1. + f64::from(z.growth.steps * 10) * f64::from(0.01_f32)) as f32;
        }
        self.knight_scale()
    }

    /// 838860 累计四席角色可解除的附加数。一次检查无论新增多少只增长一档，减少只更新比较基准。
    pub(super) fn check_growth(&mut self, player: &PlayerCharacter, others: &[&PlayerCharacter]) {
        if !factory::grows(self.info.monster_index) {
            return;
        }
        let count = std::iter::once(player)
            .chain(others.iter().copied())
            .map(|p| {
                p.runtime
                    .common_skills
                    .dispellable_count(&p.runtime.resources.enchantments)
            })
            .sum();
        let growth = &mut self.zombie.as_mut().unwrap().growth;
        let old = std::mem::replace(&mut growth.previous, count);
        if count > old && growth.steps < 5 {
            growth.steps += 1;
            growth.pending += 1;
            self.refresh_instance_clip();
            self.native.sounds.extend(["KALKAZAK_01", "ENLARGE"]);
        }
    }
}

impl Battle {
    /// 837F20 和 823530 通过 +5CC 重读属性。上调补最大生命差额，下调只截到新上限。
    pub(super) fn reload_monster_level(
        &mut self,
        pvf: &Archive,
        index: usize,
        level: u8,
        abilities: Option<&Doc>,
    ) -> Result<()> {
        let m = &mut self.monsters[index];
        let previous = m.max_hp();
        let old_level = m.info.monster_level;
        let mut info = m.info.clone();
        info.monster_level = level;
        let origin = if let Some(s) = &m.summon {
            Origin::Summon(
                summon::Growth {
                    inherited: s.inherited,
                    rates: self.summons.growth_rates,
                    level: s.row.parameters.map_or(0, |v| v.skill_level),
                },
                self.monster_difficulty,
            )
        } else {
            Origin::Placement(
                self.monster_difficulty,
                self.room_seed,
                false,
                &m.data.display.properties,
            )
        };
        let mut data = Template::load_with_abilities(
            pvf,
            &self.monster_resources.paths,
            &info,
            &self.tables,
            &self.monster_resources,
            origin,
            abilities,
        )?;
        data.tower_hp = m.data.tower_hp;
        data.set_apc_summon_hp(m.data.apc_hp_rate);
        data.attacker.final_damage_multiplier = m.data.attacker.final_damage_multiplier;
        data.display.element = m.data.display.element;
        data.display
            .properties
            .clone_from(&m.data.display.properties);
        m.data = Arc::new(data);
        m.info = info;
        let new_max = m.max_hp();
        m.hp = (m.hp
            + if level < old_level {
                0
            } else {
                new_max - previous
            })
        .min(new_max);
        Ok(())
    }

    /// 83898D 紧随倍率变化增加一级。仅在 501820 控制端检查产生请求后消费。
    pub(super) fn resolve_growth(&mut self, pvf: &Archive, now: i32) -> Result<()> {
        for index in 0..self.monsters.len() {
            let m = &self.monsters[index];
            let Some(z) = &m.zombie else { continue };
            if z.growth.pending == 0 || m.hp <= 0 || m.acknowledged {
                continue;
            }
            let level = m
                .info
                .monster_level
                .checked_add(z.growth.pending)
                .context("monster level overflow")?;
            self.reload_monster_level(pvf, index, level, None)?;
            let m = &mut self.monsters[index];
            m.zombie.as_mut().unwrap().growth.pending = 0;
            m.refresh_instance_clip();
            if let Some(speed) = m.motion_speed(m.state) {
                m.animation.change_speed(speed, now)?;
            }
        }
        Ok(())
    }
}

use crate::passive_object::{AttachedAnimation, AttachedClip};

/// 帧触发的附件有两个来源。ACT 的 SUB ANI 受 AE3770 控制，+3B0 的动画已在动作表中缩放。
pub(super) struct Layer {
    pub(super) clip: AttachedClip,
    pub(super) offset: [i32; 2],
    extra_scale: Option<f32>,
}

impl Layer {
    /// ACT 自己加载附层，保留各帧的原始图像参数。
    pub(super) fn action(clip: AttachedClip, offset: [i32; 2]) -> Self {
        Self {
            clip,
            offset,
            extra_scale: None,
        }
    }

    /// 470F30 遍历 +38 的附加动作，4A7269 只给节点横坐标应用朝向。
    pub(super) fn extra(mut clip: AttachedClip, offset: [i32; 2], rate: f32) -> Self {
        clip.scale_boxes(rate);
        Self {
            clip,
            offset,
            extra_scale: Some(rate),
        }
    }

    /// 正常推进和 ACT 回拨重建共用同一倍率，独立动画不继承目标的尺寸覆盖。
    pub(super) fn start(&self, now: i32, rotation: f32) -> Result<AttachedAnimation> {
        let mut animation = self.clip.start(now, rotation)?;
        if let Some(rate) = self.extra_scale {
            animation.scale = rate;
        }
        Ok(animation)
    }

    /// AE3770 只访问当前 ACT 的动画，不覆盖同帧挂入的怪物附加动作。
    pub(super) fn action_owns(&self, clock: &CNRDAnimation) -> bool {
        self.extra_scale.is_none() && self.clip.owns(clock)
    }
}
