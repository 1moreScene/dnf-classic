//! 735300、740CF6、74F6C4。重复施法通过原 Casting 队列切换，接收端只推进本地动作和已收到的对象。
use crate::character::casting::args::{CAST, CASTING, FIXED, NORMAL, PREPARING};
use crate::jobs::constants::mage as skill_id;
use crate::global::animation::{GetCurrentFrameIndex, ProcAnimation, Rewind};
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetLevelData, GetSkill, GetSkillLevel};
use crate::global::state::AddSetStatePacketActiveObject;
use super::spells::Spells;
use crate::character::action_entry::ActionEntryEnvironment;
use crate::{
    character::{
        StateRequestQueue,
        actions::{CommonActionControl, CommonCommandMatches},
        casting::Casting,
        movement::MovementDirection,
        player_skill_environment::PlayerSkillEnvironment,
        repeat_input::RepeatInput,
        runtime::CharacterRuntime,
        runtime_resources::{ActionOutput, CharacterResources},
        skill_control::{PlayerSkillControl, PlayerSkillInput},
        state::{CastingPhase, CharacterState, PauseKind},
    },
    jobs::player::{EffectAnimation, PlayerEffects},
    passive_object::{EffectClip, MonsterWarning, ObjectWorld},
    skill::{SkillModifierChain, SkillSource},
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::{StationaryObjectPacket, WarningData, passive_network};
use dnf_pvf::Archive;
mod network;
#[cfg(test)]
#[path = "storm_test.rs"]
mod tests;

#[derive(Default)]
pub(in crate::jobs) struct Storm {
    thunder: Option<[usize; 3]>,
    warning: Option<MonsterWarning>,
    field: Option<usize>,
    active: Option<Channel>,
    repeat: RepeatInput,
}
struct Channel {
    skill: i32,
    started: i32,
    last: i32,
    enabled_at: Option<i32>,
    timeout: i32,
    count: i32,
    limit: i32,
    fraction: i32,
    field: Option<u32>,
}

/// 43F720 的整数结果在调用方截断。
fn between(a: i32, b: i32, elapsed: i32, duration: i32) -> i32 {
    GetUniformVelocity(a as f32, b as f32, elapsed, duration)
}

/// 68EEB0 先插值两列攻击百分比，扣去基准后调用与小技能相同的元素精通消费者。
fn parameters(
    r: &CharacterRuntime,
    skill: i32,
    fraction: i32,
    modifier: &mut SkillModifierChain,
) -> Result<(i32, Vec<u8>)> {
    let s = GetSkill(&r.skills, skill)
        .filter(|s| s.level > 0)
        .context("missing storm skill")?;
    let first = if skill == skill_id::THUNDER_STRIKE { 2 } else { 0 };
    let mut percent = GetAttackBonusRate(s, first, Some(modifier));
    if skill != skill_id::WALL_OF_ICE {
        percent = between(
            percent,
            GetAttackBonusRate(s, first + 1, Some(modifier)),
            fraction,
            1000,
        );
    }
    let bonus = SkillSource {
        skills: &r.skills,
        modifier,
    }
    .element_mastery(
        if skill == skill_id::THUNDER_STRIKE { 3 } else { 1 },
        skill,
        percent.wrapping_sub(100),
    );
    let mut data = Vec::new();
    let mut word = |value: i32| data.extend((value as u16).to_le_bytes());
    match skill {
        skill_id::THUNDER_STRIKE if fraction >= 1000 => {
            data.extend((GetLevelData(s, 4, s.level, Some(modifier)) as f32 * 0.1).to_le_bytes());
            data.extend((GetLevelData(s, 5, s.level, Some(modifier)) as u16).to_le_bytes());
            data.extend(GetLevelData(s, 6, s.level, Some(modifier)).to_le_bytes());
        }
        skill_id::THUNDER_STRIKE => {}
        skill_id::WALL_OF_ICE => {
            for i in 1..=4 {
                let n = GetIntData(s, i, Some(modifier));
                word(if i <= 2 { n / 2 } else { n });
            }
            for i in 1..=2 {
                data.extend(GetLevelData(s, i, s.level, Some(modifier)).to_le_bytes());
            }
            for i in 3..=4 {
                data.extend((GetLevelData(s, i, s.level, Some(modifier)) as u16).to_le_bytes());
            }
        }
        skill_id::ICE_FIELD => {
            word(GetIntData(s, 0, Some(modifier)));
            word(GetIntData(s, 6, Some(modifier)));
            word(between(
                GetLevelData(s, 2, s.level, Some(modifier)),
                GetLevelData(s, 3, s.level, Some(modifier)),
                fraction,
                1000,
            ));
            word(if fraction >= 1000 {
                GetLevelData(s, 4, s.level, Some(modifier))
            } else {
                0
            });
        }
        _ => anyhow::bail!("unknown storm skill"),
    }
    Ok((bonus, data))
}

/// 74F7C6 只在雷区层设置 4BA080(3)，主体、武器和雷击对象依旧各自只有一个实例。
fn layer(
    a: &Archive,
    r: &CharacterRuntime,
    effects: &mut PlayerEffects,
    path: &'static str,
    ground: bool,
) -> Result<usize> {
    let mut animation = EffectClip::load(a, path)?.start(r.resources.now_ms)?;
    if ground {
        animation.set_flip_type(3);
    }
    let slot = effects.animations.len();
    effects.animations.push(EffectAnimation {
        variation: None,
        ground,
        alpha: None,
        layer: i32::from(!ground),
        path: path.into(),
        animation,
        attached: false,
        offset: [0; 2],
        scale: 1.,
    });
    Ok(slot)
}

/// 每次原 +104 挂接都从当前时钟重新开始，解除不销毁共享模板。
fn show(effects: &mut PlayerEffects, slot: usize, now: i32) -> Result<()> {
    let layer = &mut effects.animations[slot];
    Rewind(&mut layer.animation, now)?;
    ProcAnimation(&mut layer.animation, now)?;
    layer.attached = true;
    Ok(())
}

impl Storm {
    /// 4F0D40 由多个技能共用准星，只有相应技能存在时才预读五个动作。
    pub fn load(
        &mut self,
        a: &Archive,
        r: &mut CharacterRuntime,
        effects: &mut PlayerEffects,
    ) -> Result<()> {
        if [skill_id::THUNDER_STRIKE, skill_id::FLAME_STRIKE, skill_id::ELEMENTAL_SHOWER]
            .iter()
            .any(|id| GetSkillLevel(&r.skills, *id) > 0)
        {
            r.load_target_cursor(a)?;
        }
        if self.thunder.is_none() && GetSkillLevel(&r.skills, skill_id::THUNDER_STRIKE) > 0 {
            self.thunder = Some([
                layer(
                    a,
                    r,
                    effects,
                    "character/mage/effect/animation/thunderstrikecast.ani",
                    false,
                )?,
                layer(
                    a,
                    r,
                    effects,
                    "character/mage/effect/animation/thunderstrikeblast.ani",
                    false,
                )?,
                layer(
                    a,
                    r,
                    effects,
                    "character/mage/effect/animation/thunderstrikearea.ani",
                    true,
                )?,
            ]);
            use crate::action::Number::Fixed;
            self.warning = Some(MonsterWarning::load(
                a,
                &[Fixed(0), Fixed(0), Fixed(0), Fixed(2)],
            )?);
        }
        if self.field.is_none() && GetSkillLevel(&r.skills, skill_id::ICE_FIELD) > 0 {
            self.field = Some(layer(
                a,
                r,
                effects,
                "character/mage/effect/animation/icefieldblast.ani",
                false,
            )?);
        }
        Ok(())
    }
    /// 7433EF..7434D2 只查已出手的技能，首次蓄力中断的冷却另由 743741 处理。
    pub fn active_skill(&self) -> Option<i32> {
        self.active.as_ref().map(|a| a.skill)
    }

    /// 7329FC..732B79。天雷跟随准星，极冰盛宴在第一击和最后一击分别向前平移及回到角色。
    pub(in crate::jobs) fn camera(&self, r: &CharacterRuntime) -> Option<[i32; 3]> {
        let c = self.active.as_ref()?;
        let cast = r
            .casting
            .filter(|v| v.skill == c.skill && GetState(&r.action) == CharacterState::Casting)?;
        let [x, y, z] = r.position();
        if c.skill == skill_id::THUNDER_STRIKE {
            let [cx, cy] = r.cursor_position()?;
            return Some([cx, cy, z]);
        }
        let age = r.resources.GetStateTimer();
        let offset = match (c.count, cast.phase) {
            (1, CastingPhase::Casting) => between(0, 350, age, cast.getThrowShootTime().min(200)),
            (n, CastingPhase::Casting) if n == c.limit => between(350, 0, age, cast.getThrowShootTime()),
            _ => 350,
        };
        Some([
            if GetDirection(&r.resources) == MovementDirection::Right {
                x + offset
            } else {
                x - offset
            },
            y,
            z,
        ])
    }

    /// 740D50..740E19、740F72..740FFB。公共攻击和技能再次匹配是独立的触发入口。
    pub fn process(
        &mut self,
        control: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        commands: CommonCommandMatches,
        res: &CharacterResources,
    ) -> Result<bool> {
        let Some(c) = &self.active else {
            return Ok(false);
        };
        if !control.controlling
            || control.pause_kind == PauseKind::Full
            || control.state != CharacterState::Casting
        {
            return Ok(false);
        }
        if commands.jump {
            AddSetStatePacketActiveObject(queue, CharacterState::Standing, vec![], 1, true);
            return Ok(true);
        }
        if c.skill == skill_id::THUNDER_STRIKE {
            if c.enabled_at.is_none()
                && c.count < c.limit
                && (commands.attack
                    || input.match_skill(skill_id::THUNDER_STRIKE)?.is_some()
                    || res.now_ms.wrapping_sub(c.last) > c.timeout)
            {
                AddSetStatePacketActiveObject(queue, CharacterState::Casting, vec![CASTING], 1, true);
            }
        } else if commands.attack || commands.skill || input.match_skill(skill_id::ICE_FIELD)?.is_some() {
            self.repeat.press(res.now_ms);
        }
        Ok(true)
    }

    /// 74F6C4..750574 以施法状态区分初次注册、重复准备与实际出手。复用预警或定点对象的网络入口。
    pub fn cast(
        &mut self,
        r: &mut CharacterRuntime,
        cast: Casting,
        fraction: i32,
        args: &[i32],
        modifier: &mut SkillModifierChain,
        effects: &mut PlayerEffects,
        world: &mut ObjectWorld,
        spells: &Spells,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        let pos = r.position();
        let id = cast.skill;
        let s = GetSkill(&r.skills, id).context("missing storm skill")?;
        if cast.phase == CastingPhase::Preparing {
            if id == skill_id::WALL_OF_ICE {
                r.resources.play("WZ_CHILLINGF");
            }
            if id == skill_id::THUNDER_STRIKE && args.get(6) == Some(&0) {
                let [a, b, _] = self.thunder.context("missing thunder motions")?;
                for i in [a, b] {
                    effects.animations[i].attached = false;
                }
                r.resources
                    .outputs
                    .push(ActionOutput::StatusLoop("THUNDERC_ELEC_LOOP".into(), 19));
            }
            if id == skill_id::ICE_FIELD
                && let Some(i) = self.field
            {
                effects.animations[i].attached = false;
            }
            return Ok(());
        }
        let t = spells
            .templates
            .get(&id)
            .context("storm object not loaded")?;
        match id {
            skill_id::WALL_OF_ICE => {
                if IsMyControlObject(r) {
                    let (bonus, data) = parameters(r, id, 0, modifier)?;
                    Spells::stationary(
                        t,
                        r,
                        world,
                        bonus,
                        pos,
                        right.into(),
                        &data,
                        modifier,
                        None,
                    )?;
                }
                if let Some(shake) = s.shake_screen(-1) {
                    world
                        .outputs
                        .push((0, pos, right, crate::action::Command::Shake(shake)));
                }
            }
            skill_id::THUNDER_STRIKE => {
                let [pre, blast, area] = self.thunder.context("missing thunder motions")?;
                if self.active.is_none() {
                    let offset = GetIntData(s, 3, Some(modifier));
                    let radius = GetIntData(s, 4, Some(modifier));
                    let sx = GetIntData(s, 5, Some(modifier));
                    let sy = GetIntData(s, 6, Some(modifier));
                    self.active = Some(Channel {
                        skill: id,
                        started: now,
                        last: now,
                        timeout: GetIntData(s, 8, Some(modifier)),
                        count: 0,
                        limit: GetLevelData(
                            s,
                            i32::from(fraction >= 1000),
                            s.level,
                            Some(modifier),
                        ),
                        fraction,
                        enabled_at: None,
                        field: None,
                    });
                    r.AddAimPointMark(
                        pos[0] + if right { offset } else { -offset },
                        pos[1],
                        sx,
                        sy,
                        radius,
                    )?;
                    effects.animations[area].scale = radius as f32 * (1. / 302.);
                    effects.animations[area].alpha = Some(0);
                    show(effects, area, now)?;
                    r.resources.play("THUNDERC_MCIRCLE");
                    r.resources.play("WZ_THUNDERC_01");
                } else {
                    let c = self.active.as_mut().unwrap();
                    ensure!(c.skill == id && c.count < c.limit, "invalid thunder stage");
                    c.count += 1;
                    c.last = now;
                    c.enabled_at = Some(now.wrapping_add(GetIntData(s, 2, Some(modifier))));
                    let speed = GetIntData(s, 7, Some(modifier));
                    let fraction = c.fraction;
                    effects.animations[pre].attached = false;
                    show(effects, blast, now)?;
                    r.set_target_cursor_enabled(false)?;
                    r.resources.stop_sound_group(19);
                    r.resources.play("SG_KNOCK");
                    r.resources.play("WZ_THUNDERC_02");
                    if IsMyControlObject(r) {
                        let (bonus, data) = parameters(r, id, fraction, modifier)?;
                        let apc = world.action_scene().iter().find(|a| {
                            a.kind == crate::action::Kind::Apc && a.network == r.network_identity
                        });
                        let [x, y] = r.aim_point(world.action_scene(), apc, [pos[0], pos[1]]);
                        self.warning
                            .as_ref()
                            .context("missing thunder warning")?
                            .install_directed(
                                world,
                                r.network_identity,
                                r.network_identity.map(crate::action::Key::Character),
                                [x, y],
                                [x, y, 0],
                                right,
                                t.definition.clone(),
                                None,
                                bonus,
                                data,
                                now,
                                None,
                                4,
                                speed,
                            )?;
                    }
                }
            }
            skill_id::ICE_FIELD => {
                show(
                    effects,
                    self.field.context("missing ice field motion")?,
                    now,
                )?;
                if let Some(c) = &mut self.active {
                    ensure!(
                        c.skill == id && c.count < c.limit,
                        "invalid ice field stage"
                    );
                    if !world.strike_ice_field(c.field, now)? {
                        c.count = c.limit - 1;
                    }
                    c.count += 1;
                    if let Some(shake) = s.shake_screen(-1) {
                        world
                            .outputs
                            .push((0, pos, right, crate::action::Command::Shake(shake)));
                    }
                    r.resources.play("WZ_ARCTICF_02");
                } else {
                    let mut field = None;
                    if IsMyControlObject(r) {
                        let (bonus, data) = parameters(r, id, fraction, modifier)?;
                        let distance = GetIntData(s, 4, Some(modifier));
                        let position = [
                            pos[0] + if right { distance } else { -distance },
                            pos[1],
                            pos[2],
                        ];
                        let before = world.instances.len();
                        Spells::stationary(
                            t,
                            r,
                            world,
                            bonus,
                            position,
                            right.into(),
                            &data,
                            modifier,
                            None,
                        )?;
                        field = world.instances.get(before).map(|o| o.id);
                    }
                    self.active = Some(Channel {
                        skill: id,
                        started: now,
                        last: now,
                        timeout: 0,
                        count: 1,
                        limit: GetIntData(s, 5, Some(modifier)),
                        fraction,
                        enabled_at: None,
                        field,
                    });
                    self.repeat.reset(now);
                }
            }
            _ => anyhow::bail!("unknown storm skill"),
        }
        Ok(())
    }

    /// 735300 替换普通施法的低优先级完成请求，连按倍率分别写入准备与出手，接收端不再抽样。
    pub fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
        effects: &mut PlayerEffects,
        world: &mut ObjectWorld,
        _spells: &Spells,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        if self.field.is_some() && self.active_skill() != Some(skill_id::ICE_FIELD) {
            world.end_ice_field(now)?;
        }
        let Some(c) = &mut self.active else {
            return Ok(());
        };
        let Some(cast) = r.casting.filter(|v| v.skill == c.skill) else {
            return Ok(());
        };
        let s = &r.skills.skills[&c.skill];
        let pending = r
            .queue
            .pending
            .as_ref()
            .filter(|p| p.priority == 0 && !p.sent);
        if c.skill == skill_id::THUNDER_STRIKE {
            let [pre, _, area] = self.thunder.context("missing thunder motions")?;
            let elapsed = now.wrapping_sub(c.started).max(0);
            effects.animations[area].alpha = Some(if elapsed <= 300 {
                between(0, 255, elapsed, 300)
            } else if c.count == c.limit {
                between(255, 0, now.wrapping_sub(c.last), cast.getThrowShootTime())
            } else {
                between(
                    255,
                    150,
                    crate::animation::triangle_phase((elapsed - 300) as u64, 300)? as i32,
                    300,
                )
            } as u8);
            if cast.phase == CastingPhase::Preparing
                && !effects.animations[pre].attached
                && r.resources
                    .motions
                    .motion_snapshot()
                    .is_some_and(|m| GetCurrentFrameIndex(&m) >= 1)
            {
                show(effects, pre, now)?;
            }
            if c.count < c.limit && pending.is_some_and(|p| p.state == CharacterState::Standing) {
                let release = GetIntData(s, 0, Some(modifier));
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::Casting,
                    vec![PREPARING, NORMAL, skill_id::THUNDER_STRIKE, -1, release, 3, FIXED, CAST],
                    0,
                    r.controlling,
                );
            }
            if c.enabled_at.is_some_and(|t| now.wrapping_sub(t) >= 0) {
                c.enabled_at = None;
                r.set_target_cursor_enabled(true)?;
            }
        } else if let Some(p) = pending {
            let speed = between(
                100,
                GetIntData(s, 8, Some(modifier)),
                self.repeat.integer(now, 1000.),
                GetIntData(s, 7, Some(modifier)) * 1000,
            );
            if p.state == CharacterState::Standing && c.count < c.limit {
                let a = GetIntData(s, 1, Some(modifier));
                let b = GetIntData(s, 2, Some(modifier));
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::Casting,
                    vec![PREPARING, NORMAL, skill_id::ICE_FIELD, a, b, 1, FIXED, FIXED, 1000, 1000, -1, 0, 0, speed],
                    0,
                    r.controlling,
                );
            } else if p.state == CharacterState::Casting && p.arguments == [CASTING] {
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::Casting,
                    vec![CASTING, 0, speed],
                    0,
                    r.controlling,
                );
            }
        }
        Ok(())
    }
    /// 7433EF 离开状态时只撤本技能的角色层，落雷预警、冰墙和独立冰柱继续由各自对象处理。
    pub fn clear(&mut self, r: &mut CharacterRuntime, effects: &mut PlayerEffects) {
        if let Some(c) = self.active.take()
            && c.skill == skill_id::THUNDER_STRIKE
        {
            r.RemoveAimPointMark();
            r.resources.stop_sound_group(19);
        }
        for i in self.thunder.into_iter().flatten().chain(self.field) {
            effects.animations[i].attached = false;
        }
    }
}
