//! 7179DA、717F13 按一次出手生成范围表。指令与引爆后创建攻击物件分属两次通知。
use crate::global::object::{GetDirection, IsMyControlObject, getJob};
use crate::global::skill::{GetCastTime, GetIntData, GetLevelData, GetSkill, GetSkillLevel};
use crate::global::state::AddSetStatePacketActiveObject;
use crate::{
    action::Kind,
    character::{
        StateRequestQueue,
        action_entry::ActionEntryRequest,
        casting::Casting,
        charge::{ChargeInput, ChargeTime, SkillHold},
        movement::MovementDirection,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        skill_control::{PlayerSkillControl, PlayerSkillInput},
        skill_use::SkillUseOptions,
        state::{CastingPhase, CharacterState, PauseKind},
    },
    jobs::player::PlayerCharacter,
    passive_object::{EffectClip, ObjectWorld},
    skill::{CNRDSkill, SkillModifierChain},
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::SkillTargetPacket;
use dnf_pvf::Archive;
use std::collections::BTreeSet;

/// 技能查询、施法接收和换图共用原机械指令顺序。
pub(in crate::jobs) const DETONATION: i32 = 50;
const ROBOTICS: i32 = 43;
pub(in crate::jobs) const SKILLS: [i32; 2] = [ROBOTICS, DETONATION];
const UNSET: [i32; 2] = [0xffff; 2];

/// 每个出手状态只能接收一次同施法者的目标列表。
pub(crate) struct Commands {
    input: ChargeInput,
    awaiting: Option<i32>,
    rings: [EffectClip; 3],
}

pub(crate) struct Detonation {
    pub list: SkillTargetPacket,
    pub point: [i32; 2],
    pub sparrows: i32,
    pub speed: i32,
}

/// 7232AF 和 723F04 共用普通施法的第一套动作，准备取 casting time，出手取 S0。
fn arguments(s: &CNRDSkill, env: &mut PlayerSkillEnvironment) -> [i32; 8] {
    Casting::arguments(s.index, GetCastTime(s, env), GetIntData(s, 0, Some(env)), 1)
}

impl Commands {
    /// 718063 依次构造三层区域提示。动画不参与命中。
    pub(in crate::jobs) fn load(a: &Archive) -> Result<Self> {
        let clip = |path| EffectClip::load(a, path);
        Ok(Self {
            input: Default::default(),
            awaiting: None,
            rings: [
                clip("character/gunner/effect/animation/robotsexplosion1.ani")?,
                clip("character/gunner/effect/animation/robotsexplosion2.ani")?,
                clip("character/gunner/effect/animation/robotsexplosion3.ani")?,
            ],
        })
    }
    /// 换房和离场使上一房间的待收指令失效。
    pub(in crate::jobs) fn reset(&mut self) {
        self.awaiting = None;
    }

    /// 在公共使用入口检查 MP 和冷却，触屏与指令发动保留原来的按键组。
    pub(in crate::jobs) fn process(
        &mut self,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        q: &mut StateRequestQueue,
    ) -> Result<bool> {
        for id in SKILLS {
            if GetSkillLevel(input.skills, id) <= 0 {
                continue;
            }
            let matched = if id == DETONATION {
                self.input.matched(input, id)?
            } else {
                input.match_skill(id)?.is_some()
            };
            if matched && input.use_skill(id, SkillUseOptions::STANDARD)? {
                return Ok(AddSetStatePacketActiveObject(
                    q,
                    CharacterState::Casting,
                    arguments(&input.skills.skills[&id], input.environment).to_vec(),
                    1,
                    true,
                ));
            }
        }
        Ok(false)
    }

    /// 700E80 只拦截准备完成这一次转换。首次按住创建准星，之后松开或达到 S4 自动出手。
    pub(in crate::jobs) fn aiming(
        &self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        held: &BTreeSet<i32>,
    ) -> Result<bool> {
        let Some(c) = r
            .casting
            .filter(|c| c.skill == DETONATION && c.phase == CastingPhase::Preparing)
        else {
            return Ok(false);
        };
        let elapsed = ChargeTime::elapsed(&r.resources);
        if !IsMyControlObject(r)
            || crate::global::state::GetPauseType(&r.movement) == PauseKind::Full
            || elapsed < c.getThrowChargeTime()
            || !self.input.isDownSkillLastKey(&env.bindings, held, &r.resources)
        {
            return Ok(false);
        }
        let s = &r.skills.skills[&DETONATION];
        if r.cursor_position().is_some() {
            return Ok(elapsed < GetIntData(s, 4, Some(env)));
        }
        let [sx, sy] = [2, 3].map(|i| {
            GetIntData(s, i, Some(env))
                .wrapping_mul(r.movement.animation_rate)
                / 1000
        });
        let [x, y, _] = r.position();
        r.AddAimPointMark(
            x + if GetDirection(&r.resources) == MovementDirection::Right {
                130
            } else {
                -130
            },
            y,
            sx,
            sy,
            0,
        )?;
        Ok(true)
    }

    /// 触屏持续按键预览使用相同的动作时钟和 S4，不推进状态。
    pub(in crate::jobs) fn hold(r: &CharacterRuntime, m: &mut SkillModifierChain) -> SkillHold {
        if !r
            .casting
            .is_some_and(|c| c.skill == DETONATION && c.phase == CastingPhase::Preparing)
        {
            return SkillHold::default();
        }
        SkillHold::active(
            ChargeTime::elapsed(&r.resources),
            GetIntData(&r.skills.skills[&DETONATION], 4, Some(m)),
        )
    }

    /// 7179DA 的 111h 收取友方角色，717FCF 的 211h 收取友方怪物，实际所有权在投递时再次验证。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        env: &mut PlayerSkillEnvironment,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        let id = match entry.arguments.as_slice() {
            [0, 0, skill, ..] => *skill,
            [1] => r.casting.context("missing command cast")?.skill,
            _ => anyhow::bail!("invalid command phase"),
        };
        let s = GetSkill(&r.skills, id)
            .filter(|s| s.level > 0 && !r.hp.dead)
            .context("unlearned command")?;
        ensure!(
            SKILLS.contains(&id)
                && (entry.arguments == [1] || entry.arguments == arguments(s, env)),
            "invalid command cast"
        );
        let point = if id == DETONATION {
            r.cursor_position().unwrap_or(UNSET)
        } else {
            UNSET
        };
        let cast = Casting::enter_with_rate(r, entry, 4, 1)?;
        if cast.phase == CastingPhase::Preparing {
            self.awaiting = None;
            if id == ROBOTICS {
                r.resources.play(if getJob(env) == 5 {
                    "FG_KAMO"
                } else {
                    "GN_LAUGH"
                });
            }
            return Ok(());
        }
        let s = &r.skills.skills[&id];
        let diameter = if id == ROBOTICS {
            GetIntData(s, 1, Some(env))
        } else {
            GetLevelData(s, 0, s.level, Some(env))
        };
        if id == DETONATION {
            r.RemoveAimPointMark();
            r.resources.play("BOMB_AREA");
            for clip in &self.rings {
                // 7180E2、7180F0 直接登记在地面，复制位置后不再随施法者移动或换动作。
                let mut ring = clip.CreateDrawOnlyObject(
                    r.resources.now_ms,
                    r.position(),
                    GetDirection(&r.resources) == MovementDirection::Right,
                )?;
                ring.ground = true;
                ring.scale = diameter as f32 * f32::from_bits(0x3af74e40);
                w.effects.push(ring);
            }
        }
        if !IsMyControlObject(r) {
            self.awaiting = Some(id);
            return Ok(());
        }
        let identity = r.network_identity.unwrap_or([0; 2]);
        let mut targets = w.collect_area(identity, r.position(), diameter / 2, true, |c, ally| {
            if ally && accepts(id, c.kind) {
                c.network
            } else {
                None
            }
        });
        if id == ROBOTICS && !targets.contains(&identity) {
            targets.push(identity);
        }
        apply(
            r,
            &mut env.modifier,
            SkillTargetPacket {
                identity,
                skill: id as u8,
                targets,
            },
            point,
        );
        Ok(())
    }
}

/// 类型掩码作用于场景对象的类型，不对网络号的低位作职业推断。
fn accepts(id: i32, kind: Kind) -> bool {
    matches!(
        (id, kind),
        (ROBOTICS, Kind::Character(_) | Kind::Apc) | (DETONATION, Kind::Monster(_))
    )
}

/// 收发两端按出手时的实际等级取值。只有控制端将本次目标表交给 1A 发送队列。
fn apply(
    r: &mut CharacterRuntime,
    m: &mut SkillModifierChain,
    list: SkillTargetPacket,
    point: [i32; 2],
) {
    let c = &mut r.common_skills;
    if i32::from(list.skill) == ROBOTICS {
        let s = &r.skills.skills[&ROBOTICS];
        let end = r
            .resources
            .now_ms
            .wrapping_add(GetLevelData(s, 0, s.level, Some(m)));
        for &id in &list.targets {
            if id == list.identity {
                c.camouflage_until = Some(end);
            } else {
                c.camouflage_targets.push((id, end));
            }
        }
        if r.controlling && r.network_identity.is_some() {
            c.area_packet = Some(list);
        }
    } else {
        let mut parameter = |id, col| {
            GetSkill(&r.skills, id)
                .filter(|s| s.level > 0)
                .map_or(0, |s| GetIntData(s, col, Some(m)))
        };
        let sparrows = parameter(83, 8);
        let speed = parameter(27, 0);
        r.resources.play(match (m.job == 5, point == UNSET) {
            (true, true) => "FG_ROBOTFIRE",
            (true, false) => "FG_AIMBOMB",
            (false, true) => "GN_FIRE",
            (false, false) => "GN_FALLDOWN",
        });
        if r.controlling && r.network_identity.is_some() {
            c.detonation_packet = Some((list.clone(), point));
        }
        c.detonation = Some(Detonation {
            list,
            point,
            sparrows,
            speed,
        });
    }
}

impl PlayerCharacter {
    /// 7085C3 和伪装共用范围接收。重放、混合哨兵、敌方目标和伪造身份均不消费本次出手。
    pub fn receive_robot_command(&mut self, p: SkillTargetPacket, point: Option<[i32; 2]>) -> bool {
        let Some(o) = &mut self.gunner_actions.ordnance else {
            return false;
        };
        o.mechanic.commands.receive(
            &mut self.runtime,
            &mut self.skill_environment,
            &self.objects,
            p,
            point,
        )
    }
}

impl Commands {
    /// 7085C3 拒绝坏表时保持原出手资格，完整验证后才消费一次。
    fn receive(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        w: &ObjectWorld,
        p: SkillTargetPacket,
        point: Option<[i32; 2]>,
    ) -> bool {
        let id = i32::from(p.skill);
        if IsMyControlObject(r)
            || r.hp.dead
            || !matches!(getJob(env), 2 | 5)
            || Some(p.identity) != r.network_identity
            || self.awaiting != Some(id)
            || (id == DETONATION) != point.is_some()
            || (id == ROBOTICS && !p.targets.contains(&p.identity))
            || point.is_some_and(|v| v != UNSET && v.contains(&0xffff))
            || GetSkillLevel(&r.skills, id) <= 0
        {
            return false;
        }
        let scene = w.action_scene();
        let owner = scene.iter().find(|c| c.network == Some(p.identity));
        let mut seen = BTreeSet::new();
        for &target in &p.targets {
            if !seen.insert(target) {
                return false;
            }
            if target == p.identity && id == ROBOTICS {
                continue;
            }
            if !scene.iter().any(|c| {
                c.network == Some(target)
                    && accepts(id, c.kind)
                    && c.alive
                    && owner.is_some_and(|a| a.team.is_some() && a.team == c.team)
            }) {
                return false;
            }
        }
        self.awaiting = None;
        apply(r, &mut env.modifier, p, point.unwrap_or(UNSET));
        true
    }
}
