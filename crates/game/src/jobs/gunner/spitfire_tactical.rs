//! 72501A、725192、7257A5 的弹药专家地面输入与定点技能物件。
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
use crate::jobs::player::PlayerEffects;
use niel::{NIEL, Sniping};

const FLASH: i32 = 76;
const MINE: u16 = 22242;

#[cfg(test)]
mod tests;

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
    data.extend((s.level_data(column, s.level, Some(m)) as f32 * 0.1).to_le_bytes());
    data.extend((s.level_data(column + 1, s.level, Some(m)) as u16).to_le_bytes());
    data.extend(s.level_data(column + 2, s.level, Some(m)).to_le_bytes());
}

pub(in crate::jobs) struct Tactical {
    pub(in crate::jobs) c4: c4::Remote,
    pub(in crate::jobs) niel: Sniping,
    mine: Arc<ObjectDefinition>,
    offset: i32,
    expected: Option<Creation>,
}
impl Tactical {
    /// CHR 投掷动作索引 3 由状态参数决定，未使用独立拼接的动作。
    pub(in crate::jobs) fn load(a: &Archive, r: &mut CharacterRuntime) -> Result<Self> {
        Casting::load_pair(a, r, 3)?;
        let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/gunner.sd")?)?;
        Ok(Self {
            c4: c4::Remote::load(a, r, &sd)?,
            niel: Sniping::load(a)?,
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
        if self.c4.process(input, queue)? {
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
            s.static_data(2, Some(m)),
            s.static_data(3, Some(m)),
            s.attack_percent(0, Some(m)) - 100,
            s.level_data(1, s.level, Some(m)) / 2,
        ] {
            data.extend((n as u16).to_le_bytes());
        }
        write_stun(&mut data, s, m, 2);
        let [x, y, z] = r.position();
        let right = r.resources.facing == Direction::Right;
        Creation::new(
            r,
            MINE,
            s.static_data(1, Some(m)),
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
        if entry.state.job::<super::GunnerState>() == Some(super::GunnerState::C4Remote) {
            self.c4.prepare(r, entry, &mut env.modifier, env.job == 5)?;
            return Ok(true);
        }
        if entry.state != CharacterState::Casting {
            return Ok(false);
        }
        let id = match entry.arguments.as_slice() {
            [0, 0, id, ..] => *id,
            [1] if r.casting.is_some_and(|c| c.item_style == 0) => r.casting.unwrap().skill,
            _ => return Ok(false),
        };
        if id == 77 {
            self.c4.cast(r, entry, &mut env.modifier, w)?;
            return Ok(true);
        }
        if id == NIEL {
            self.expected =
                self.niel
                    .enter(r, entry, &mut env.modifier, w, fx, env.job == 5, quality)?;
            return Ok(true);
        }
        if id != FLASH {
            return Ok(false);
        }
        let s = r
            .skills
            .skills
            .get(&id)
            .filter(|s| s.level > 0)
            .context("unlearned tactical skill")?;
        if entry.arguments.first() == Some(&0) {
            ensure!(
                entry.arguments
                    == [
                        0,
                        0,
                        id,
                        s.static_data(4, Some(&mut env.modifier)),
                        s.static_data(0, Some(&mut env.modifier)),
                        3,
                        2,
                        2
                    ],
                "invalid FlashMine cast"
            );
        }
        let cast = Casting::enter_with_rate(r, entry, 2, 3)?;
        if cast.phase == CastingPhase::Preparing {
            r.resources.play(if env.job == 5 {
                "FG_FLASHMINE"
            } else {
                "GN_FLASHMINE"
            });
        } else {
            let p = self.mine_packet(r, &mut env.modifier);
            if r.controlling {
                if w.permits_creation(p.head.owner.map(Key::Character), self.mine.index) {
                    w.spawn_skill_stationary(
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
        p: StationaryObjectPacket<N>,
        now: i32,
    ) -> Result<bool> {
        if r.controlling
            || p.owner.is_none()
            || p.owner != r.network_identity
            || !w.permits_creation(p.owner.map(Key::Character), p.index.into())
        {
            return Ok(false);
        }
        let head = StationaryObjectPacket {
            index: p.index,
            owner: p.owner,
            parameter: p.parameter,
            direction: p.direction,
            identity: p.identity,
            position: p.position,
            data: [],
        };
        if p.index == 22244 {
            return self.c4.receive(w, head, &p.data, now);
        }
        if matches!(p.index, 22245 | 22246) {
            return self
                .niel
                .receive(r, m, w, head, &p.data, now, &mut self.expected);
        }
        if p.index == 22243 {
            return w.receive_flash_explosion(head, &p.data, now);
        }
        if self
            .expected
            .as_ref()
            .is_none_or(|e| !e.accepts(&head, &p.data))
        {
            return Ok(false);
        }
        w.spawn_skill_stationary(self.mine.clone(), head, p.data.to_vec(), now, false)?;
        self.expected = None;
        Ok(true)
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
            .is_some_and(|c| c.skill == NIEL && c.item_style == 0)
        {
            return self.niel.leave(r, fx, w);
        }
        Ok(None)
    }
}
