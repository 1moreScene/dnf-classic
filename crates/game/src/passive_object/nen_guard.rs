//! 607DC0、6D1BB0、6D1CE0 的 CNVehomosNenGuard。主体、地面和光效各有自己的动画时钟。
/// 物件表和创建报文共用的念气环绕与念气罩模板。
pub(crate) const SPIRAL_NEN: u16 = 21007;
pub(crate) const NEN_GUARD: u16 = 21010;

use crate::global::animation::{
    GetAnimationFrameIndex, ProcAnimation, SetAnimationCurrentTimeByFrame, SetfRotateAngle,
};
use crate::global::motion::GetUniformVelocity;
use crate::global::skill::{GetIntData, GetLevelData};
use super::*;
use crate::character::action_effects::CNDrawTail;
use std::cell::RefCell;

/// 654E03、65211D 同一来源的不同实例分别持有原创建参数，释放时一并回收。
pub(super) enum Instance {
    Spiral {
        remaining: u8,
        defense: u16,
        tail: RefCell<Option<SpiralTail>>,
    },
    Guard {
        duration: i32,
        hp: i32,
        diameter: i32,
        protection: i32,
        glow: bool,
    },
}

pub(super) struct SpiralTail {
    shape: CNDrawTail,
    frames: Vec<WorldAnimation>,
}

impl SpiralTail {
    /// 655060 以 OBJ 目录为基准取 SpiralNenTail1 至 4，资源共享、时钟独立。
    pub(super) fn load(pvf: &Archive) -> Result<Box<[EffectClip; 4]>> {
        Ok(Box::new([
            EffectClip::load(
                pvf,
                "passiveobject/character/fighter/animation/spiralnentail1.ani",
            )?,
            EffectClip::load(
                pvf,
                "passiveobject/character/fighter/animation/spiralnentail2.ani",
            )?,
            EffectClip::load(
                pvf,
                "passiveobject/character/fighter/animation/spiralnentail3.ani",
            )?,
            EffectClip::load(
                pvf,
                "passiveobject/character/fighter/animation/spiralnentail4.ani",
            )?,
        ]))
    }

    /// 654F81..655103 根据画质注册 0/4/8 层。资源列及透明度分别以层数、层数减一作分母。
    fn start(clips: &[EffectClip; 4], quality: usize, now: i32) -> Result<Self> {

        let count = *[0, 4, 8]
            .get(quality)
            .context("invalid CNSpiralNen quality")?;
        let mut frames = Vec::with_capacity(count as usize);
        for i in 0..count {
            let index = GetUniformVelocity(1., 5., i, count).min(4) - 1;
            let mut frame = clips[index as usize].CreatePooledObject(now, [0; 3], true)?;
            frame.alpha = Some(GetUniformVelocity(255., 50., i, count - 1) as u8);
            frames.push(frame);
        }
        let shape =
            CNDrawTail::distance_records((0..frames.len()).map(|i| (i, 10)).collect(), false);
        Ok(Self { shape, frames })
    }
}

pub(super) struct Guard {
    duration: i32,
    hp: i32,
    diameter: i32,
    layers: [AttachedClip; 2],
}

impl Guard {
    /// 6D1BBD、6D1BE8、6D1C5D 顺序读取时长、生命及直径，两份附层使用原槽。
    pub(super) fn load(
        pvf: &Archive,
        owner: &str,
        doc: &PassiveObjectDocument,
    ) -> Result<Box<Self>> {
        let &[duration, hp, diameter, ..] = doc.int_data.as_slice() else {
            anyhow::bail!("missing CNVehomosNenGuard data")
        };
        Ok(Box::new(Self {
            duration,
            hp,
            diameter,
            layers: Self::layers(pvf, owner, doc)?,
        }))
    }

    /// 652057、6D1C0A 使用同一对地面与光效槽，各自保持自己的时钟。
    pub(super) fn layers(
        pvf: &Archive,
        owner: &str,
        doc: &PassiveObjectDocument,
    ) -> Result<[AttachedClip; 2]> {
        let [floor, effect, ..] = doc.motions.as_slice() else {
            anyhow::bail!("missing NenGuard layers")
        };
        Ok([
            AttachedClip::load(pvf, owner, floor, 0, 0)?,
            AttachedClip::load(pvf, owner, effect, 0, 0)?,
        ])
    }
}

impl PassiveObject {
    /// 654C10..654D5B 先画本体，再传入相对施放者的三轴位置，在绘制尾迹时叠加实时施放者坐标。
    pub fn draw_spiral_tail(
        &self,
        parent: [i32; 3],
        quality: usize,
        now: i32,
        mut draw: impl FnMut(usize, &WorldAnimation) -> Result<()>,
    ) -> Result<()> {
        let (Some(Instance::Spiral { tail, .. }), factory::Class::CNSpiralNen(clips)) =
            (self.additional.nen.as_deref(), &self.definition.class)
        else {
            return Ok(());
        };
        let mut storage = tail.borrow_mut();
        if storage.is_none() {
            *storage = Some(SpiralTail::start(clips, quality, self.motion.spawn.at)?);
        }
        let tail = storage.as_mut().unwrap();
        if tail.frames.is_empty() {
            return Ok(());
        }
        let here = self.position();
        tail.shape
            .advance(std::array::from_fn(|i| here[i] - parent[i]));
        for (slot, _, point, rotation) in tail.shape.rotated_samples() {
            let frame = &mut tail.frames[slot];
            frame.position = std::array::from_fn(|i| point[i] + parent[i]);
            ProcAnimation(&mut frame.animation, now)?;
            SetfRotateAngle(&mut frame.animation, rotation);
            draw(slot, frame)?;
        }
        Ok(())
    }
    /// 654E4C 物防的有效期与物件生命一致，忽略已经注销但尚待清表的实例。
    pub(crate) fn spiral_defense(&self) -> Option<i32> {
        match self.additional.nen.as_deref()? {
            Instance::Spiral { defense, .. } if !self.dead => Some(i32::from(*defense)),
            _ => None,
        }
    }

    /// 654D70 的 +268 在公共 STUCK 分支之前累计活动受体的命中次数。
    pub(super) fn spiral_contact(&mut self) -> Result<()> {
        if matches!(self.hit_target, Some(Key::Passive(..))) {
            return Ok(());
        }
        if let Some(Instance::Spiral { remaining, .. }) = self.additional.nen.as_deref_mut() {
            *remaining = remaining.wrapping_sub(1);
            if *remaining == 0 {
                self.destroy()?;
            }
        }
        Ok(())
    }

    /// 651F90 用原来源等级计算各层及受击框，参数不写回共享声明。
    pub(crate) fn install_nen_guard(
        &mut self,
        s: &crate::skill::CNRDSkill,
        m: &mut crate::skill::SkillModifierChain,
        quality: usize,
    ) -> Result<()> {
        ensure!(
            matches!(self.definition.class, factory::Class::CNNenGuard(_))
                && self.additional.nen.is_none(),
            "invalid NenGuard instance"
        );
        self.additional.nen = Some(Box::new(Instance::Guard {
            duration: GetLevelData(s, 0, self.level, Some(m)),
            hp: GetLevelData(s, 2, self.level, Some(m)),
            diameter: GetLevelData(s, 1, self.level, Some(m)),
            protection: GetIntData(s, 1, Some(m)),
            glow: quality > 0,
        }));
        self.start_nen_guard()
    }

    /// 时长、生命、直径与两份缓存由派生类提供，后续消费与怪物的念气罩共用。
    fn guard(&self) -> Option<(i32, i32, i32, &[AttachedClip; 2])> {
        match &self.definition.class {
            factory::Class::CNVehomosNenGuard(g)
            | factory::Class::CNVehomosNenGuardReverse(g) => Some((g.duration, g.hp, g.diameter, &g.layers)),
            factory::Class::CNNenGuard(layers) => {
                let Instance::Guard {
                    duration,
                    hp,
                    diameter,
                    ..
                } = self.additional.nen.as_deref()?
                else {
                    return None;
                };
                Some((*duration, *hp, *diameter, layers))
            }
            _ => None,
        }
    }

    /// 652464 仅破罩瞬间的保护者触发受击框延时恢复。自然到期和自行走出均不触发。
    pub(crate) fn nen_guard_break(&self) -> Option<([i32; 3], i32, i32)> {
        let Instance::Guard {
            diameter,
            protection,
            ..
        } = self.additional.nen.as_deref()?
        else {
            return None;
        };
        (self.visual_index == 2 && self.hp.is_some_and(|v| v <= 0))
            .then(|| (self.position(), diameter / 2, *protection))
    }

    /// 6522DA 与 69F750 的角色防护物件共用耐久入口，保护效果另按各自范围判定。
    pub(crate) fn player_guard(&self) -> bool {
        // 69DB30、690F00、695750 写入实际装置耐久，按所属角色的受体席判交。
        self.deflect_hp().is_some() || self.device_hp().is_some_and(|hp|hp>0) || self.wall_hp().is_some() || matches!(self.definition.class, factory::Class::CNNenGuard(_))
    }

    /// 6D1BF1、6D1C04 写的是物件本身的最大与当前生命。
    pub(super) fn nen_guard_durability(&self) -> Option<i32> {
        self.guard().map(|(_, hp, _, _)| hp)
    }

    /// DBCF10 为 1/240 的单精度值。主体受击框和三个绘制层使用同一倍率。
    pub(super) fn start_nen_guard(&mut self) -> Result<()> {
        let Some((_, hp, diameter, layers)) = self.guard() else {
            return Ok(());
        };
        let layers = layers.clone();
        self.hp = Some(hp);
        let scale = diameter as f32 * (1. / 240.);
        for (i, layer) in layers.iter().enumerate() {
            // 65207C 低画质仍建立地面层，省去第二个光效。
            if i == 1
                && matches!(
                    self.additional.nen.as_deref(),
                    Some(Instance::Guard { glow: false, .. })
                )
            {
                continue;
            }
            let mut sub = layer.start(self.last, 0.)?;
            sub.scale = scale;
            sub.ground = i == 0;
            self.attached.push(sub);
        }
        let instance = self.additional.nen.take();
        self.scale_motion(scale)?;
        self.additional.nen = instance;
        self.class_sound("NEN_GUARD");
        Ok(())
    }

    /// D97104 的 +390、+394 由 6D1A30、6D19C0 拒绝同队对象。
    pub(crate) fn reverse_nen_guard(&self) -> bool {
        matches!(self.definition.class, factory::Class::CNVehomosNenGuardReverse(_))
    }

    /// 6D18E0 和 6D19C0 共用直径及生效阶段。队伍关系由受体判定。
    pub(crate) fn nen_guard_area(&self) -> Option<([i32; 3], i32)> {
        let (_, _, diameter, _) = self.guard()?;
        (!self.dead && self.visual_index < 2).then(|| (self.position(), diameter / 2))
    }

    /// 6D1CF0 耐久耗尽切到剩余 400 毫秒。6D1E58 在维持状态循环，退出时解保护并跳转主层和地面。
    pub(super) fn advance_nen_guard(&mut self, now: i32) -> Result<()> {
        let Some((duration, _, _, _)) = self.guard() else {
            return Ok(());
        };
        let mut elapsed = now.wrapping_sub(self.last_class_reset);
        if self.hp.is_some_and(|hp| hp <= 0) && elapsed < duration {
            self.last_class_reset = now.wrapping_sub(duration);
            elapsed = duration;
        }
        let body = self
            .animation
            .as_mut()
            .context("missing CNVehomosNenGuard body")?;
        let frame = GetAnimationFrameIndex(body).unwrap_or_default();
        match self.visual_index {
            0 if frame >= 4 => self.visual_index = 1,
            1 if frame >= 9 => {
                SetAnimationCurrentTimeByFrame(body, 4, now)?;
            }
            1 if elapsed > duration => {
                self.visual_index = 2;
                SetAnimationCurrentTimeByFrame(body, 10, now)?;
                if let Some(floor) = self.attached.iter_mut().find(|a| a.ground) {
                    SetAnimationCurrentTimeByFrame(&mut floor.clock, 5, now)?;
                }
            }
            _ => {}
        }
        if elapsed >= duration.wrapping_add(400) {
            self.destroy()?;
        }
        Ok(())
    }
}
