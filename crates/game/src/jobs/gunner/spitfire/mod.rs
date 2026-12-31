//! 72501A、725192、7257A5 的弹药专家地面输入与定点技能物件。
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetLevelData, GetSkill};
use crate::{
    action::Key,
    character::{
        StateRequestQueue,
        action_entry::ActionEntryRequest,
        actions::CommonActionControl,
        casting::Casting,
        movement::MovementDirection as Direction,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        skill_control::{PlayerSkillControl, PlayerSkillInput, PlayerSkillValues},
        state::{CastingPhase, CharacterState, PauseKind},
    },
    jobs::basic,
    passive_object::{ObjectDefinition, ObjectWorld},
    skill::{CNRDSkill, SkillModifierChain},
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::{ObjectDirection, StationaryObjectPacket};
use dnf_pvf::Archive;
use std::sync::Arc;

mod c4;
mod niel;
use crate::character::{charge::SkillHold, skill_use::SkillShortcut, state::CastingStyle};
use crate::jobs::player::{PlayerCharacter, PlayerEffects};
pub(in crate::jobs) use c4::C4;
pub(in crate::jobs) use c4::Presentation;
use dnf_protocol::peer::{SkillEffectPacket, SpitfireObject};
pub(in crate::jobs) use niel::NIEL;
use niel::Sniping;

pub(in crate::jobs) const FLASH: i32 = 76;
const MINE: u16 = SpitfireObject::FlashMine as u16;

#[cfg(test)]
#[path = "tactical_test.rs"]
mod spitfire_tactical_test;

struct Creation {
    head: StationaryObjectPacket<0>,
    data: Vec<u8>,
}
impl Creation {
    /// 4FA3A0 角色为根创建者，附加数据不含长度字段。
    fn new(
        r: &CharacterRuntime,
        index: u16,
        parameter: i32,
        point: [i32; 3],
        direction: ObjectDirection,
        data: Vec<u8>,
    ) -> Self {
        Self {
            head: StationaryObjectPacket {
                owner: r.network_identity,
                identity: [u16::MAX, 0],
                index,
                parameter,
                position: point.map(|n| n as i16),
                direction,
                data: [],
            },
            data,
        }
    }

    /// 94500B 沿用已通过标准检查的网络身份，不信任来源的伤害和控制数据。
    fn accepts(&self, p: &StationaryObjectPacket<0>, bytes: &[u8]) -> bool {
        p.matches_creation(&self.head) && self.data == bytes
    }
}

/// 718371、6FFB62 以单精度百分数、异常等级 WORD、毫秒 DWORD 写入眩晕参数。
pub(super) fn write_stun(
    data: &mut Vec<u8>,
    s: &CNRDSkill,
    m: &mut SkillModifierChain,
    column: i32,
) {
    data.extend((GetLevelData(s, column, s.level, Some(m)) as f32 * 0.1).to_le_bytes());
    data.extend((GetLevelData(s, column + 1, s.level, Some(m)) as u16).to_le_bytes());
    data.extend(GetLevelData(s, column + 2, s.level, Some(m)).to_le_bytes());
}

pub(in crate::jobs) struct Tactical {
    c4: c4::Remote,
    niel: Sniping,
    female: bool,
    mine: Arc<ObjectDefinition>,
    offset: i32,
    expected: Option<Creation>,
}
impl Tactical {
    /// CHR 投掷动作索引 3 由状态参数决定，未使用独立拼接的动作。
    pub(in crate::jobs) fn load(
        a: &Archive,
        r: &mut CharacterRuntime,
        female: bool,
    ) -> Result<Self> {
        Casting::load_pair(a, r, 3)?;
        let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/gunner.sd")?)?;
        Ok(Self {
            c4: c4::Remote::load(
                a,
                r,
                &sd,
                if female {
                    crate::jobs::at_gunner::at_spitfire::c4::PRESENTATION
                } else {
                    c4::MALE
                },
            )?,
            niel: Sniping::load(a)?,
            female,
            mine: Arc::new(ObjectDefinition::load(a, MINE.into())?),
            offset: sd.int("fm x offset")?,
            expected: None,
        })
    }

    /// 72501A 只在地面查询一次，通用技能入口处理资源及冷却。
    pub(in crate::jobs) fn process(
        &mut self,
        c: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        keys: crate::character::actions::CommonCommandMatches,
    ) -> Result<bool> {
        if c.controlling
            && c.pause_kind != PauseKind::Full
            && c.state == CharacterState::Casting
            && self.niel.scope.is_some()
        {
            self.niel.fire = keys.attack || keys.skill || input.match_skill(NIEL)?.is_some();
            return Ok(self.niel.fire);
        }
        if !c.controlling
            || c.pause_kind == PauseKind::Full
            || !matches!(c.state, CharacterState::Standing | CharacterState::Running)
        {
            return Ok(false);
        }
        if input.match_skill(FLASH)?.is_some() {
            let args = [
                0,
                0,
                FLASH,
                input.static_skill_data(FLASH, 4)?,
                input.static_skill_data(FLASH, 0)?,
                3,
                2,
                2,
            ];
            return basic::request_matched_skill(
                input,
                queue,
                FLASH,
                CharacterState::Casting,
                &args,
            );
        }
        if self.c4.checkExecutableSkill_C4Remote(input, queue)? {
            return Ok(true);
        }
        if input.match_skill(NIEL)?.is_some() {
            let args = [0, 0, NIEL, input.static_skill_data(NIEL, 8)?, -1, 3, 3, 3];
            return basic::request_matched_skill(
                input,
                queue,
                NIEL,
                CharacterState::Casting,
                &args,
            );
        }
        Ok(false)
    }

    /// 7182E3…71844A 在出手阶段才取实际等级、装备修正和方向，直径整除二后发给物件。
    fn mine_packet(&self, r: &CharacterRuntime, m: &mut SkillModifierChain) -> Creation {
        let s = &r.skills.skills[&FLASH];
        let mut data = Vec::with_capacity(18);
        for n in [
            GetIntData(s, 2, Some(m)),
            GetIntData(s, 3, Some(m)),
            GetAttackBonusRate(s, 0, Some(m)) - 100,
            GetLevelData(s, 1, s.level, Some(m)) / 2,
        ] {
            data.extend((n as u16).to_le_bytes());
        }
        write_stun(&mut data, s, m, 2);
        let [x, y, z] = r.position();
        let right = GetDirection(&r.resources) == Direction::Right;
        Creation::new(
            r,
            MINE,
            GetIntData(s, 1, Some(m)),
            [x + if right { self.offset } else { -self.offset }, y, z],
            right.into(),
            data,
        )
    }

    /// 首段绑定技能号，第二段只允许已准备的这一次施法。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        env: &mut PlayerSkillEnvironment,
        w: &mut ObjectWorld,
        fx: &mut PlayerEffects,
        quality: usize,
    ) -> Result<bool> {
        if c4::Remote::handles(entry.state) {
            self.c4.onSetState_C4Remote(r, entry, &mut env.modifier)?;
            return Ok(true);
        }
        if entry.state != CharacterState::Casting {
            return Ok(false);
        }
        let id = match entry.arguments.as_slice() {
            [phase, style, id, ..]
                if CastingPhase::from_native(*phase) == CastingPhase::Preparing
                    && CastingStyle::from_native(*style) == CastingStyle::Normal =>
            {
                *id
            }
            [phase]
                if CastingPhase::from_native(*phase) == CastingPhase::Casting
                    && r.casting
                        .is_some_and(|c| c.item_style == CastingStyle::Normal.native_code()) =>
            {
                r.casting.unwrap().skill
            }
            _ => return Ok(false),
        };
        if id == C4 {
            self.c4.cast(r, entry, &mut env.modifier, w)?;
            return Ok(true);
        }
        if id == NIEL {
            self.expected =
                self.niel
                    .enter(r, entry, &mut env.modifier, w, fx, self.female, quality)?;
            return Ok(true);
        }
        if id != FLASH {
            return Ok(false);
        }
        let s = GetSkill(&r.skills, id)
            .filter(|s| s.level > 0)
            .context("unlearned tactical skill")?;
        if entry.arguments.first() == Some(&CastingPhase::Preparing.native_code()) {
            ensure!(
                entry.arguments
                    == [
                        0,
                        0,
                        id,
                        crate::global::skill::GetIntData(s, 4, Some(&mut env.modifier)),
                        crate::global::skill::GetIntData(s, 0, Some(&mut env.modifier)),
                        3,
                        2,
                        2
                    ],
                "invalid FlashMine cast"
            );
        }
        let cast = Casting::enter_with_rate(r, entry, 2, 3)?;
        if cast.phase == CastingPhase::Preparing {
            r.resources.play(if self.female {
                "FG_FLASHMINE"
            } else {
                "GN_FLASHMINE"
            });
        } else {
            let p = self.mine_packet(r, &mut env.modifier);
            if IsMyControlObject(r) {
                if w.permits_creation(p.head.owner.map(Key::Character), self.mine.index) {
                    crate::global::projectile::SendCreatePassiveObjectPacketPos(w,
                        self.mine.clone(),
                        p.head,
                        p.data,
                        r.resources.now_ms,
                        true,
                    )?;
                }
            } else {
                self.expected = Some(p);
            }
        }
        Ok(true)
    }

    /// 接收席按对应出手阶段或地雷的引爆状态授权一次创建，技能输入不会在观察端再次执行。
    pub(in crate::jobs) fn receive<const N: usize>(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        p: &StationaryObjectPacket<N>,
        now: i32,
    ) -> Result<Option<bool>> {
        let Some(kind) = SpitfireObject::from_native(p.index) else {
            return Ok(None);
        };
        if IsMyControlObject(r)
            || p.owner.is_none()
            || p.owner != r.network_identity
            || !w.permits_creation(p.owner.map(Key::Character), p.index.into())
        {
            return Ok(Some(false));
        }
        let head = p.header();
        let accepted = match kind {
            SpitfireObject::C4Remote => self.c4.receive(w, head, &p.data, now)?,
            SpitfireObject::NielScope | SpitfireObject::NielHit => {
                self.niel
                    .receive(r, m, w, head, &p.data, now, &mut self.expected)?
            }
            SpitfireObject::FlashExplosion => w.receive_flash_explosion(head, &p.data, now)?,
            SpitfireObject::FlashMine => {
                if self
                    .expected
                    .as_ref()
                    .is_none_or(|e| !e.accepts(&head, &p.data))
                {
                    return Ok(Some(false));
                }
                crate::global::projectile::SendCreatePassiveObjectPacketPos(w, self.mine.clone(), head, p.data.to_vec(), now, false)?;
                self.expected = None;
                true
            }
        };
        Ok(Some(accepted))
    }

    /// 中断或离场只撤回尚未交付的创建资格，已登记的 22242 按物件自身时钟运行。
    pub(in crate::jobs) fn leave(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<Option<[i32; 3]>> {
        self.expected = None;
        if r.casting
            .is_some_and(|c| c.skill == NIEL && c.item_style == CastingStyle::Normal.native_code())
        {
            return self.niel.leave(r, fx, w);
        }
        Ok(None)
    }
}

impl Tactical {
    /// 7251B0 装配后的快捷栏复用实际免消耗选项；狙击只检查开火间隔。
    pub(in crate::jobs) fn shortcut(
        &self,
        id: i32,
        now: i32,
        w: &ObjectWorld,
    ) -> Option<SkillShortcut> {
        match id {
            C4 => self.c4.cost_override().map(SkillShortcut::Use),
            NIEL if self.niel.scope.is_some() => Some(
                if w.instances
                    .iter()
                    .any(|o| !o.dead && Some(o.id) == self.niel.scope && o.scope_ready(now))
                {
                    SkillShortcut::InputOnly
                } else {
                    SkillShortcut::Disabled
                },
            ),
            _ => None,
        }
    }
    /// 投掷动作和长按提示共用公共角色计时器。
    pub(in crate::jobs) fn hold(
        &self,
        id: i32,
        r: &CharacterRuntime,
        w: &ObjectWorld,
    ) -> Option<SkillHold> {
        (id == C4).then(|| self.c4.hold(r, w))
    }
    /// 瞄准冷却完成后在输入采样前恢复开火许可。
    pub(in crate::jobs) fn prepare_input(
        &self,
        r: &mut CharacterRuntime,
        w: &ObjectWorld,
    ) -> Result<()> {
        self.niel.allow_fire(r, w)
    }
    /// 先推进装配与长按，再推进瞄准。保持手雷和狙击原有优先级。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        w: &mut ObjectWorld,
        fx: &mut PlayerEffects,
        held: &std::collections::BTreeSet<i32>,
        map: Option<&crate::world::CNRDMap>,
        elapsed: i32,
        quality: usize,
    ) -> Result<()> {
        self.c4.onProc_C4Remote(r, env, w, fx, held)?;
        self.niel
            .advance(r, &mut env.modifier, w, fx, map, elapsed, quality)
    }
    /// 退出投掷与施法的时点早于原有狙击收枪逻辑。
    pub(in crate::jobs) fn transition(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        w: &mut ObjectWorld,
        fx: &mut PlayerEffects,
        next: CharacterState,
    ) -> Result<()> {
        self.c4.onEndState_C4Remote(r, env, w, fx, next)
    }
    /// 只请求公共层终止不能跨房的动作，不重启施法者附加的时钟。
    pub(in crate::jobs) fn clear_room(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        w: &mut ObjectWorld,
    ) -> Result<bool> {
        self.c4.onEndMap_C4Remote(r, env, w)?;
        Ok(c4::Remote::handles(GetState(&r.action)))
    }
    /// 返回仍由职业控制的镜头中心。
    pub(in crate::jobs) fn focus(&self) -> Option<[i32; 3]> {
        self.niel.focus
    }
}
impl super::Gunner {
    /// 仅完整角色装配战术技能，预览用枪械资源不持有技能状态。
    pub(in crate::jobs) fn tactical_mut(&mut self) -> Option<&mut Tactical> {
        self.tactical.as_deref_mut()
    }
    /// 快捷栏和瞄准查询只借用职业的当前状态。
    pub(in crate::jobs) fn tactical(&self) -> Option<&Tactical> {
        self.tactical.as_deref()
    }
}
impl PlayerCharacter {
    /// 维持手雷、弹药技能和 G 系余量的原顺序。
    pub(in crate::jobs) fn tactical_gauge(&self) -> Option<crate::jobs::common::CountedGauge> {
        self.gunner
            .as_ref()?
            .tactical()?
            .c4
            .gauge(&self.runtime, || self.grenade_gauge().count() as i32)
    }
    /// 角色和怪物共用攻击方接触点。受体身份与目标类别由命中现场提供。
    pub(crate) fn gunner_body_contact(
        &mut self,
        target: impl FnOnce() -> Option<crate::combat::target_kind::BodyTarget>,
        bounds: crate::collision::CollisionBox,
        stuck: bool,
    ) -> Result<()> {
        let Some(t) = self.gunner.as_mut().and_then(super::Gunner::tactical_mut) else {
            return Ok(());
        };
        t.c4.onAttack_C4Remote(
            &mut self.runtime,
            &mut self.skill_environment.modifier,
            &mut self.objects,
            target,
            bounds,
            stuck,
        )
    }
    /// 在公共提交点取出原空载荷，网络层统一编码并维持发送次序。
    pub(crate) fn take_tactical_effect(&mut self) -> Option<SkillEffectPacket<0>> {
        self.gunner.as_mut()?.tactical_mut()?.c4.take_notification()
    }
    /// 945CFC 完成席位和身份路由后，由职业判定该技能号与阶段是否有效。
    pub fn receive_c4_effect(&mut self, p: SkillEffectPacket<0>) -> Result<bool> {
        let Some(t) = self.gunner.as_mut().and_then(super::Gunner::tactical_mut) else {
            return Ok(false);
        };
        t.c4.onChangeSkillEffect_C4Remote(&mut self.runtime, &mut self.effects, p)
    }
}
