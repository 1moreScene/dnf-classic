//! 76C708、75B5C0、75B1A0 和 7799D2。意念驱动离手时切换基本攻击及战环精通的动作框。
use crate::global::animation::{GetCurrentAnimation, GetCurrentFrameIndex};
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetIntData, GetLevelData, GetSkill};
use crate::{
    character::{
        action_entry::{ActionEntryRequest, ActionMotion},
        motion_player::{AttackSelection, BodyMotion},
        movement::MovementDirection,
        runtime::CharacterRuntime,
        state::{CharacterState, PauseKind},
    },
    jobs::{
        basic::{self, ActionTable},
        player::{EffectAnimation, PlayerEffects},
    },
    passive_object::EffectClip,
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::Archive;

const AURA: i32 = 15;
const COMBINATION: i32 = 17;
const COMBO: &[i32] = &[2, 2, 4, 3];
const LAYERS: [&str; 4] = [
    "character/priest/effect/animation/battleauramastery/attack12.ani",
    "character/priest/effect/animation/battleauramastery/attack3.ani",
    "character/priest/effect/animation/battleauramastery/attack4.ani",
    "character/priest/effect/animation/battleauramastery/attack5.ani",
];

/// 7579A0、774FCC 先经 562570 读取开通门槛，再用 +670 的当前有效等级比较。
fn unlocked(r: &CharacterRuntime, mut m: &SkillModifierChain, id: i32, column: i32) -> bool {
    GetSkill(&r.skills, id)
        .is_some_and(|s| s.level > 0 && s.level >= GetIntData(s, column, Some(&mut m)))
}

/// DE3CE4 只存四个续段窗口。第五击在第 1 帧前禁止按普通连段前移。
pub(in crate::jobs) fn table(
    r: &CharacterRuntime,
    m: &SkillModifierChain,
    index: i32,
) -> ActionTable {
    let mut t = super::super::TABLE;
    t.combo = crate::jobs::basic::AttackCancelFrames(if unlocked(r, m, COMBINATION, 0) {
        COMBO
    } else {
        &COMBO[..3]
    });
    if index == 4 {
        t.release = [0; 2];
        t.forward = [0; 2];
    }
    t
}

/// 7799D2…779CA5 仅扩展七份指定 CHR 动作。三组门槛和列分别由技能 15 提供。
pub(in crate::jobs) fn battle_aura(
    r: &mut CharacterRuntime,
    m: &mut SkillModifierChain,
    motion: usize,
) -> Result<()> {
    let (threshold, first) = match motion {
        41..=44 => (0, 0),
        20 => (1, 4),
        48 | 49 => (2, 6),
        _ => return Ok(()),
    };
    let mut margins = [0; 4];
    if unlocked(r, m, AURA, threshold) {
        let skill = &r.skills.skills[&AURA];
        let mut level = |column| GetLevelData(skill, column, skill.level, Some(m));
        margins[0] = level(first);
        margins[1] = level(first + 1);
        if motion == 43 {
            margins[2] = level(2);
        }
        if motion == 44 {
            margins[3] = level(3);
        }
    }
    r.resources.motions.extend_attack_boxes(
        BodyMotion {
            action: ActionMotion::Extra,
            index: motion,
        },
        margins,
    )
}

pub(in crate::jobs) struct BasicAttack {
    attacks: [u32; 5],
    jump: u32,
    first: usize,
    stepped: bool,
}
impl BasicAttack {
    /// 75B5C0 前两拳共用动作，75B1A0 逐拳查独立攻击。7AADC0、7AADE0 为跳拳表。
    pub(in crate::jobs) fn load(
        a: &Archive,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<Self> {
        for motion in [0, 41, 42, 43, 44] {
            r.resources
                .motions
                .load_extra(a, motion, r.resources.now_ms)?;
        }
        let mut load = |slot| {
            r.resources
                .load_attack(a, AttackSelection::Extra(slot))?
                .context("缺少蓝拳基本攻击资料")
        };
        let jump = load(0)?;
        let mut attacks = [0; 5];
        for (i, attack) in attacks.iter_mut().enumerate() {
            *attack = load(34 + i)?;
        }
        let first = fx.animations.len();
        for path in LAYERS {
            fx.animations.push(EffectAnimation {
                layer: 1,
                variation: None,
                ground: false,
                alpha: None,
                path: path.into(),
                animation: EffectClip::load(a, path)?.start(r.resources.now_ms)?,
                attached: false,
                scale: 1.,
                offset: [0; 2],
            });
        }
        Ok(Self {
            attacks,
            jump,
            first,
            stepped: false,
        })
    }

    /// 76C74C 使用已经完成交接的武器状态，普通动作仍走公共安装、装备修正与命中重置。
    pub(in crate::jobs) fn select(
        &mut self,
        r: &mut CharacterRuntime,
        e: &ActionEntryRequest,
        m: &mut SkillModifierChain,
    ) -> Result<()> {
        if r.resources.motions.isCarryWeapon() {
            return Ok(());
        }
        match e.state {
            CharacterState::NormalAttack => {
                if e.arguments.get(1).is_some_and(|&skill| skill != -1) {
                    return Ok(());
                }
                let index = usize::try_from(*e.arguments.first().context("缺少普攻段号")?)?;
                ensure!(
                    index <= table(r, m, index as i32).combo.GetAttackCancelStartFrameSize(),
                    "蓝拳普攻段号无效"
                );
                let motion = 41 + index.saturating_sub(1);
                battle_aura(r, m, motion)?;
                r.resources.attack_motion = Some((
                    ActionMotion::NormalAttack,
                    motion,
                    Some(self.attacks[index]),
                ));
                self.stepped = false;
            }
            CharacterState::JumpAttack => {
                r.resources.attack_motion = Some((ActionMotion::JumpAttack, 0, Some(self.jump)));
            }
            _ => {}
        }
        Ok(())
    }

    /// 779084、779118 于公共入口递增计数后跳转第二拳，774D48…7753CC 再按当前攻击框挂接附层。
    pub(in crate::jobs) fn after_entry(
        &mut self,
        r: &mut CharacterRuntime,
        m: &SkillModifierChain,
        fx: &mut PlayerEffects,
    ) -> Result<bool> {
        if r.resources.motions.isCarryWeapon() {
            return Ok(false);
        }
        let res = &mut r.resources;
        match GetState(&r.action) {
            CharacterState::Jump => {
                r.action.jump_attack_limit = 2;
                Ok(false)
            }
            CharacterState::JumpAttack => {
                res.attack_motion = None;
                res.play("PR_JATK_02");
                if r.action.jump_attack_count > 1 {
                    res.motions.seek_frame(2, res.now_ms)?;
                }
                res.sound_at_frame(3, "PUNCH5");
                Ok(true)
            }
            CharacterState::NormalAttack
                if matches!(
                    res.attack_motion,
                    Some((ActionMotion::NormalAttack, 41..=44, _))
                ) =>
            {
                res.attack_motion = None;
                let i = r.action.getAttackIndex() as usize;
                match i {
                    0 | 1 => {
                        res.play("R_PR_ATK_01");
                        res.play("R_PUNCH12");
                    }
                    2 => {
                        res.play("R_PR_ATK_02");
                        res.play("PUNCH3");
                    }
                    3 => {
                        res.play("PR_3ATK");
                        res.play("DUPPER");
                    }
                    _ => {}
                }
                if unlocked(r, m, AURA, 0) {
                    let frame = i.saturating_sub(1);
                    let (_, clock) =
                        GetCurrentAnimation(&r.resources.motions).context("缺少蓝拳主体")?;
                    let boxes = &clock
                        .clip
                        .frames
                        .get(frame)
                        .context("缺少蓝拳攻击帧")?
                        .attack_boxes;
                    let x = boxes
                        .iter()
                        .map(|b| b[0] + b[3])
                        .max()
                        .context("缺少蓝拳攻击框")?;
                    let y = match i {
                        3 => -boxes.iter().map(|b| b[2] + b[5]).max().unwrap_or_default(),
                        4 => -boxes.iter().map(|b| b[2]).min().unwrap_or_default(),
                        _ => 0,
                    };
                    let layer = self.first + frame;
                    PlayerEffects::start(&mut fx.animations[layer..=layer], r, 1., 0, [x, y])?;
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    /// 761FBA…762094 第五拳到第 1 帧才读 +668。当帧输入由手柄、键盘、触摸共用。
    pub(in crate::jobs) fn advance(&mut self, r: &mut CharacterRuntime) -> Result<()> {
        if !self.stepped
            && IsMyControlObject(r)
            && !r.resources.motions.isCarryWeapon()
            && GetState(&r.action) == CharacterState::NormalAttack
            && r.action.getAttackIndex() == 4
            && crate::global::state::GetPauseType(&r.movement) != PauseKind::Full
            && r.resources
                .motions
                .motion_snapshot()
                .is_some_and(|v| GetCurrentFrameIndex(&v) >= 1)
        {
            let (speed, acceleration) = match r.resources.input_directions[0] {
                MovementDirection::Stopped => (500, -8000),
                dir if dir == GetDirection(&r.resources) => (900, -8000),
                _ => (0, 0),
            };
            basic::decelerate(r, 0, speed, acceleration)?;
            self.stepped = true;
        }
        Ok(())
    }

    /// 76B723 每次离开本段都撤下四份缓存，连续状态 8 也会先解除旧段再挂新段。
    pub(in crate::jobs) fn leave(&self, fx: &mut PlayerEffects) {
        for layer in &mut fx.animations[self.first..self.first + LAYERS.len()] {
            layer.attached = false;
        }
    }
}

#[cfg(test)]
mod tests;
