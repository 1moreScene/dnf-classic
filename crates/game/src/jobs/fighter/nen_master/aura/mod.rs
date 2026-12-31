//! 6E9489、6E9676 的施法与 6F9D5F 的变身。环绕与念气罩由原 15h 对象持有自己的期限。
use crate::global::attack::SetCurrentAttackBonusRate;
use crate::global::object::{GetDirection, GetPassiveObject, GetState, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetLevelData, GetSkill, GetSkillLevel};
use crate::{
    action::Key,
    attack::AttackActiveStatus,
    character::{
        action_entry::{ActionEntryEnvironment, ActionEntryRequest, ActionMotion},
        active_status::ActiveStatus,
        casting::Casting,
        motion_player::AttackSelection,
        movement::MovementDirection,
        runtime::CharacterRuntime,
        state::{CastingPhase, CharacterState},
    },
    jobs::{
        basic::ActionTable,
        player::{EffectAnimation, PlayerEffects},
    },
    passive_object::{ObjectDefinition, ObjectSpawn, ObjectWorld, StationaryCreation, moving},
    skill::SkillModifierChain,
};
use anyhow::{Context, Result};
use dnf_protocol::peer::{ParticleMovement, PassiveObjectPacket, StationaryObjectPacket};
use dnf_pvf::{Archive, particle::ParticleDocument};
use std::sync::Arc;
#[cfg(test)]
#[path = "aura_test.rs"]
mod tests;

pub(in crate::jobs) const WHITE_TIGER: i32 = 79;
const SPIRAL: i32 = 40;
const GUARD: i32 = 42;
pub(in crate::jobs) const SPIRAL_NEN: u16 = 21007;
pub(in crate::jobs) const NEN_GUARD: u16 = 21010;
const TIGER_LAYERS: [&str; 7] = [
    "character/fighter/effect/animation/nenmonster/whitetiger/rn1.ani",
    "character/fighter/effect/animation/nenmonster/whitetiger/rn2.ani",
    "character/fighter/effect/animation/nenmonster/whitetiger/rn3.ani",
    "character/fighter/effect/animation/nenmonster/whitetiger/rn4.ani",
    "character/fighter/effect/animation/nenmonster/whitetiger/rn5.ani",
    "character/fighter/effect/animation/nenmonster/whitetiger/rn_dash.ani",
    "character/fighter/effect/animation/nenmonster/whitetiger/rn_jump.ani",
];

pub(in crate::jobs) struct NenAura {
    spiral: Arc<ObjectDefinition>,
    guard: Arc<ObjectDefinition>,
    motion: Arc<ParticleDocument>,
    attacks: [u32; 7],
    first: usize,
    count: i32,
    right: bool,
    pending: Option<i32>,
    quality: usize,
}

/// 6E60D2 与 64EDD7 使用不同等级列，均在百分比交给 ATK/创建器之前计算。
pub(crate) fn spiral_bonus(
    world: &ObjectWorld,
    r: &CharacterRuntime,
    m: &mut SkillModifierChain,
    id: i32,
    value: i32,
) -> i32 {
    let column = match id {
        11 => 4,
        16 => 5,
        _ => return value,
    };
    let Some(skill) = GetSkill(&r.skills, SPIRAL).filter(|s| s.level > 0) else {
        return value;
    };
    let n = GetPassiveObject(world, SPIRAL_NEN.into(), r.network_identity).count() as i32;
    if n == 0 {
        return value;
    }
    let gain = GetLevelData(skill, column, skill.level, Some(m)).wrapping_mul(n);
    if id == 11 {
        value.wrapping_add(gain.wrapping_mul(value) / 100)
    } else {
        value.wrapping_mul(gain.wrapping_add(100)) / 100
    }
}

/// 6E2C7A…6E2CB9 仅在当前普攻、跳攻、冲刺攻击完成后撤销已失效的变身。
pub(crate) fn white_tiger(r: &CharacterRuntime) -> bool {
    r.common_skills.active(WHITE_TIGER)
        || (matches!(
            GetState(&r.action),
            CharacterState::NormalAttack | CharacterState::DashAttack | CharacterState::JumpAttack
        ) && r.resources.current_motion().is_some_and(|(body, _)| {
            body.action == ActionMotion::Extra && (47..=53).contains(&body.index)
        }))
}

/// 6D9E10、6DA280 的连段上限及 DCEE44 的四个开放帧，末击无下一段。
pub(in crate::jobs) fn normal_attack(r: &CharacterRuntime) -> ActionTable {
    let mut table = super::TABLE;
    if white_tiger(r) {
        table.combo = crate::jobs::basic::AttackCancelFrames(&[1, 1, 4, 3]);
    }
    table
}

impl NenAura {
    /// 6DA180、6DA220 分别查原 CHR 的额外攻击和额外主体槽。七份附层来自 6F9DE4、6F9E96、6F9EEA。
    pub(in crate::jobs) fn load(
        pvf: &Archive,
        r: &mut CharacterRuntime,
        fx: &mut Vec<EffectAnimation>,
        first: usize,
    ) -> Result<Self> {
        let mut attacks = [0; 7];
        for (i, slot) in attacks.iter_mut().enumerate() {
            r.resources
                .motions
                .load_extra(pvf, 47 + i, r.resources.now_ms)?;
            *slot = r
                .resources
                .load_attack(pvf, AttackSelection::Extra(38 + i))?
                .context("missing WhiteTiger ATK")?;
        }
        Ok(Self {
            spiral: ObjectDefinition::load(pvf, SPIRAL_NEN.into())?.into(),
            guard: ObjectDefinition::load(pvf, NEN_GUARD.into())?.into(),
            motion: moving::load_motion(pvf, "character/fighter/particle/spiralnen.ptl")?,
            attacks,
            first: super::strikes::layers(pvf, fx, &TIGER_LAYERS, r.resources.now_ms, first)?,
            count: 0,
            right: true,
            pending: None,
            quality: 0,
        })
    }

    /// 6E96BB 施放前检查在场数量，满额时不消耗任何资源。
    pub(super) fn full(&self, limit: i32) -> bool {
        self.count >= limit
    }

    /// 准备阶段校验完整向量，出手只沿用已经安装的原状态。
    pub(in crate::jobs) fn handles(
        &self,
        r: &CharacterRuntime,
        entry: &ActionEntryRequest,
    ) -> bool {
        matches!(
            entry.arguments.as_slice(),
            [0, 0, SPIRAL | GUARD, _, _, 2, 4, 4]
        ) || entry.arguments == [1]
            && r.casting
                .is_some_and(|c| c.item_style == 0 && matches!(c.skill, SPIRAL | GUARD))
    }

    /// 6F7244、6F73AA 在阶段一创建。接收席只登记本次创建资格，不重复发射。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        m: &mut SkillModifierChain,
        world: &mut ObjectWorld,
        quality: usize,
    ) -> Result<()> {
        let id = entry
            .arguments
            .get(2)
            .copied()
            .or_else(|| r.casting.map(|c| c.skill))
            .context("missing Nen cast")?;
        let level = GetSkill(&r.skills, id)
            .filter(|s| s.level > 0)
            .context("unlearned Nen skill")?
            .level;
        let cast = Casting::enter_with_rate(r, entry, 4, 2)?;
        self.pending = None;
        if cast.phase != CastingPhase::Casting {
            return Ok(());
        }
        self.pending = Some(id);
        self.quality = quality;
        if id == SPIRAL {
            if IsMyControlObject(r) {
                let mut origin = r.position();
                origin[2] += 50;
                let (doc, packet) = self.spiral_packet(r, m, origin, !self.right)?;
                self.spawn_spiral(r, world, doc, packet)?;
            }
            r.resources.play("FT_SPIRAL_NEN");
            r.resources.play("BUFF_SPIRAL_NEN");
        } else {
            if IsMyControlObject(r) {
                let packet = StationaryObjectPacket {
                    owner: r.network_identity,
                    identity: [u16::MAX, 0],
                    index: NEN_GUARD,
                    parameter: level,
                    position: r.position().map(|n| n as i16),
                    direction: (GetDirection(&r.resources) == MovementDirection::Right).into(),
                    data: [],
                };
                self.spawn_guard(r, world, m, packet)?;
            }
            r.resources.play("FT_NEN_GUARD");
        }
        Ok(())
    }

    /// 6F728E…6F7378 主从对象号相同。PTL 持有寿命，附加区依次写可命中次数、重置间隔和物防。
    fn spiral_packet(
        &self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        position: [i32; 3],
        right: bool,
    ) -> Result<(Arc<ParticleDocument>, PassiveObjectPacket<ParticleMovement>)> {
        let s = GetSkill(&r.skills, SPIRAL)
            .filter(|s| s.level > 0)
            .context("unlearned SpiralNen")?;
        let mut doc = self.motion.as_ref().clone();
        doc.life = Some(GetLevelData(s, 1, s.level, Some(m)));
        let mut data = vec![GetLevelData(s, 2, s.level, Some(m)) as u8];
        data.extend((GetIntData(s, 0, Some(m)) as u16).to_le_bytes());
        data.extend((GetLevelData(s, 3, s.level, Some(m)) as u16).to_le_bytes());
        let owner = r.network_identity.unwrap_or([u16::MAX, 0]);
        let packet = PassiveObjectPacket {
            owner,
            secondary: owner,
            identity: [u16::MAX, 0],
            index: SPIRAL_NEN,
            parameter: GetAttackBonusRate(s, 0, Some(m)).wrapping_sub(100),
            motion: moving::movement(&doc, position, right)?,
            data,
        };
        Ok((Arc::new(doc), packet))
    }

    /// 944F0D 独立复核附加区、来源、参数以及全部 PTL 运动字段。
    pub(in crate::jobs) fn receive_spiral(
        &mut self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        packet: PassiveObjectPacket<ParticleMovement>,
    ) -> Result<bool> {
        if self.pending != Some(SPIRAL)
            || IsMyControlObject(r)
            || packet.index != SPIRAL_NEN
            || packet.secondary != packet.owner
            || GetSkillLevel(&r.skills, SPIRAL) <= 0
        {
            return Ok(false);
        }
        let (doc, expected) =
            self.spiral_packet(r, m, packet.motion.position, packet.motion.right)?;
        if expected.data != packet.data
            || expected.parameter != packet.parameter
            || expected.motion != packet.motion
        {
            return Ok(false);
        }
        self.spawn_spiral(r, world, doc, packet)
    }

    /// 449870 在 0/1 间交替，首个方向从构造值一取反；实际位置仍由共用 PTL 积分器推进。
    fn spawn_spiral(
        &mut self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        doc: Arc<ParticleDocument>,
        packet: PassiveObjectPacket<ParticleMovement>,
    ) -> Result<bool> {
        if self.pending != Some(SPIRAL)
            || !world.permits_creation(r.network_identity.map(Key::Character), SPIRAL_NEN.into())
        {
            return Ok(false);
        }
        self.right = packet.motion.right;
        world.skill_motion(
            self.spiral.clone(),
            doc,
            packet,
            r.resources.now_ms,
            !IsMyControlObject(r),
        )?;
        self.pending = None;
        self.refresh(r, world)?;
        Ok(true)
    }

    /// 651F90 由 15h 等级和来源技能修正读出四个参数。两端共用 OBJ 模板，仅修改新实例。
    pub(in crate::jobs) fn spawn_guard(
        &mut self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        packet: StationaryObjectPacket<0>,
    ) -> Result<bool> {
        let master = r.network_identity.map(Key::Character);
        if self.pending != Some(GUARD)
            || packet.index != NEN_GUARD
            || !packet.direction.horizontal()
            || !world.permits_creation(master, NEN_GUARD.into())
        {
            return Ok(false);
        }
        let Some(s) =
            GetSkill(&r.skills, GUARD).filter(|s| s.level > 0 && s.level == packet.parameter)
        else {
            return Ok(false);
        };
        let id = world.stationary_with_binding(
            ObjectSpawn {
                definition: self.guard.clone(),
                level: packet.parameter,
                master,
            },
            packet.position.map(i32::from),
            packet.direction.initial_right(),
            r.resources.now_ms,
            (!IsMyControlObject(r)).then_some((packet.identity[0], Some(packet.identity[1]))),
        )?;
        let o = world
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing NenGuard")?;
        o.install_nen_guard(s, m, self.quality)?;
        o.team = r.pvp_group.map(i32::from);
        if IsMyControlObject(r) && packet.owner.is_some() {
            o.stationary_creation =
                Some(Box::new(StationaryCreation::Additional(packet, Vec::new())));
        }
        self.pending = None;
        Ok(true)
    }

    /// 654E4C 物件各自保存创建时的物防，离场后不再参与同一角色的属性投影。
    fn refresh(&mut self, r: &mut CharacterRuntime, world: &ObjectWorld) -> Result<()> {
        let (mut n, mut defense) = (0_i32, 0_i32);
        for o in GetPassiveObject(world, SPIRAL_NEN.into(), r.network_identity) {
            if let Some(value) = o.spiral_defense() {
                n += 1;
                defense = defense.saturating_add(value);
            }
        }
        self.count = n;
        let current = &mut r.common_skills.object_defense;
        if current.as_ref().map(|c| c.value as i32).unwrap_or(0) != defense {
            *current = (n > 0).then_some(crate::global::status::CreateChangeStatus(
                5,
                false,
                defense as f32,
            ));
            r.refresh_base_attributes()?;
        }
        Ok(())
    }

    /// 公共命令处理前统计当前物件数，避免把满额命令送进扣费入口。
    pub(in crate::jobs) fn prepare(
        &mut self,
        r: &mut CharacterRuntime,
        world: &ObjectWorld,
    ) -> Result<()> {
        self.refresh(r, world)
    }

    /// 旧房创建资格不能带入新场景，物件表本身由公共换房清理。
    pub(in crate::jobs) fn reset(&mut self) {
        self.pending = None;
        self.count = 0;
    }

    /// 6DA180、6DA220 在公共普攻入口选择原攻击与动作槽，装备层直接沿用当前武器。
    pub(in crate::jobs) fn select(&self, r: &mut CharacterRuntime, entry: &ActionEntryRequest) {
        if !white_tiger(r) {
            return;
        }
        let (motion, i) = match (entry.state, entry.arguments.as_slice()) {
            (CharacterState::NormalAttack, [i @ 0..=4, ..]) => {
                (ActionMotion::NormalAttack, *i as usize)
            }
            _ => return,
        };
        r.resources.attack_motion = Some((motion, 47 + i, Some(self.attacks[i])));
    }

    /// 6F5E23、6F6249、6F64C2 写百分比。仅末击、冲刺攻击和跳跃攻击覆盖感电槽。
    pub(in crate::jobs) fn after_entry(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        let i = match GetState(&r.action) {
            CharacterState::NormalAttack => {
                let Some((_, slot @ 47..=51, Some(_))) = r.resources.attack_motion.take() else {
                    return Ok(());
                };
                slot - 47
            }
            // 6F61BE、6F6437 在 4D16D0 结束后重选主体及攻击，先保留普通冲刺动作的原减速时长。
            CharacterState::DashAttack | CharacterState::JumpAttack if white_tiger(r) => {
                let i = if GetState(&r.action) == CharacterState::DashAttack {
                    5
                } else {
                    6
                };
                crate::jobs::basic::select_extra_motion(r, 47 + i)?;
                r.resources.install_attack_info(Some(self.attacks[i]))?;
                i
            }
            _ => return Ok(()),
        };
        let s = GetSkill(&r.skills, WHITE_TIGER).context("missing WhiteTiger skill")?;
        let a = &mut r.resources.motions.attack;
        SetCurrentAttackBonusRate(
            a,
            GetAttackBonusRate(s, i as i32, Some(m)).wrapping_sub(100),
        );
        if i >= 4 {
            // 6F5FC1、6F626F、6F64E8 对末击、冲刺、跳攻各读独立的触发率。
            let chance = [8, 14, 15][i - 4];
            crate::global::attack::SetChangeStatusIntoAttackInfoWithEtc(
                a,
                0,
                AttackActiveStatus {
                    status: ActiveStatus::Lightning as i32,
                    probability: (f64::from(GetLevelData(s, chance, s.level, Some(m)))
                        * f64::from(0.1_f32)) as f32,
                    level: GetLevelData(s, 9, s.level, Some(m)),
                    duration: GetLevelData(s, 10, s.level, Some(m)),
                    parameters: vec![GetLevelData(s, 11, s.level, Some(m))],
                },
            );
        }
        r.resources.play(if i == 4 {
            "NEN_RIGERATK_FIN"
        } else {
            "R_NEN_TIGERATK"
        });
        let layer = self.first + i;
        fx.attach_melee_range(r, 1., [0; 2], layer..layer + 1)
    }
}
