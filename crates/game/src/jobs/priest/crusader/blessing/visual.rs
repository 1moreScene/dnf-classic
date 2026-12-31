//! DE4B24、D1FE4C、D20634 由受体持有时钟，独立于施法者的动作和房间资源。
use crate::jobs::constants::priest as skill_id;
use crate::global::animation::{AnimationProc, GetAnimationFrameIndex, GetFrameStartTime, IsEnd};
use crate::global::motion::GetUniformVelocity;
use crate::global::object::GetZPos;
use crate::{
    character::{
        change_weapon_color::{CNChangeWeaponColor, WeaponColorPhase},
        equipment_attack::CNStriking,
        equipment_effects::ChangeHpEffect,
        recovery::CNRemoveActiveStatus,
        runtime::CharacterRuntime,
    },
    jobs::common::{CommonSkills, Visual},
    passive_object::EffectClip,
};
use anyhow::{Context, Result};
use dnf_pvf::Archive;
use std::sync::Arc;

#[derive(Debug)]
pub(in crate::jobs) struct Templates {
    pub(in crate::jobs::priest) heal_range: f32,
    striking: [EffectClip; 3],
    slow: [EffectClip; 3],
    fast: EffectClip,
    pub(in crate::jobs::priest) mp: EffectClip,
    cure: [EffectClip; 2],
}

/// 5E36B3、5AF494、5AEB7E 和 5BAF63 的受体动画预载在施法者，实际附加只共享原模板。
pub(crate) fn load(a: &Archive, r: &mut CharacterRuntime) -> Result<()> {
    let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/priest.sd")?)?;
    let clip = |path| EffectClip::load(a, path);
    r.common_skills.blessing_templates = Some(Arc::new(Templates {
        heal_range: *sd
            .floats
            .get("heal random range")
            .context("missing heal random range")?,
        striking: [
            clip("character/priest/effect/animation/striking/buff1.ani")?,
            clip("character/priest/effect/animation/striking/buff2.ani")?,
            clip("character/priest/effect/animation/striking/buff3.ani")?,
        ],
        slow: [
            clip("common/commoneffect/animation/priestslowheal1.ani")?,
            clip("common/commoneffect/animation/priestslowheal2.ani")?,
            clip("common/commoneffect/animation/priestslowheal3.ani")?,
        ],
        fast: clip("common/commoneffect/animation/fastheal.ani")?,
        mp: crate::character::recovery::RecoveryVisual::clip(a, false)?,
        cure: [
            clip("common/commoneffect/animation/priestcure1.ani")?,
            clip("common/commoneffect/animation/priestcure2.ani")?,
        ],
    }));
    Ok(())
}

enum Lifetime {
    Striking(u64),
    SlowHeal(i32),
    FastHeal,
    Cure(Option<CNRemoveActiveStatus>),
}

pub(in crate::jobs) struct Layers {
    lifetime: Lifetime,
    layers: Vec<Visual>,
}

/// 5AE850 的受体绘制分前后两趟，存储顺序与 EXE 成员顺序一致。
fn layer(template: &EffectClip, now: i32, z: i32) -> Result<Visual> {
    Ok(Visual {
        projected_height: 0.,
        alpha: None,
        path: template.path,
        animation: template.start(now)?,
        icon: None,
        offset: [0, 0, z],
    })
}

/// 5E3620 不写武器类别限制。5B6640 每次渲染以受体当前主体的武器附层为准。
pub(super) fn striking(
    r: &mut CharacterRuntime,
    t: &Templates,
    order: u64,
    now: i32,
    duration: i32,
    stuck: f32,
) -> Result<()> {
    let phase = WeaponColorPhase {
        effect: 2,
        blend: true,
        colors: [0x6400ffff, 0xdc00ffff],
        duration: 250,
        triangle: true,
    };
    let color = CNChangeWeaponColor {
        skill: skill_id::STRIKING,
        start: now,
        duration,
        weapon_types: Vec::new(),
        alpha_only: false,
        first: phase,
        second: phase,
        change_at: -1,
    };
    r.resources.weapon_attack_change = Some(Box::new(CNStriking {
        order,
        stuck,
        color,
    }));
    let entries = &mut r.common_skills.blessing_layers;
    entries.retain(|b| !matches!(b.lifetime, Lifetime::Striking(_)));
    entries.push(Layers {
        lifetime: Lifetime::Striking(order),
        layers: vec![
            layer(&t.striking[0], now, r.height / 2)?,
            layer(&t.striking[1], now, r.height / 2)?,
            layer(&t.striking[2], now, 0)?,
        ],
    });
    Ok(())
}

/// 5AE8D4、5AE93C、5AEAE5 将愈合第一层放在主体锚点，其余两层抵消角色离地高度。
pub(super) fn heal(
    r: &mut CharacterRuntime,
    t: &Templates,
    effect: ChangeHpEffect,
    now: i32,
    duration: i32,
) -> Result<()> {
    let z = -GetZPos(r);
    let instance = if effect == ChangeHpEffect::SlowHeal {
        let mut layers = vec![
            layer(&t.slow[0], now, 0)?,
            layer(&t.slow[1], now, z)?,
            layer(&t.slow[2], now, z)?,
        ];
        // 5AE890、5AEA83 在首帧就通过 FF000000 掩码重写脚本原有的透明度。
        for v in &mut layers {
            v.animation.alpha_override = Some(255);
        }
        Layers {
            lifetime: Lifetime::SlowHeal(now.wrapping_add(duration)),
            layers,
        }
    } else {
        let mut visual = layer(&t.fast, now, 0)?;
        visual.projected_height = f64::from(r.height) * f64::from(0.6_f32);
        Layers {
            lifetime: Lifetime::FastHeal,
            layers: vec![visual],
        }
    };
    r.common_skills.blessing_layers.push(instance);
    Ok(())
}

/// 75D2BD 选择种类二。5BAF63 和 5BAF9E 使用双层 ANI，不走解药的粒子分支。
pub(super) fn cure(
    r: &mut CharacterRuntime,
    t: &Templates,
    now: i32,
    selected: CNRemoveActiveStatus,
) -> Result<()> {
    r.common_skills.blessing_layers.push(Layers {
        lifetime: Lifetime::Cure(Some(selected)),
        layers: vec![layer(&t.cure[0], now, 0)?, layer(&t.cure[1], now, 0)?],
    });
    Ok(())
}

impl Layers {
    /// 5BACA8 在背后绘第一层，5AEA72 在背后绘慢愈合第三层；另外两类都在前景。
    fn behind(&self, i: usize) -> bool {
        matches!(
            (&self.lifetime, i),
            (Lifetime::Cure(_), 0) | (Lifetime::SlowHeal(_), 2)
        )
    }

    /// 5BAE02 以第一层结束撤下净化。武器祝福的三条独立 ANI 只在有效期内播放一次。
    fn active(&self, now: i32, dead: bool, linked: Option<u64>) -> bool {
        match self.lifetime {
            Lifetime::Striking(order) => {
                Some(order) == linked && self.layers.iter().any(|v| !IsEnd(&v.animation))
            }
            Lifetime::SlowHeal(end) => !dead && end.wrapping_sub(now) > 0,
            Lifetime::FastHeal => !dead && !IsEnd(&self.layers[0].animation),
            Lifetime::Cure(_) => !IsEnd(&self.layers[0].animation),
        }
    }
}

impl CharacterRuntime {
    /// 75BE4B 查询受体的有效附加。净化随首层结束，模式 2 的恢复要等累计交付和 ANI 都结束。
    pub(crate) fn has_live_recovery_appendage(&self) -> bool {
        self.damage.delayed.iter().any(|row| row.attached)
            || self.common_skills.blessing_layers.iter().any(|instance| {
                matches!(instance.lifetime, Lifetime::Cure(_) | Lifetime::FastHeal)
                    && !IsEnd(&instance.layers[0].animation)
            })
    }

    /// 5BAD70…5BADDA 在首次附加更新时再查异常是否存在，受体本人作为 +428 的第三个参数。
    pub(in crate::jobs) fn advance_blessings(&mut self, now: i32) -> Result<()> {
        for i in 0..self.common_skills.blessing_layers.len() {
            let Lifetime::Cure(selected) = &mut self.common_skills.blessing_layers[i].lifetime
            else {
                continue;
            };
            if let Some(pending) = selected.take() {
                pending.apply(self)?;
            }
        }
        let order = self
            .resources
            .weapon_attack_change
            .as_ref()
            .map(|v| v.order);
        self.common_skills.advance_blessing_layers(
            now,
            self.height,
            GetZPos(self),
            self.hp.dead,
            order,
        )
    }
}

impl CommonSkills {
    /// 578EA0 按持有者时间推进，5AE8A6 和 5AEA99 在最后三百毫秒将透明度从 255 减到零。
    pub(in crate::jobs) fn advance_blessing_layers(
        &mut self,
        now: i32,
        height: i32,
        z: i32,
        dead: bool,
        linked: Option<u64>,
    ) -> Result<()> {
        for item in &mut self.blessing_layers {
            for (i, v) in item.layers.iter_mut().enumerate() {
                if !IsEnd(&v.animation) {
                    AnimationProc(&mut v.animation, now)?;
                }
                match item.lifetime {
                    Lifetime::SlowHeal(end) => {
                        if i != 0 {
                            v.offset[2] = -z;
                        }
                        let left = end.wrapping_sub(now);
                        v.animation.alpha_override =
                            Some(GetUniformVelocity(0., 255., left, 300) as u8);
                    }
                    Lifetime::Striking(_) if i < 2 => v.offset[2] = height / 2,
                    Lifetime::FastHeal => {
                        v.projected_height = f64::from(height) * f64::from(0.6_f32)
                    }
                    _ => {}
                }
            }
        }
        self.blessing_layers
            .retain(|item| item.active(now, dead, linked));
        Ok(())
    }

    /// 只向渲染层交付本趟仍活动的受体附层，不改主体动作、碰撞和朝向。
    pub fn blessing_visuals(&self, behind: bool) -> impl Iterator<Item = &Visual> {
        self.blessing_layers
            .iter()
            .filter(|e| self.blessing_attached(e))
            .flat_map(move |entry| {
                entry.layers.iter().enumerate().filter_map(move |(i, v)| {
                    (entry.behind(i) == behind && !IsEnd(&v.animation)).then_some(v)
                })
            })
    }

    /// 775838 的第二个附加与属性父项同去留，驱散和绘制间不要求先推进一次动画。
    fn blessing_attached(&self, entry: &Layers) -> bool {
        match entry.lifetime {
            Lifetime::Striking(order) => self.attached_order(order),
            _ => true,
        }
    }

    /// 5E3830 仅在 Buff1 第四至九帧给当前主体及穿戴子层设置一次附色。
    pub fn blessing_overlay(&self) -> Option<(i16, [u8; 4])> {
        let row = self
            .blessing_layers
            .iter()
            .find(|e| matches!(e.lifetime, Lifetime::Striking(_)) && self.blessing_attached(e))?;
        let clock = &row.layers[0].animation;
        if IsEnd(clock) {
            return None;
        }
        let alpha = match GetAnimationFrameIndex(clock)? {
            4..=5 => 100,
            6..=9 => {
                let start = GetFrameStartTime(clock, 6);
                let t = clock
                    .frame_start_ms
                    .wrapping_add(clock.frame_elapsed_ms())
                    .wrapping_sub(start);
                GetUniformVelocity(100., 0., t, start + 100)
            }
            _ => return None,
        };
        (alpha > 0).then_some((5, [0, 155, 255, alpha as u8]))
    }
}
