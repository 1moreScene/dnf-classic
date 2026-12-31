//! 野蛮冲撞的两次状态 33 与折颈的状态 52。准备只扣一次消耗，接收者直接使用 05 内的时间。
use crate::jobs::constants::fighter as skill_id;
use crate::character::movement_control::RateSource;
use crate::global::animation::{GetCurrentAnimation, GetCurrentFrameIndex, GetFrameStartTime};
use crate::global::attack::{SetCurrentAttackBonusRate, SetCustomDamageType};
use crate::global::motion::{GetUniformVelocity, GetVelocity};
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{
    GetAttackBonusRate, GetIntData, GetLevelData, GetPower, GetSkill, GetSkillLevel,
};
use crate::global::state::AddSetStatePacketActiveObject;
use super::super::FighterState::{self, PunchAfterReturn, ShoulderTackle};
use crate::{
    character::{
        StateRequestQueue,
        action_entry::{ActionEntryEnvironment, ActionEntryRequest, CommonActionState},
        actions::CommonActionControl,
        charge::{ChargeInput, ChargeTime, SkillHold},
        motion_player::AttackSelection,
        movement::MovementDirection,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        runtime_resources::CharacterResources,
        skill_control::PlayerSkillControl,
        state::{CharacterState, PauseKind},
    },
    jobs::{
        basic,
        player::{EffectAnimation, PlayerEffects},
    },
    passive_object::{EffectClip, ObjectWorld},
    skill::SkillModifierChain,
};
use anyhow::{Context, Result};
use dnf_pvf::Archive;
use std::collections::BTreeSet;

pub(in crate::jobs) use crate::jobs::constants::fighter::TACKLE;
pub(in crate::jobs) use crate::jobs::constants::fighter::NECK;

/// 铁山靠的准备段带技能号，出手段带蓄力时长。
const TACKLE_READY: i32 = 0;
const TACKLE_RELEASE: i32 = 1;

pub(in crate::jobs) struct Strikes {
    layer: usize,
    tackle: u32,
    neck: u32,
    contact: EffectClip,
    snap: EffectClip,
    pub(in crate::jobs) locks: std::collections::BTreeMap<[u16; 2], Neck>,
    keys: ChargeInput,
    ready: bool,
    limit: i32,
    armor: bool,
    hits: usize,
    trail_clock: i32,
    charge_layer: Option<bool>,
    elapsed: Option<i32>,
    pub(in crate::jobs) bodies: std::collections::BTreeMap<u32, i32>,
}

impl Strikes {
    /// 6F06E3、6F07F8 及 6F2AE2、6F2B04 分别指定 CHR 身体槽和攻击槽。
    pub(in crate::jobs) fn load(
        pvf: &Archive,
        r: &mut CharacterRuntime,
        effects: &mut Vec<EffectAnimation>,
        first: usize,
    ) -> Result<Self> {
        let now = r.resources.now_ms;
        for i in [17, 55] {
            r.resources.motions.load_extra(pvf, i, now)?;
        }
        Ok(Self {
            layer: super::super::strikes::layers(
                pvf,
                effects,
                &[
                    "character/fighter/effect/animation/shouldertackle.ani",
                    "character/fighter/effect/animation/punchafterreturn/back_01.ani",
                    "character/mage/effect/animation/magiconcharge41.ani",
                    "character/mage/effect/animation/magiconcharge42.ani",
                    "character/mage/effect/animation/magicfullcharge41.ani",
                    "character/mage/effect/animation/magicfullcharge42.ani",
                ],
                now,
                first,
            )?,
            tackle: r
                .resources
                .load_attack(pvf, AttackSelection::Extra(14))?
                .context("ShoulderTackle.atk")?,
            neck: r
                .resources
                .load_attack(pvf, AttackSelection::Extra(25))?
                .context("PunchAfterReturn.atk")?,
            contact: EffectClip::load(
                pvf,
                "character/fighter/effect/animation/shouldertacklehit.ani",
            )?,
            snap: EffectClip::load(
                pvf,
                "character/fighter/effect/animation/punchafterreturn/back_02.ani",
            )?,
            locks: Default::default(),
            keys: Default::default(),
            ready: false,
            limit: 0,
            armor: false,
            hits: 0,
            trail_clock: 0,
            charge_layer: None,
            elapsed: None,
            bodies: Default::default(),
        })
    }

    /// 6EBED9 只在第一帧检查发动键组，满蓄不自动释放；时间扣掉 AD6F00 换算的准备帧。
    pub(in crate::jobs) fn process(
        &mut self,
        c: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        held: &BTreeSet<i32>,
        res: &CharacterResources,
    ) -> Result<bool> {
        if !c.controlling || c.pause_kind == PauseKind::Full {
            return Ok(false);
        }
        if self.ready && c.state.job::<FighterState>() == Some(ShoulderTackle) {
            if c.animation_frame == 1 && !self.keys.held(input, held, res) {
                return Ok(AddSetStatePacketActiveObject(
                    queue,
                    c.state,
                    vec![TACKLE_RELEASE, Self::elapsed(res)],
                    1,
                    true,
                ));
            }
            return Ok(false);
        }
        let ground = matches!(c.state, CharacterState::Standing | CharacterState::Running);
        if (ground
            || matches!(
                c.state,
                CharacterState::NormalAttack | CharacterState::DashAttack
            )
            || c.state.job::<FighterState>() == Some(FighterState::DashAfterDash))
            && basic::request_skill(
                input,
                queue,
                NECK,
                CharacterState::for_job(PunchAfterReturn),
                &[],
            )?
        {
            return Ok(true);
        }
        if ground && self.keys.matched(input, TACKLE)? {
            return basic::request_matched_skill(
                input,
                queue,
                TACKLE,
                CharacterState::for_job(ShoulderTackle),
                &[TACKLE_READY, TACKLE],
            );
        }
        Ok(false)
    }

    /// 6EBF28 与 6E8AC2 对起手耗时使用同一个角色动画时钟。
    fn elapsed(res: &CharacterResources) -> i32 {
        (ChargeTime::elapsed(res)
            - GetCurrentAnimation(&res.motions).map_or(0, |(_, a)| GetFrameStartTime(a, 1)))
        .max(0)
    }

    /// 技能栏进度沿用施放计时器，在实际蓄力帧之前不显示满蓄。
    pub(in crate::jobs) fn hold(&self, r: &CharacterRuntime) -> SkillHold {
        if self.ready {
            SkillHold::active(Self::elapsed(&r.resources), self.limit)
        } else {
            SkillHold::default()
        }
    }

    /// 6F8890 中的 33、52 不与别的职业状态混用。
    pub(in crate::jobs) fn handles(state: CharacterState) -> bool {
        matches!(
            state.job::<FighterState>(),
            Some(ShoulderTackle | PunchAfterReturn)
        )
    }

    /// 6F07C2 释放请求只允许接在已经开始的准备段，拒收负时间和同一释放重放。
    pub(in crate::jobs) fn accepts(
        &self,
        r: &CharacterRuntime,
        state: CharacterState,
        args: &[i32],
    ) -> bool {
        let id = match (state.job::<FighterState>(), args) {
            (Some(ShoulderTackle), [TACKLE_READY, TACKLE]) if !self.ready => TACKLE,
            (Some(ShoulderTackle), [TACKLE_RELEASE, t])
                if self.ready && GetState(&r.action) == state && *t >= 0 =>
            {
                TACKLE
            }
            (Some(PunchAfterReturn), []) => NECK,
            _ => return false,
        };
        GetSkillLevel(&r.skills, id) > 0
    }

    /// 6F07D6 直接跳到第三个动作帧。6F085C、6F089A 对伤害加成和速度各做一次 43F720。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        e: ActionEntryRequest,
        m: &mut SkillModifierChain,
        effects: &mut PlayerEffects,
    ) -> Result<()> {
        let neck = e.state.job::<FighterState>() == Some(PunchAfterReturn);
        let id = if neck { NECK } else { TACKLE };
        let release = matches!(e.arguments.as_slice(), [TACKLE_RELEASE, _]);
        let speed = GetVelocity(&r.physics, 0).abs() as i32;
        basic::begin_extra(
            r,
            if neck { 55 } else { 17 },
            if neck {
                Some(self.neck)
            } else {
                release.then_some(self.tackle)
            },
        )?;
        r.action.current_attack_skill = id;
        r.movement
            .SetStaticSpeedInfo([RateSource::Attack as i32; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        let s = GetSkill(&r.skills, id)
            .filter(|s| s.level > 0)
            .context("missing grappler strike")?;
        self.hits = 0;
        self.trail_clock = 0;
        self.bodies.clear();
        self.elapsed = None;
        if neck {
            SetCurrentAttackBonusRate(
                &mut r.resources.motions.attack,
                GetAttackBonusRate(s, 2, Some(m)) - 100,
            );
            basic::directions(r, [MovementDirection::Stopped; 2])?;
            r.resources.play("FT_NECK_SNAP");
            r.resources.play("DSTRAIGHT");
        } else if release {
            let elapsed = e.arguments[1];
            self.elapsed = Some(elapsed);
            let (bonus, full) = ChargeTime::resolve_fixed(
                self.limit,
                elapsed,
                GetAttackBonusRate(s, 0, Some(m)) - 100,
                GetAttackBonusRate(s, 1, Some(m)) - 100,
            )?;
            let (velocity, _) = ChargeTime::resolve_fixed(
                self.limit,
                elapsed,
                GetIntData(s, 2, Some(m)),
                GetIntData(s, 3, Some(m)),
            )?;
            let accel = GetIntData(s, 4, Some(m));
            SetCurrentAttackBonusRate(&mut r.resources.motions.attack, bonus);
            self.ready = false;
            self.armor = full;
            basic::decelerate(r, 0, velocity, accel)?;
            basic::directions(r, [GetDirection(&r.resources), MovementDirection::Stopped])?;
            r.resources.play("FT_TK");
            r.resources.play("QUICK_MOTION_02");
        } else {
            self.limit = GetIntData(s, 0, Some(m));
            self.ready = true;
            let accel = if speed != 0 {
                GetIntData(s, 1, Some(m))
            } else {
                0
            };
            basic::decelerate(r, 0, speed, accel)?;
            basic::directions(r, [GetDirection(&r.resources), MovementDirection::Stopped])?;
            r.resources.play("FT_TK_READY");
        }
        basic::finish_motion(r, e)?;
        if release {
            r.resources.motions.seek_frame(2, r.resources.now_ms)?;
            if self.armor {
                SetCustomDamageType(&mut r.resources.motions, Some(1), r.resources.now_ms)?;
            }
        }
        if neck || release {
            let layer = self.layer + usize::from(neck);
            effects.attach_melee_range(r, 1., [0; 2], layer..layer + 1)?;
        }
        Ok(())
    }

    /// 6E0B17…6E0B88 仅在有效接触后打开连续抓取，6E0B95 从第二次接触起追加声音。
    pub(in crate::jobs) fn hit(&mut self, r: &mut CharacterRuntime, stuck: bool) -> Result<()> {
        if stuck || self.ready || GetState(&r.action).job::<FighterState>() != Some(ShoulderTackle)
        {
            return Ok(());
        }
        for id in [
            skill_id::SUPLEX,
            skill_id::THROW,
            skill_id::SPIRE,
            skill_id::TYPHOON,
            skill_id::ELBOW,
            skill_id::CYCLONE,
        ] {
            if let Some(skill) = r.skills.skills.get_mut(&id) {
                skill.setCommandEnable(true, &mut r.checker)?;
            }
        }
        if self.hits == 1 {
            r.resources.play("R_FT_PAM_BREAST");
        }
        self.hits += 1;
        Ok(())
    }

    /// 6E8AAE、6E8AF2 选择 4DFB40 的第 4 组。满蓄按状态时钟往复变色，受击冻结不另计时间。
    pub(in crate::jobs) fn update_effects(
        &mut self,
        r: &mut CharacterRuntime,
        w: &mut ObjectWorld,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        if crate::global::state::GetPauseType(&r.movement) == PauseKind::Full {
            return Ok(());
        }
        if self.elapsed.is_some() {
            super::trail(r, w, &mut self.trail_clock, 20., 200, 20);
        } else if self.ready
            && r.resources
                .motions
                .motion_snapshot()
                .is_some_and(|s| GetCurrentFrameIndex(&s) == 1)
        {
            let full = Self::elapsed(&r.resources) >= self.limit;
            if self.charge_layer != Some(full) {
                fx.melee_charge_group(r, self.layer + 2, Some(full), [11, -39])?;
                self.charge_layer = Some(full);
            }
            if full {
                let ms = ChargeTime::elapsed(&r.resources);
                let phase = crate::animation::triangle_phase(ms.max(0) as u64, 100)? as i32;
                let c = GetUniformVelocity(255., 220., phase, 100) as u8;
                fx.motion_color = Some([255, c, c, 255]);
            }
        }
        Ok(())
    }

    /// 6E0A08 创建独立的接触图形，换动作时不重复安装攻击框。
    pub(in crate::jobs) fn contact(
        &self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        bounds: crate::collision::CollisionBox,
        y: i32,
    ) -> Result<()> {
        if !self.ready && GetState(&r.action).job::<FighterState>() == Some(ShoulderTackle) {
            let [x, _, z] = bounds.center();
            world.effects.push(self.contact.CreateDrawOnlyObject(
                r.resources.now_ms,
                [x, y, z],
                GetDirection(&r.resources) != MovementDirection::Right,
            )?);
        }
        Ok(())
    }

    /// 6E8A34 停住准备帧。6EBFB3、6EB02F 只由施放端检查收尾。
    pub(in crate::jobs) fn advance(&mut self, r: &mut CharacterRuntime) -> Result<()> {
        self.locks
            .retain(|_, v| !r.hp.dead && r.resources.now_ms.wrapping_sub(v.until) < 0);
        if !Self::handles(GetState(&r.action)) || crate::global::state::GetPauseType(&r.movement) == PauseKind::Full {
            return Ok(());
        }
        let Some(s) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        if self.ready && GetCurrentFrameIndex(&s) == 1 {
            r.resources.motions.set_paused(true, r.resources.now_ms)?;
        } else if s.finished && IsMyControlObject(r) {
            AddSetStatePacketActiveObject(&mut r.queue, CharacterState::Standing, vec![], 0, true);
        }
        Ok(())
    }

    /// 6ED5B7 关准备音效和暂停，只有满蓄释放安装的霸体需要在此撤销。
    pub(in crate::jobs) fn leave(
        &mut self,
        r: &mut CharacterRuntime,
        next: CharacterState,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        if self.charge_layer.take().is_some() {
            fx.melee_charge_group(r, self.layer + 2, None, [0; 2])?;
            fx.motion_color = None;
        }
        if self.ready {
            r.resources.stop_sound_group(20);
            r.resources.motions.set_paused(false, r.resources.now_ms)?;
            if next != GetState(&r.action) {
                self.ready = false;
            }
        }
        if self.armor {
            SetCustomDamageType(&mut r.resources.motions, None, r.resources.now_ms)?;
            self.armor = false;
        }
        self.elapsed = None;
        self.bodies.clear();
        Ok(())
    }
}

use crate::{
    character::grab::Suspension, combat::target_kind::TargetKind, jobs::player::PlayerCharacter,
};
use dnf_protocol::peer::SkillEffectPacket;
use std::sync::{Arc, OnceLock};

pub(in crate::jobs) struct Neck {
    until: i32,
    expected: [u8; 10],
    bonus: Arc<OnceLock<f32>>,
    suspension: Suspension,
}

impl Neck {
    /// 6E28FF 经 648810、5B9200 暂时维持受体位置与转身，收到 1A 才能在观察端生效。
    pub(in crate::jobs) fn hold(&self) -> Option<Suspension> {
        self.bonus.get().map(|_| self.suspension)
    }

    /// 两端使用相同的十字节数据。重复通知不得续时，异常浮点也不能改变受体属性。
    fn confirm(&self, data: [u8; 10]) -> bool {
        data == self.expected
            && self
                .bonus
                .set(f32::from_le_bytes(data[4..8].try_into().unwrap()))
                .is_ok()
    }
}

impl super::super::Fighter {
    /// 6E0900…6E09B6 按本次释放时长取身体伤害。控制端在首次碰到目标时登记 48028。
    #[allow(non_snake_case)]
    fn onAttack_ShoulderTackle(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        world: &mut ObjectWorld,
        id: [u16; 2],
    ) -> Result<()> {
        let Some(t) = self.grappler.elapsed else {
            return Ok(());
        };
        let key = crate::global::network::GetObjectId(id);
        if self.grappler.bodies.contains_key(&key) {
            return Ok(());
        }
        let s = GetSkill(&r.skills, TACKLE).context("missing ShoulderTackle skill")?;
        let (damage, _) = ChargeTime::resolve_fixed(
            self.grappler.limit,
            t,
            GetPower(s, 2, Some(m)),
            GetPower(s, 3, Some(m)),
        )?;
        self.grappler.bodies.insert(key, damage);
        if IsMyControlObject(r) {
            self.suplex
                .holds
                .tackle_body(r, world, key, damage, None)?;
        }
        Ok(())
    }
}

impl PlayerCharacter {
    /// 6E08DB、6E08E5、6E08F8 在确认击飞前排除霸体、防御和缺少倒地动作的受体。
    pub(crate) fn tackle_active(&self) -> bool {
        GetState(&self.runtime.action).job::<FighterState>() == Some(ShoulderTackle)
            && self
                .profession.fighter()
                .is_some_and(|f| f.grappler.elapsed.is_some())
    }

    /// 6E0900…6E09B6 以释放时长插值两列身体伤害。飞行中的 48028 不依赖施放者的后续动作。
    pub(crate) fn tackle_body(&mut self, id: [u16; 2]) -> Result<()> {
        let Some(f) = self.profession.fighter_mut() else {
            return Ok(());
        };
        f.onAttack_ShoulderTackle(
            &self.runtime, &mut self.skill_environment.modifier, &mut self.objects, id,
        )
    }

    /// 命中消费者只向已装载的格斗家询问当前动作。
    pub(crate) fn neck_active(&self) -> bool {
        self.profession.fighter().is_some_and(|f| f.grappler.neck_active(&self.runtime))
    }

    /// 角色与怪物先按相应受体的条件过滤，再交付同一接触。
    pub(crate) fn neck_contact(
        &mut self,
        id: [u16; 2],
        pos: [i32; 3],
        height: i32,
        kind: TargetKind,
        fixture: bool,
        hurt: bool,
        facing: MovementDirection,
        damage: &mut crate::character::damage::DamageRuntime,
    ) -> Result<()> {
        let Some(f) = self.profession.fighter_mut() else { return Ok(()) };
        f.grappler.onAttack_PunchAfterReturn(
            &self.runtime, &mut self.skill_environment.modifier, &mut self.objects,
            id, pos, height, kind, fixture, hurt, facing, damage,
        )
    }

    /// 客户端与回放仍由原角色接收十字节 1Ah，动作受理一次。
    pub fn receive_neck(&mut self, p: SkillEffectPacket<10>) -> bool {
        self.profession.fighter().is_some_and(|f| f.grappler.onChangeSkillEffect_PunchAfterReturn(&self.runtime, p))
    }
}

#[allow(non_snake_case)]
impl Strikes {
    /// 6E129E 只处理状态 52 的本体攻击。
    fn neck_active(&self, r:&CharacterRuntime) -> bool {
        GetState(&r.action).job::<FighterState>() == Some(PunchAfterReturn)
    }

    /// 6E13E2 的受体图形先于 6E14AC 状态门。6E1508 按受体分类修正持续时间。
    fn onAttack_PunchAfterReturn(
        &mut self,
        r:&CharacterRuntime,
        m:&mut SkillModifierChain,
        w:&mut ObjectWorld,
        id: [u16; 2],
        pos: [i32; 3],
        height: i32,
        kind: TargetKind,
        fixture: bool,
        hurt: bool,
        facing: MovementDirection,
        damage: &mut crate::character::damage::DamageRuntime,
    ) -> Result<()> {
        if !self.neck_active(r) {
            return Ok(());
        }
        let Some(owner) = r.network_identity else {
            return Ok(());
        };
        if owner == id || r.hp.dead {
            return Ok(());
        }
        let skill = GetSkill(&r.skills, NECK).context("missing PunchAfterReturn skill")?;
        let now = r.resources.now_ms;
        let mut layer = self.snap.CreateDrawOnlyObject(
            now,
            [pos[0], pos[1], height / 2],
            GetDirection(&r.resources) == MovementDirection::Right,
        )?;
        layer.scale = crate::random::interpolate_range(1., 4.5, height - 100, 150) as f32;
        w.effects.push(layer);
        if hurt || self.locks.contains_key(&id) {
            return Ok(());
        }
        let mut ms = GetLevelData(skill, 1, skill.level, Some(m));
        let column = match kind {
            TargetKind::Boss | TargetKind::Hell => Some(1),
            TargetKind::Special => Some(0),
            TargetKind::HumanArmor => Some(2),
            _ => None,
        };
        if let Some(i) = column {
            ms = ms.wrapping_mul(GetIntData(skill, i, Some(m))) / 100;
        }
        let value = GetLevelData(skill, 0, skill.level, Some(m)) as f32 * 0.1;
        let mut data = [0; 10];
        data[..2].copy_from_slice(&id[0].to_le_bytes());
        data[2..4].copy_from_slice(&id[1].to_le_bytes());
        data[4..8].copy_from_slice(&value.to_le_bytes());
        data[8..].copy_from_slice(&(ms as u16).to_le_bytes());
        let lock = Neck {
            until: now.wrapping_add(ms),
            expected: data,
            bonus: Default::default(),
            suspension: Suspension {
                origin: pos,
                position: pos,
                facing: if fixture {
                    facing
                } else {
                    GetDirection(&r.resources)
                },
                impulse: Some([100, 100]),
                shakeable: false,
                protect_target: false,
                attached_at: None,
            },
        };
        damage.critical_vulnerability = Arc::downgrade(&lock.bonus);
        if IsMyControlObject(r) {
            lock.confirm(data);
            w.contact_messages.push(
                SkillEffectPacket {
                    identity: owner,
                    skill: NECK as u8,
                    data,
                }
                .message(),
            );
        }
        self.locks.insert(id, lock);
        Ok(())
    }

    /// 6E2796 只确认此前由同一次非 STUCK 命中登记的受体。
    fn onChangeSkillEffect_PunchAfterReturn(&self, r: &CharacterRuntime, p: SkillEffectPacket<10>) -> bool {
        if IsMyControlObject(r)
            || r.hp.dead
            || r.network_identity != Some(p.identity)
            || p.skill != NECK as u8
        {
            return false;
        }
        let id = [
            u16::from_le_bytes([p.data[0], p.data[1]]),
            u16::from_le_bytes([p.data[2], p.data[3]]),
        ];
        self.locks.get(&id)
            .is_some_and(|n| n.confirm(p.data))
    }
}
