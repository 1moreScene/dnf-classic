//! CNPriest 的驱魔师被动。斗志进度、有效附加与网络通知各自有独立的生命周期。

const FINAL_SWING: usize = 2;

use dnf_pvf::equipment::change_status as stat;
use crate::jobs::constants::priest as skill_id;
use crate::jobs::constants::priest::SCYTHE_MASTERY;

use crate::global::animation::GetCurrentFrameIndex;
use crate::global::attack::SetCustomDamageType;
use crate::global::motion::GetOppositeDirection;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetLevelData, GetSkill, GetSkillLevel};
use crate::jobs::{common::CountedGauge, player::PlayerCharacter};
use dnf_protocol::peer::SkillEffectPacket;

use crate::jobs::constants::priest::RADIATE_FIGHTING_AURA as AURA;
const FULL: i32 = 100; // 757133、7573C4 的表盘上限，不是技能等级列。

/// 75E7A2 初始化的角色状态，随 CommonSkills 在新副本清空，过门保留。
#[derive(Default)]
pub(crate) struct FightingAura {
    last: Option<i32>,
    progress: f32,
    activated: bool,
    notice: Option<SkillEffectPacket<0>>,
}

impl PlayerCharacter {
    /// 原职业门排除其他职业的同号技能。
    pub(crate) fn advance_fighting_aura(&mut self) {
        if self.is_priest() {
            FightingAura::advance(&mut self.runtime, &mut self.skill_environment.modifier);
        }
    }
    /// 5C37C0 的零长度 1A 只从实际控制角色取出一次。
    pub(crate) fn take_fighting_aura(&mut self) -> Option<SkillEffectPacket<0>> {
        self.runtime.common_skills.fighting_aura.notice.take()
    }

    /// 945D8B 分派到原角色。观察端不以自己的斗志计时替代控制端判断。
    pub fn receive_fighting_aura(&mut self, p: SkillEffectPacket<0>) -> bool {
        self.is_priest()
            && FightingAura::receive(&mut self.runtime, &mut self.skill_environment.modifier, p)
    }
    /// 75737D…7573D8 经 +6AC 提交红色表盘，亮框时钟来自有效附加。
    pub(in crate::jobs) fn fighting_aura_gauge(&self) -> Option<CountedGauge> {
        let r = &self.runtime;
        if !self.is_priest() || GetSkillLevel(&r.skills, AURA) <= 0 {
            return None;
        }
        Some(FightingAura::gauge(r))
    }
}

impl FightingAura {
    /// 761C51 在原公共更新后读取对象受击覆盖或 ANI 当前帧。无敌不产生斗志。
    fn advance(r: &mut CharacterRuntime, modifier: &mut SkillModifierChain) {
        let now = r.resources.now_ms;
        let active = r.common_skills.active(AURA);
        let meter = &mut r.common_skills.fighting_aura;
        let elapsed = now
            .wrapping_sub(meter.last.replace(now).unwrap_or(now))
            .max(0);
        let Some(skill) = GetSkill(&r.skills, AURA).filter(|s| s.level > 0) else {
            return;
        };
        if meter.activated {
            meter.activated = active;
            meter.progress = if active { FULL as f32 } else { 0. };
            return;
        }
        let armor = r.resources.motions.damage_type() == 1;
        let rate = GetIntData(skill, i32::from(!armor), Some(&mut *modifier));
        let change = f64::from(rate) * f64::from(elapsed as f32) * f64::from(0.001_f32);
        let value = f64::from(meter.progress);
        let accumulated = if armor {
            (value + change).min(f64::from(FULL))
        } else {
            (value - change).max(0.)
        };
        meter.progress = accumulated as f32;
        if armor && accumulated >= f64::from(FULL) && IsMyControlObject(r) && !r.hp.dead {
            let identity = r.network_identity;
            if Self::attach(r, modifier) {
                r.common_skills.fighting_aura.notice = identity.map(|identity| SkillEffectPacket {
                    identity,
                    skill: AURA as u8,
                    data: [],
                });
            }
        }
    }

    /// 7617F4…76192A 使用本角色当前有效等级。两个能力共用一个不可驱散的 4B 类附加。
    fn attach(r: &mut CharacterRuntime, modifier: &mut SkillModifierChain) -> bool {
        let Some(skill) = GetSkill(&r.skills, AURA).filter(|s| s.level > 0) else {
            return false;
        };
        let now = r.resources.now_ms;
        if r.common_skills.effect_clock(AURA, now).is_some() {
            return false;
        }
        let changes = [stat::STRENGTH, stat::INTELLIGENCE]
            .into_iter()
            .map(|kind| {
                crate::global::status::CreateChangeStatus(
                    kind,
                    false,
                    GetLevelData(skill, kind, skill.level, Some(modifier)) as f32,
                )
            })
            .collect();
        let duration = GetIntData(skill, 2, Some(modifier));
        r.common_skills
            .timed_projection(AURA, now, duration, changes)
            .register_skill(0x4b);
        let meter = &mut r.common_skills.fighting_aura;
        meter.activated = true;
        meter.progress = FULL as f32;
        true
    }

    /// 945D8B 限定观察席和本角色身份，沿用附加时钟拒绝重放。
    fn receive(
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
        p: SkillEffectPacket<0>,
    ) -> bool {
        !IsMyControlObject(r)
            && !r.hp.dead
            && p.skill == AURA as u8
            && Some(p.identity) == r.network_identity
            && Self::attach(r, modifier)
    }
    /// 读取当前表盘与附加时钟，两者保留各自的生命周期。
    fn gauge(r: &CharacterRuntime) -> CountedGauge {
        CountedGauge {
            slot: i32::from(GetSkillLevel(&r.skills, crate::jobs::priest::monk::awakening::DRY_OUT) > 0),
            icon: 0x1a,
            elapsed: FULL - r.common_skills.fighting_aura.progress as i32,
            duration: FULL,
            stock: -1,
            highlight_ms: r
                .common_skills
                .effect_clock(AURA, r.resources.now_ms)
                .map_or(-1, |(age, _)| age),
            fade: false,
            red: true,
        }
    }
}

use crate::{
    character::{
        action_entry::{ActionEntryRequest, ActionMotion},
        motion_player::AttackSelection,
        movement::{MovementAxisParameters, MovementDirection},
        movement_control::MovementAxisControl,
        runtime::CharacterRuntime,
        state::{CharacterState, PauseKind},
    },
    jobs::basic::{self, ActionTable},
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::Archive;

use crate::jobs::constants::priest::FORCE;

/// 76C74C 先查意念驱动离手，再查驱魔震慑的有效等级。
pub(in crate::jobs) fn force_active(r: &CharacterRuntime) -> bool {
    r.common_skills.priest_attack_skill.is_none()
        && r.resources.motions.isCarryWeapon()
        && GetSkillLevel(&r.skills, FORCE) > 0
}

/// 7579E0、75B674 选择三段攻击和两个续段窗口。移步改为到帧时执行。
pub(in crate::jobs) fn force_table() -> ActionTable {
    ActionTable {
        combo: crate::jobs::basic::AttackCancelFrames(&[7, 6]),
        release: [0; 2],
        forward: [0; 2],
        ..super::TABLE
    }
}

/// 动作资源由角色持有，离开攻击时仅撤回本段安装的受击覆盖。
#[derive(Default)]
pub(crate) struct Masteries {
    attacks: Option<[u32; 3]>,
    hits: [Option<MasteryHit>; 2],
    pending: Vec<([u16; 2], u32, [i16; 5])>,
    stage: Option<usize>,
    stepped: bool,
    struck: bool,
    armor_until: Option<i32>,
    armored: bool,
}

impl Masteries {
    /// 换房后旧房间未收到的 14h 不能被相同编号的新受体消费。
    pub(in crate::jobs) fn clear_reports(&mut self) {
        self.pending.clear();
    }

    /// 75B1F7、75B5FD 从 CHR 两张独立表解析入口，重装技能时复用已有句柄。
    pub(in crate::jobs) fn load(&mut self, a: &Archive, r: &mut CharacterRuntime) -> Result<()> {
        for (i, (skill, index)) in [(skill_id::SCYTHE_MASTERY, SCYTHE), (skill_id::BATTLE_AXE_MASTERY, AXE)].into_iter().enumerate() {
            if self.hits[i].is_none() && r.skills.skills.contains_key(&skill) {
                self.hits[i] = Some(MasteryHit::load(a, index)?);
            }
        }
        if self.attacks.is_none() && r.skills.skills.contains_key(&FORCE) {
            let mut attacks = [0; 3];
            for (i, slot) in attacks.iter_mut().enumerate() {
                r.resources
                    .motions
                    .load_extra(a, 45 + i, r.resources.now_ms)?;
                *slot = r
                    .resources
                    .load_attack(a, AttackSelection::Extra(39 + i))?
                    .context("缺少驱魔震慑普通攻击")?;
            }
            self.attacks = Some(attacks);
        }
        Ok(())
    }

    /// 76C708 只有第一次进入状态 8 时读取第二参数。连段通知只含段号，沿用第一次的技能号。
    pub(in crate::jobs) fn before_entry(
        &mut self,
        r: &mut CharacterRuntime,
        request: &crate::character::StateRequest,
    ) -> Result<()> {
        self.leave(r)?;
        if request.state != CharacterState::NormalAttack {
            r.common_skills.priest_attack_skill = None;
        } else if GetState(&r.action) != CharacterState::NormalAttack {
            r.common_skills.priest_attack_skill =
                request.arguments.get(1).copied().filter(|&v| v != crate::skill::NO_ATTACK_SKILL);
        }
        Ok(())
    }

    /// 进入 4CA0D0 之前指定本段主体和攻击，不改通用普攻的 CHR 表。
    pub(in crate::jobs) fn select(
        &mut self,
        r: &mut CharacterRuntime,
        e: &ActionEntryRequest,
    ) -> Result<()> {
        if e.state != CharacterState::NormalAttack || !force_active(r) {
            return Ok(());
        }
        let Some(&i) = e.arguments.first().filter(|&&i| (0..=FINAL_SWING as i32).contains(&i)) else {
            anyhow::bail!("驱魔震慑普攻段号无效")
        };
        let attacks = self.attacks.context("未读取驱魔震慑攻击资料")?;
        let i = i as usize;
        r.resources.attack_motion = Some((ActionMotion::NormalAttack, 45 + i, Some(attacks[i])));
        self.stage = Some(i);
        self.stepped = false;
        self.struck = false;
        Ok(())
    }

    /// 774EC1…775446 写本次武器声音和攻速折算的霸体期限，保留额外动作的原始时钟。
    pub(in crate::jobs) fn after_entry(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
    ) -> Result<bool> {
        let Some(i) = self.stage else {
            return Ok(false);
        };
        r.resources.attack_motion = None;
        r.resources.motions.attack.hit_wav = r.resources.weapon_sound(1);
        if i == FINAL_SWING {
            r.resources.play("PR_WEAPONATK_FIN");
        }
        let skill = &r.skills.skills[&FORCE];
        let base = GetIntData(skill, i as i32 + 1, Some(m));
        let speed = r.resources.attributes.attack_speed;
        ensure!(speed > 0, "驱魔震慑攻速无效");
        let limit = base.wrapping_mul(1000) / speed;
        self.armor_until = (limit != 0).then_some(limit);
        basic::directions(r, [GetDirection(&r.resources), MovementDirection::Stopped])?;
        Ok(true)
    }

    /// 761F8F…7620EA 先移步再查时限。控制端独自写轴，观察端也保留原动作音效与受击类别。
    pub(in crate::jobs) fn update(&mut self, r: &mut CharacterRuntime) -> Result<()> {
        let Some(i) = self.stage else { return Ok(()) };
        if GetState(&r.action) != CharacterState::NormalAttack {
            return self.leave(r);
        }
        if crate::global::state::GetPauseType(&r.movement) == PauseKind::Full {
            return Ok(());
        }
        let now = r.resources.now_ms;
        if !self.stepped
            && r.resources
                .motions
                .motion_snapshot()
                .is_some_and(|v| GetCurrentFrameIndex(&v) >= [3, 2, 2][i])
        {
            self.stepped = true;
            if IsMyControlObject(r) {
                let input = r.resources.input_directions[0];
                let (speed, acceleration) = if input == MovementDirection::Stopped {
                    (100, -300)
                } else if input == GetDirection(&r.resources) {
                    (270, -900)
                } else {
                    (0, 0)
                };
                r.movement.SetStaticMoveInfo(
                    0,
                    MovementAxisControl {
                        parameters: MovementAxisParameters {
                            straight_speed: speed,
                            diagonal_speed: speed,
                            acceleration,
                        },
                        accept_direction_input: false,
                        stop_at_zero_velocity: true,
                    },
                    &mut r.physics,
                )?;
            }
            r.resources.play(&r.resources.weapon_sound(0));
        }
        if let Some(limit) = self.armor_until {
            if crate::character::charge::ChargeTime::elapsed(&r.resources) <= limit {
                SetCustomDamageType(&mut r.resources.motions, Some(1), now)?;
                self.armored = true;
            } else {
                self.clear_armor(r)?;
            }
        }
        Ok(())
    }

    /// 仅撤回本段曾写入且仍为霸体的对象覆盖，保留其他受击类别和独立装备效果。
    fn clear_armor(&mut self, r: &mut CharacterRuntime) -> Result<()> {
        self.armor_until = None;
        if std::mem::take(&mut self.armored) && r.resources.motions.object_damage_type() == Some(1)
        {
            SetCustomDamageType(&mut r.resources.motions, None, r.resources.now_ms)?;
        }
        Ok(())
    }

    /// 换段、打断与结束都经过同一个释放入口。
    fn leave(&mut self, r: &mut CharacterRuntime) -> Result<()> {
        if self.stage.take().is_some() {
            self.clear_armor(r)?
        }
        Ok(())
    }
}

use crate::{
    character::weapon::{PriestWeapon, WeaponSubType},
    collision::CollisionBox,
    passive_object::exorcist_mastery::{AXE, MasteryHit, SCYTHE},
};
use dnf_protocol::peer::{HpDamagePacket, StationaryObjectPacket};

use crate::passive_object::ObjectWorld;

impl super::Actions {
    /// +268 对 STUCK 仍调用蓝拳。武器精通只登记真实接触，目标由远端控制才等候 14h。
    #[allow(non_snake_case)]
    pub(in crate::jobs) fn onAttack_Priest(&mut self,r:&mut CharacterRuntime,weapon:WeaponSubType,
        m:&mut SkillModifierChain,objects:&mut ObjectWorld,target:[u16;2],position:[i32;3],
        bounds:CollisionBox,stuck:bool,target_controls:bool)->Result<()> {
        if let Some(s)=&mut self.monk {
            s.onAttack_Monk(r,m,objects,self.apparition.as_mut(),target,position,bounds,stuck)?;
        }
        if !stuck {
            self.exorcist_mastery.priest_weapon_hit(r,weapon,m,objects,target,position,bounds,false)?;
            if !target_controls {
                self.exorcist_mastery.expect_priest_damage(r,weapon,target,bounds);
            }
        }
        Ok(())
    }
}

impl PlayerCharacter {
    /// 944C2E 的实际攻击者与 13h 对应。普通伤害也消耗一次登记，重复的 14h 不能再次触发。
    pub fn receive_priest_damage(&mut self, p: &HpDamagePacket, position: [i32; 3]) -> Result<()> {
        if self
            .priest_actions
            .exorcist_mastery
            .accept_report(&self.runtime, p)
        {
            self.priest_critical_report(p, position)?;
        }
        Ok(())
    }

    /// 944C2E 只在实际暴击报告后通知攻击者，物件所有者不能代替实际攻击者。
    pub fn priest_critical_report(&mut self, p: &HpDamagePacket, position: [i32; 3]) -> Result<()> {
        if !p.critical || Some(p.attacker) != self.runtime.network_identity {
            return Ok(());
        }
        let [y, z, w, d, h] = p.contact_remaining;
        let bounds = CollisionBox {
            origin: [f32::from_bits(p.contact_x_bits), y.into(), z.into()],
            size: [w.into(), d.into(), h.into()],
        };
        self.priest_weapon_hit(p.target, position, bounds, true)
    }

    /// 接触和暴击回执共用实际武器精通，沿用本次命中的接触框。
    pub(in crate::jobs) fn priest_weapon_hit(
        &mut self,
        target: [u16; 2],
        position: [i32; 3],
        bounds: CollisionBox,
        critical: bool,
    ) -> Result<()> {
        let weapon = self.weapon();
        self.priest_actions.exorcist_mastery.priest_weapon_hit(
            &mut self.runtime,
            weapon,
            &mut self.skill_environment.modifier,
            &mut self.objects,
            target,
            position,
            bounds,
            critical,
        )
    }
}

impl Masteries {
    /// 75F505、75B29A 分别只查战斧接触或镰刀暴击。武器以 +644 当前子类型为准。
    fn weapon_mastery_skill(weapon: WeaponSubType, index: u16) -> Option<(i32, usize)> {
        match (weapon, index) {
            (WeaponSubType::Priest(PriestWeapon::Scythe), SCYTHE) => Some((skill_id::SCYTHE_MASTERY, 0)),
            (WeaponSubType::Priest(PriestWeapon::BattleAxe), AXE) => Some((skill_id::BATTLE_AXE_MASTERY, 1)),
            _ => None,
        }
    }

    /// 75B34F、75F5B8 复用发包与观察端的列解释。追加伤害与出血参数宽度不同。
    fn weapon_mastery_data(
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        id: i32,
        target: [u16; 2],
    ) -> (i32, Vec<u8>) {
        let s = &r.skills.skills[&id];
        let key = crate::global::network::GetObjectId(target);
        let mut data = key.to_le_bytes().to_vec();
        if id == skill_id::SCYTHE_MASTERY {
            data.extend((GetLevelData(s, 3, s.level, Some(m)) as u16).to_le_bytes());
            for i in [4, 5] {
                data.extend(GetLevelData(s, i, s.level, Some(m)).to_le_bytes());
            }
        } else {
            data.extend((GetAttackBonusRate(s, 3, Some(m)).wrapping_sub(100) as i16).to_le_bytes());
        }
        (GetLevelData(s, 0, s.level, Some(m)), data)
    }

    /// 对方控制目标时 13h、14h 分开到达，保存原接触框以核对回执，不依赖穿戴的装备事件。
    fn expect_priest_damage(
        &mut self,
        r: &CharacterRuntime,
        weapon: WeaponSubType,
        target: [u16; 2],
        point: CollisionBox,
    ) {
        if IsMyControlObject(r)
            && Self::weapon_mastery_skill(weapon, SCYTHE).is_some()
            && GetSkillLevel(&r.skills, SCYTHE_MASTERY) > 0
            && r.resources.motions.attack.weapon_damage_apply
            && r.resources.motions.attack.hit_attack_type == 1
        {
            let (x, rest) = crate::combat::hit_dispatch::quantize_hit_contact(point);
            self.pending.push((target, x, rest));
        }
    }

    /// 944C2E 普通和暴击伤害都消费登记。身份或接触不匹配时继续保留待核对项。
    fn accept_report(&mut self, r: &CharacterRuntime, p: &HpDamagePacket) -> bool {
        if Some(p.attacker) == r.network_identity
            && let Some(i) = self
                .pending
                .iter()
                .position(|v| *v == (p.target, p.contact_x_bits, p.contact_remaining))
        {
            self.pending.remove(i);
            return true;
        }
        false
    }
    /// 75F593、75B325 仅命中来源控制端抽取千分率。+1C 与 +178 取本次主体的 ATK。
    fn priest_weapon_hit(
        &self,
        r: &mut CharacterRuntime,
        weapon: WeaponSubType,
        m: &mut SkillModifierChain,
        world: &mut ObjectWorld,
        target: [u16; 2],
        position: [i32; 3],
        bounds: CollisionBox,
        critical: bool,
    ) -> Result<()> {
        let index = if critical { SCYTHE } else { AXE };
        let Some((id, slot)) = Self::weapon_mastery_skill(weapon, index) else {
            return Ok(());
        };
        let attack = crate::global::attack::GetCurrentAttackInfo(&r.resources.motions);
        if !IsMyControlObject(r) || !attack.weapon_damage_apply || attack.hit_attack_type != 1 {
            return Ok(());
        }
        let Some(skill) = GetSkill(&r.skills, id).filter(|s| s.level > 0) else {
            return Ok(());
        };
        let chance = GetLevelData(skill, 2, skill.level, Some(&mut *m));
        if (r.damage.random_value() % 1000) as i32 >= chance {
            return Ok(());
        }
        let (parameter, data) = Self::weapon_mastery_data(r, m, id, target);
        let packet = StationaryObjectPacket {
            owner: r.network_identity,
            identity: [u16::MAX; 2],
            index,
            parameter,
            direction: (GetOppositeDirection(r.hit_direction_at(position[0]))
                == MovementDirection::Right)
                .into(),
            position: bounds.center().map(|x| x as i16),
            data: [],
        };
        self.hits[slot].as_ref().context("未加载精通物件")?.spawn(
            world,
            packet,
            data,
            &r.resources.motions.attack,
            r.resources.now_ms,
            true,
            r.damage.random_value(),
        )
    }

    /// 94500B 沿用定点物件的所有者、席位与去重检查，再核对精通等级列和目标。
    pub(super) fn receive_priest_mastery<const N: usize>(
        &self,
        r: &mut CharacterRuntime,
        weapon: WeaponSubType,
        m: &mut SkillModifierChain,
        world: &mut ObjectWorld,
        p: StationaryObjectPacket<N>,
        now: i32,
    ) -> Result<bool> {
        let Some((id, slot)) = Self::weapon_mastery_skill(weapon, p.index) else {
            return Ok(false);
        };
        if IsMyControlObject(r)
            || p.owner.is_none()
            || p.owner != r.network_identity
            || !p.direction.horizontal()
            || GetSkillLevel(&r.skills, id) <= 0
            || !matches!((p.index, N), (SCYTHE, 14) | (AXE, 6))
        {
            return Ok(false);
        }
        let key = u32::from_le_bytes(p.data[..4].try_into()?);
        let target = [(key >> 16) as u16, key as u16];
        if target[1] == u16::MAX || Some(target) == p.owner || target == p.identity {
            return Ok(false);
        }
        let (parameter, data) = Self::weapon_mastery_data(r, m, id, target);
        if parameter != p.parameter || p.data.as_slice() != data {
            return Ok(false);
        }
        let packet = StationaryObjectPacket {
            owner: p.owner,
            identity: p.identity,
            index: p.index,
            parameter,
            direction: p.direction,
            position: p.position,
            data: [],
        };
        let Some(hit) = &self.hits[slot] else {
            return Ok(false);
        };
        hit.spawn(
            world,
            packet,
            data,
            &r.resources.motions.attack,
            now,
            false,
            r.damage.random_value(),
        )?;
        Ok(true)
    }
}

impl PlayerCharacter {
    /// 761DDD…761F18 在末击第 3 帧按潜龙的释放结果决定音效与震屏，范围物件由主动分支单独创建。
    pub(in crate::jobs) fn advance_priest_attack(&mut self) -> Result<()> {
        let r = &mut self.runtime;
        let m = &mut self.priest_actions.exorcist_mastery;
        if m.stage == Some(FINAL_SWING)
            && !m.struck
            && GetState(&r.action) == CharacterState::NormalAttack
            && crate::global::state::GetPauseType(&r.movement) != PauseKind::Full
            && r.resources
                .motions
                .motion_snapshot()
                .is_some_and(|v| GetCurrentFrameIndex(&v) >= 3)
        {
            m.struck = true;
            let full = self.priest_actions.exorcist.as_ref().is_some_and(|x| x.normal_full());
            let (shake, sound) = if full {
                ([5, 400], "NANK_CRASH")
            } else {
                ([2, 150], "AUPPER_CRASH")
            };
            self.objects.outputs.push((
                0,
                r.position(),
                GetDirection(&r.resources) == MovementDirection::Right,
                crate::action::Command::Shake(shake),
            ));
            r.resources.play(sound);
        }
        m.update(r)
    }

    /// 75B440、75F740 在 +264 和 +26C 之间调整 ATK +1BC。只改当前受体的副本，避免后续目标重复累乘。
    pub(crate) fn priest_category_attack(
        &self,
        attack: &mut crate::attack::AttackInfo,
        categories: &[usize],
    ) {
        let r = &self.runtime;
        if !self.is_priest() {
            return;
        }
        let (id, column, base) = match GetState(&r.action) {
            CharacterState::NormalAttack if r.common_skills.priest_attack_skill.is_some() => return,
            CharacterState::NormalAttack
            | CharacterState::DashAttack
            | CharacterState::JumpAttack => (FORCE, 0, 1.0),
            state if state == CharacterState::for_job(super::PriestState::HolyCounter) => {
                (30, 2, 0.0)
            }
            _ => return,
        };
        let Some(skill) = GetSkill(&r.skills, id).filter(|s| s.level > 0) else {
            return;
        };
        if !crate::combat::target_kind::is_undead_devil_or_spirit(categories) {
            return;
        }
        let value = GetIntData(skill, column, Some(&mut &self.skill_environment.modifier));
        let rate = (base + f64::from(value) * f64::from(0.01_f32)) as f32;
        attack.damage_rate_percent *= rate;
    }
}

#[cfg(test)]
#[path = "mastery_test.rs"]
mod tests;
