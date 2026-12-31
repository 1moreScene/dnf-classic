//! CNSummonMonsterWithEffect 的主动画、出场偏移和门的阶段事件。
use crate::global::animation::{CreateAnimation, GetAnimationFrameIndex, IsEnd, ProcAnimation, Rewind};
use super::*;
use anyhow::bail;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum DoorStage {
    #[default]
    Waiting,
    Flash,
    Open,
    Closed,
}

#[derive(Default)]
pub(super) struct Door {
    stage: DoorStage,
    appear: bool,
    moving: bool,
    sounds: Vec<&'static str>,
}

/// 6BDB28…6BDE71 同一个效果号由怪物编号区分上下级，不能从技能号推导资源名。
fn layers(effect: u8, index: u32) -> Result<&'static [&'static str]> {
    Ok(match (effect, index) {
        (1, 60007) => &["monster/spirit/magefireanimation/summon.ani"],
        (1, 60023) => &["monster/spirit/magefirehigheranimation/summon.ani"],
        (2, 60006) => &["monster/spirit/magewateranimation/summon.ani"],
        (2, 60020) => &["monster/spirit/magewaterhigheranimation/summon.ani"],
        (3, 60008) => &["monster/spirit/magedarkanimation/summon.ani"],
        (3, 60021) => &["monster/spirit/magedarkhigheranimation/summon.ani"],
        (4, 60009) => &["monster/spirit/magelightanimation/summon.ani"],
        (4, 60022) => &["monster/spirit/magelighthigheranimation/summon.ani"],
        (6, 60024) => &[
            "monster/casillas/animation/appear/dodge.ani",
            "monster/casillas/animation/appear/normal1.ani",
            "monster/casillas/animation/appear/normal2.ani",
            "monster/casillas/animation/move.ani",
            "equipment/monster/casillas/casillasanimation/move.ani",
        ],
        _ => bail!("unexpected skill circle {effect} for monster {index}"),
    })
}

impl Summon {
    /// 6BD9C8。普通零号阵已经由 create_at 组装，只有特殊阵重选主动画。
    pub(crate) fn set_circle_effect(&mut self, pvf: &Archive, effect: u8, now: i32) -> Result<()> {
        if effect == 0 {
            return Ok(());
        }
        self.circle = layers(effect, self.index)?
            .iter()
            .map(|&path| {
                let ani = Animation::parse_for_playback(&pvf.read(path)?)?;
                Ok((
                    path,
                    CreateAnimation(AnimationClip::from_animation(&ani)?.into(), now)?,
                ))
            })
            .collect::<Result<_>>()?;
        self.circle_effect = effect;
        self.advance_circle(now)
    }

    /// 6BD638 初值 -1 表示结束才交付；6BDB0B 改九，6BE0B6 改十四。
    pub(super) fn ready_to_deliver(&self) -> bool {
        match self.circle_effect {
            0 => self.circle.get(1).is_some_and(|(_, a)| circle_ready(a)),
            6 => self
                .circle
                .first()
                .is_some_and(|(_, a)| IsEnd(a) || GetAnimationFrameIndex(a).is_some_and(|f| f >= 14)),
            _ => self.circle_finished(),
        }
    }

    /// 6BE4B7 只检查主体完成位，移动动画本身循环。
    pub(super) fn circle_finished(&self) -> bool {
        self.circle
            .get(usize::from(self.circle_effect == 0))
            .is_some_and(|(_, a)| IsEnd(a))
    }

    /// 6BE1FA…6BE2D2 出场点相对于阵的坐标，方向只影响横轴。
    pub(super) fn delivery_position(&self, mut point: [i16; 3]) -> [i16; 3] {
        match self.circle_effect {
            2 | 4 => point[2] = point[2].wrapping_add(40),
            6 => point[0] = point[0].wrapping_add(if self.right { 100 } else { -100 }),
            _ => {}
        }
        point
    }

    /// 6BD7FE、6BE304…6BE49F。跳帧仍只触发一遍开门反馈，两层移动同时起动。
    pub(super) fn advance_circle(&mut self, now: i32) -> Result<()> {
        if self.circle_effect != 6 || self.circle.is_empty() {
            for (_, clock) in &mut self.circle {
                ProcAnimation(clock, now)?;
            }
            return Ok(());
        }
        let (gate, moving) = self.circle.split_at_mut(3);
        for (_, clock) in gate.iter_mut() {
            ProcAnimation(clock, now)?;
        }
        let main = &gate[0].1;
        let frame = if IsEnd(main) {
            usize::MAX
        } else {
            GetAnimationFrameIndex(main).unwrap_or_default()
        };
        if self.door.stage == DoorStage::Waiting {
            self.door.sounds.push("CASILLAS_DOOR_FLASH");
            self.door.stage = DoorStage::Flash;
        }
        if frame >= 8 && self.door.stage == DoorStage::Flash {
            self.door.appear = true;
            self.door
                .sounds
                .extend(["CASILLAS_DOOR_OPEN", "BOODONG_CIRCLE_LOOP"]);
            self.door.stage = DoorStage::Open;
        }
        if frame >= 12 && !self.in_battle {
            for (_, clock) in moving {
                if !self.door.moving {
                    Rewind(clock, now)?;
                }
                ProcAnimation(clock, now)?;
            }
            self.door.moving = true;
        }
        if frame >= 15 && self.door.stage == DoorStage::Open {
            self.door.sounds.push("CASILLAS_DOOR_CLOSE");
            self.door.stage = DoorStage::Closed;
        }
        Ok(())
    }

    /// 6BE311 只在门出现时交付一次粒子、闪光和震屏。
    pub fn take_appear_event(&mut self) -> bool {
        std::mem::take(&mut self.door.appear)
    }

    /// 6BE3F3 开门循环声与关门停止使用相同的声音组。
    pub fn take_sounds(&mut self) -> Vec<&'static str> {
        std::mem::take(&mut self.door.sounds)
    }
}
