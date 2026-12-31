//! 51F090 独立动画只参与地图排序和绘制，不增加被动对象身份、碰撞或伤害。
use crate::global::animation::GetAnimationFrameIndex;
use super::{EffectClip, PassiveObject, WorldAnimation, factory::Class};
use anyhow::{Result, ensure};
use dnf_pvf::Archive;

/// DBB710 的七个世界坐标偏移，朝向只影响绘制，不改变偏移顺序。
const OFFSETS: [[i32; 2]; 7] = [
    [22, -12],
    [-117, 15],
    [-126, 37],
    [104, -6],
    [-60, 58],
    [76, 33],
    [10, 80],
];

pub(super) struct Eruption {
    interval: i32,
    groups: [[EffectClip; 2]; 2],
    glow: EffectClip,
}

impl Eruption {
    /// 64743A 读取剑士 SD；FE63A8 每组的第三项共用同一张发光动画。
    pub(super) fn load(pvf: &Archive) -> Result<Self> {
        let interval = dnf_pvf::sd::Document::parse(&pvf.read("data/skill/swordman.sd")?)?
            .int("orb effect term")?;
        ensure!(interval > 0, "invalid orb effect term");
        let clip = |path| EffectClip::load(pvf, path);
        Ok(Self {
            interval,
            groups: [
                [
                    clip(
                        "passiveobject/character/swordman/animation/outragebreak/bloodexp1_none.ani",
                    )?,
                    clip(
                        "passiveobject/character/swordman/animation/outragebreak/bloodexp1_ldodge.ani",
                    )?,
                ],
                [
                    clip(
                        "passiveobject/character/swordman/animation/outragebreak/bloodexp2_none.ani",
                    )?,
                    clip(
                        "passiveobject/character/swordman/animation/outragebreak/bloodexp2_ldodge.ani",
                    )?,
                ],
            ],
            glow: clip(
                "passiveobject/character/swordman/animation/outragebreak/bloodexp_glow.ani",
            )?,
        })
    }
}

impl PassiveObject {
    /// 64786A 查 +F4 数组第二项的 +F8，floor_blood 第四帧和地裂主体不是同一时刻。
    pub(crate) fn floor_erupting(&self) -> bool {
        const FLOOR_BLOOD_INDEX: usize = 1;
        const ERUPTION_FRAME: usize = 4;
        let Class::OutRageFloor(motions, _) = &self.definition.class else {
            return false;
        };
        self.class_emitted
            || super::AttachedClip::getCustomAnimation(motions, &self.attached, FLOOR_BLOOD_INDEX)
                .and_then(GetAnimationFrameIndex)
                .is_some_and(|frame| frame >= ERUPTION_FRAME)
    }

    /// 5FC890、647793、647B10 在首次推进或计时器触发时登记独立动画，沿用同一世界动画时钟。
    pub(crate) fn emit_independent(
        &mut self,
        now: i32,
        effects: &mut Vec<WorldAnimation>,
    ) -> Result<()> {
        let [x, y, z] = self.position();
        let mut add = |clip: &EffectClip, pos, right, scale| -> Result<()> {
            let mut fx = clip.CreatePooledObject(now, pos, right)?;
            fx.independent = true;
            fx.scale = scale;
            effects.push(fx);
            Ok(())
        };
        match &self.definition.class {
            Class::HopSmashSub(back) if !self.class_emitted => {
                // 5FC9F2、5FC9FE 同时减去 Y 与 Z，屏幕锚点不动，脚底排序在角色后。
                for clip in back.iter() {
                    add(
                        clip,
                        [x, y - 20, z - 20],
                        self.motion.right,
                        self.body_scale(),
                    )?;
                }
                self.class_emitted = true;
            }
            Class::OutRageFloor(_, impact) if self.next_visual.is_none() => {
                add(impact, [x, y, 0], self.motion.right, 1.)?;
                self.next_visual = Some(now);
            }
            Class::OutRageBlood(data)
                if self.next_visual.is_none_or(|t| now.wrapping_sub(t) >= 0) =>
            {
                // B2FAA0 的立即首发及按当前时刻重置。攻击重置另有独立计时器。
                let [dx, dy] = OFFSETS[self.visual_index];
                self.visual_index = (self.visual_index + 1) % OFFSETS.len();
                self.next_visual = Some(now.wrapping_add(data.interval));
                let mut bit = || {
                    crate::random::next_time_random(None, &mut self.random, &mut || now as u32) % 2
                };
                let group = &data.groups[bit() as usize];
                let right = bit() != 0;
                for clip in [&group[0], &group[1], &data.glow] {
                    add(clip, [x + dx, y + dy, 0], right, 1.)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}
