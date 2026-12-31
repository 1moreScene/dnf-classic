//! 795A65、788610。波动剑在职业状态内先施法，再切到挥剑帧。
use crate::jobs::constants::swordman as skill_id;
use crate::jobs::constants::swordman::NORMAL_WAVE;
use crate::jobs::constants::swordman::ICE_WAVE;

use crate::global::effects::StartDrawCastGauge;
use crate::character::movement_control::RateSource;
use crate::global::attack::SetCurrentAttackPower;
use crate::global::object::GetDirection;
use crate::global::skill::{GetCastTime, GetLevelData};
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;
use crate::character::casting::Casting;

#[derive(Default)]
pub(super) struct Wave {
    skill: i32,
    scale: f32,
    begin: i32,
    end: i32,
    swung: bool,
    emitted: bool,
}

impl Techniques {
    /// 795B36 减去主体 1 至 3 帧的时长。冰刃用静态列 1，另外两种用列 0 计算收招。
    pub(super) fn enter_wave(
        &mut self,
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
        kind: SwordmanWeapon,
        request: &StateRequest,
    ) -> Result<()> {
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        let &[skill @ (NORMAL_WAVE | ICE_WAVE | skill_id::FIRE_WAVE)] = request.arguments.as_slice() else {
            anyhow::bail!("invalid wave");
        };
        ensure!(
            self.loaded.contains(&skill) && v.rank(skill) > 0,
            "missing wave"
        );
        let ms = GetCastTime(&v.skills.skills[&skill], v.modifier);
        let movement = (skill == skill_id::NORMAL_WAVE).then(|| (v.fixed(skill_id::NORMAL_WAVE, 1), v.fixed(skill_id::NORMAL_WAVE, 2)));
        let after = v.fixed(skill, i32::from(skill == skill_id::ICE_WAVE));
        let scale = match (skill, kind) {
            (skill_id::FIRE_WAVE, ShortSword) => 0.8,
            (skill_id::FIRE_WAVE, GreatSword) => 1.,
            (skill_id::FIRE_WAVE, _) => 0.9,
            _ => 1.,
        };
        basic::begin_extra(r, 9, None)?;
        r.action.current_attack_skill = skill;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        r.movement
            .SetStaticSpeedInfo([RateSource::Fixed as i32, RateSource::Cast as i32], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        basic::directions(r, [Direction::Stopped; 2])?;
        let m = r.resources.current_motion().context("missing wave body")?.1;
        let tail: i32 = m.clip.frames[1..4].iter().map(|f| f.delay_ms).sum();
        let begin = (ms - tail) * 1000 / r.movement.animation_rate;
        if let Some((speed, acceleration)) = movement {
            basic::decelerate(r, 0, speed, acceleration)?;
            r.movement
                .SetStaticSpeedInfo([RateSource::Attack as i32; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
            basic::directions(r, [GetDirection(&r.resources), Direction::Stopped])?;
        }
        self.wave = Wave {
            skill,
            scale,
            begin,
            end: ms * 1000 / r.movement.animation_rate + after,
            ..Default::default()
        };
        r.resources.play(match skill {
            ICE_WAVE => "SM_ICEWAVE",
            skill_id::FIRE_WAVE => "SM_FIREWAVE",
            _ => "HADOUKEN",
        });
        basic::finish_motion(
            r,
            ActionEntryRequest::from(request),
        )?;
        StartDrawCastGauge(r, ms, true);
        Ok(())
    }
    /// 788650 的剑气层偏移和 788698 的发射帧分别取值。远端只等候 15。
    pub(super) fn wave_step(
        &mut self,
        c: &CommonActionControl,
        res: &mut CharacterResources,
        fx: &mut PlayerEffects,
        queue: &mut StateRequestQueue,
    ) -> Result<bool> {
        let elapsed = res.GetStateTimer();
        let (layer, offset, frame, index) = match self.wave.skill {
            ICE_WAVE => ("icewave", 59, 4, 20002),
            skill_id::FIRE_WAVE => ("firewavebig-sword-effect", 59, 4, 20024),
            _ => ("normalwaveslash", 0, 3, 20001),
        };
        if !self.wave.swung && c.animation_frame == 0 && elapsed >= self.wave.begin {
            res.motions.seek_frame(1, res.now_ms)?;
            self.attach(res, fx, layer, 1, [offset, 0])?;
            fx.animations[self.layers[layer]].scale = self.wave.scale;
            self.wave.swung = true;
        }
        if c.controlling && c.pause_kind != PauseKind::Full {
            if c.animation_frame >= frame && !self.wave.emitted {
                self.pending = Some(index);
                self.wave.emitted = true;
            }
            if elapsed >= self.wave.end {
                AddSetStatePacketActiveObject(queue, Action::Standing, vec![], 0, true);
            }
        }
        Ok(true)
    }
    /// 5F2160 地裂读对象等级，645740 冰刃把序号和等级分开，640140、640260 按施法者读取固定伤害。
    pub(super) fn install_wave(
        objects: &mut ObjectWorld,
        id: u32,
        v: &mut Values<'_>,
    ) -> Result<()> {
        let o = objects
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing wave")?;
        let rank = o.level;
        let atk = o.attack.as_mut().context("missing wave attack")?;
        match o.definition.index {
            20002..=20007 => {
                // 6459EA 将低字保存到 +880，后继冰柱仍按发射时的技能等级安装。
                let skill = &v.skills.skills[&ICE_WAVE];
                let level = rank & 0xffff;
                SetCurrentAttackPower(
                    atk,
                    skill.damage_data(3, level, true, Some(v.modifier)) as f32,
                );
                v.install_freeze(atk, 21, level, 4)?;
                let mut column = |n| GetLevelData(skill, n, level, Some(v.modifier));
                return o.install_pillar(column(0), column(1), v.fixed(skill_id::ICE_WAVE, 0));
            }
            20024 | 20025 => {
                SetCurrentAttackPower(
                    atk,
                    v.damage(skill_id::FIRE_WAVE, i32::from(o.definition.index == 20025)) as f32,
                );
                return Ok(());
            }
            _ => {}
        }
        let s = &v.skills.skills[&NORMAL_WAVE];
        let scale = GetLevelData(s, 1, rank, None) as f32 * 0.01;
        let percent = s.damage_data(2, rank, false, None);
        let fixed = s.damage_data(0, rank, true, None);
        basic::set_skill_damage(atk, percent, fixed)?;
        o.scale_motion(scale)
    }
    /// FE8970 的三个技能共用 CHR 动作和施法条，只载入各自的剑气及关联对象。
    pub(super) fn load_wave(
        &mut self,
        a: &Archive,
        r: &mut CharacterRuntime,
        id: i32,
        names: &mut Vec<String>,
    ) -> Result<()> {
        let (layer, objects) = match id {
            skill_id::ICE_WAVE => ("icewave", 20002..=20007),
            skill_id::FIRE_WAVE => ("firewavebig-sword-effect", 20024..=20025),
            _ => ("normalwaveslash", 20001..=20001),
        };
        names.push(layer.into());
        for index in objects {
            self.objects
                .insert(index, ObjectDefinition::load(a, index.into())?.into());
        }
        Casting::load_gauge(a, r)
    }
}
