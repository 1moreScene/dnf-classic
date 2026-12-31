//! 724086、71EB6D。散弹枪由角色状态发一枚独立的 CNCrossShoot，附层不产生子弹。
use crate::passive_object::{ROSE_MANAGER, ROSE_LAST};
use crate::character::casting::args as cast_arg;
use crate::global::skill::GetSkillLevel;
use crate::character::movement_control::RateSource;
use crate::global::animation::{GetCurrentAnimation, GetCurrentFrameIndex, GetFrameStartTime};
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetLevelData, GetSkill};
use crate::global::state::AddSetStatePacketActiveObject;
use super::{Gunner, GunnerState};
use crate::{
    character::{
        StateRequestQueue,
        action_entry::{ActionEntryRequest, CommonActionState},
        actions::CommonActionControl,
        charge::ChargeTime,
        movement::MovementDirection as Direction,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        skill_control::PlayerSkillControl,
        state::{CharacterState, PauseKind},
    },
    jobs::{
        basic,
        player::{EffectAnimation, PlayerCharacter, PlayerEffects},
    },
    particle_scene::{GraphicSource, ParticleScene},
    passive_object::{EffectClip, ObjectDefinition, ObjectWorld},
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::{StationaryObjectPacket, passive_network};
use dnf_pvf::Archive;
use std::sync::Arc;
mod black_rose;

pub(in crate::jobs) use crate::jobs::constants::gunner::BLACK_ROSE as ROSE;
pub(super) use crate::jobs::constants::gunner::CROSS_SHOOT as CROSS;
const BULLET: u16 = 22253;

#[cfg(test)]
#[path = "squad_test.rs"]
mod tests;

/// 71EB8E…71ECA2 只在散弹枪出手时读取一次位置及技能，接收相位落后时仍按该次发射核对。
struct CrossShot {
    head: StationaryObjectPacket<0>,
    bytes: Vec<u8>,
}

pub(in crate::jobs) struct Squad {
    expected: Option<CrossShot>,
    rose: Option<black_rose::Rose>,
    female: bool,
    first: usize,
    shell: Arc<GraphicSource>,
    bullet: Arc<ObjectDefinition>,
    finish: i32,
    fired: bool,
    received: bool,
}

impl Squad {
    /// 71164B 的额外动作 35、层一至四和 4B07E0 读取的图形粒子。711762 由职业选择身体层。
    pub(in crate::jobs) fn load(
        a: &Archive,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        female: bool,
    ) -> Result<Self> {
        let now = r.resources.now_ms;
        r.resources.motions.load_extra(a, 35, now)?;
        let first = fx.animations.len();
        for (layer, path) in [
            (
                1,
                if female {
                    "character/gunner/effect/animation/crossshoot/atbody.ani"
                } else {
                    "character/gunner/effect/animation/crossshoot/body.ani"
                },
            ),
            (2, "character/gunner/effect/animation/crossshoot/gun.ani"),
            (
                3,
                "character/gunner/effect/animation/crossshoot/gunbreak.ani",
            ),
            (4, "character/gunner/effect/animation/crossshoot/shoot.ani"),
        ] {
            fx.animations.push(EffectAnimation::cached(a, path, layer, now)?);
        }
        Ok(Self {
            expected: None,
            rose: None,
            female,
            first,
            shell: crate::global::particle::CreateParticleCreater(a, "character/gunner/effect/particle/crossshot.ptl")?,
            bullet: Arc::new(ObjectDefinition::load(a, BULLET.into())?),
            finish: 0,
            fired: false,
            received: false,
        })
    }
    /// 技能重装时保留已在场队伍，觉醒后允许单独装入 70。
    pub(in crate::jobs) fn learn(
        &mut self,
        a: &Archive,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        if self.rose.is_none() && r.skills.skills.contains_key(&ROSE) {
            self.rose = Some(black_rose::Rose::load(a, r, fx)?);
        }
        Ok(())
    }
    /// 角色切换地图时，撤销尚未完成的角色动作并清除旧场景 15 的接收资格。
    pub(in crate::jobs) fn clear_room(&mut self, r: &CharacterRuntime) -> bool {
        if let Some(rose) = &mut self.rose {
            rose.clear_room();
        }
        self.expected = None;
        self.received = true;
        matches!(
            GetState(&r.action).job::<GunnerState>(),
            Some(GunnerState::CrossShoot | GunnerState::BlackRose)
        ) || r.casting.is_some_and(|c| c.skill == ROSE)
    }
    /// 724086 的普通攻击取消资格由 6FD898 的被动 90 经技能允许表提供。
    pub(in crate::jobs) fn process(
        &mut self,
        c: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        world: &ObjectWorld,
    ) -> Result<bool> {
        if !basic::ground_skill_allowed(c) {
            return Ok(false);
        }
        if let Some(rose) = &self.rose
            && rose.process(c, input, queue, world)?
        {
            return Ok(true);
        }
        basic::request_skill(
            input,
            queue,
            CROSS,
            CharacterState::for_job(GunnerState::CrossShoot),
            &[],
        )
    }
    /// 70C384 离开动作只撤角色附层，已经交给场景的粒子和伤害物件继续自己的时钟。
    pub(in crate::jobs) fn leave(&mut self, r: &CharacterRuntime, fx: &mut PlayerEffects) {
        if let Some(rose) = &mut self.rose {
            rose.leave(r, fx);
        }
        if GetState(&r.action).job::<GunnerState>() == Some(GunnerState::CrossShoot) {
            for layer in &mut fx.animations[self.first..self.first + 4] {
                layer.attached = false;
            }
        }
    }
    /// 723C17 使用已学技能的两段时长。散弹枪单独装载时没有黑玫瑰资源。
    pub(super) fn validate_rose(
        &self, r: &CharacterRuntime, args: &[i32], m: &mut SkillModifierChain,
    ) -> Result<()> {
        ensure!(self.rose.is_some(), "missing BlackRose resources");
        if args != [cast_arg::CASTING] {
            let skill = GetSkill(&r.skills, ROSE)
                .filter(|s| s.level > 0)
                .context("missing BlackRose")?;
            ensure!(args == black_rose::Rose::arguments(skill, m), "invalid BlackRose preparation");
        }
        Ok(())
    }

    /// 普通施法完成后才投掷玫瑰，集中命令仍保留独立状态入口。
    pub(super) fn enter_rose(
        &mut self, r: &mut CharacterRuntime, cast: crate::character::casting::Casting,
        m: &mut SkillModifierChain, fx: &mut PlayerEffects, world: &mut ObjectWorld,
    ) -> Result<()> {
        self.rose.as_mut().context("missing BlackRose resources")?.enter_cast(r, cast, m, fx, world)
    }

    /// 7116CE 使用当前枪型的拔枪速度；收招另用 702FB0，不能用主体结束替代。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        gun: &Gunner,
        world: &mut ObjectWorld,
    ) -> Result<bool> {
        if let Some(rose) = &mut self.rose
            && rose.enter(r, &entry, world)?
        {
            return Ok(true);
        }
        if entry.state.job::<GunnerState>() != Some(GunnerState::CrossShoot) {
            return Ok(false);
        }
        ensure!(
            entry.arguments.is_empty() && GetSkillLevel(&r.skills, CROSS) > 0,
            "invalid CrossShoot entry"
        );
        basic::begin_extra(r, 35, None)?;
        r.action.current_attack_skill = CROSS;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        basic::directions(r, [Direction::Stopped; 2])?;
        let draw = gun.draw_rate(r);
        r.movement.SetStaticSpeedInfo([RateSource::Fixed as i32, RateSource::Fixed as i32],
            [1000, draw],
            [1.; 2],
            &mut r.physics,
            &mut r.resources,
        )?;
        basic::finish_motion(r, entry)?;
        let recovery = GetIntData(&r.skills.skills[&CROSS], 0, Some(m)).wrapping_mul(1000)
            / gun.reload_rate(r, m);
        self.finish = GetFrameStartTime(
            GetCurrentAnimation(&r.resources.motions)
                .context("missing CrossShoot motion")?
                .1,
            3,
        ) + recovery;
        self.fired = false;
        self.expected = None;
        self.received = false;
        PlayerEffects::start(
            &mut fx.animations[self.first..self.first + 4],
            r,
            1.,
            0,
            [0; 2],
        )?;
        Ok(true)
    }
    /// 71EB8E → 6FE330 按实际出手朝向把相对坐标转换到世界。
    fn muzzle(&self, r: &CharacterRuntime) -> ([i32; 3], bool) {
        let right = GetDirection(&r.resources) == Direction::Right;
        let [x, y, z] = r.position();
        (
            [
                x + if right { 65 } else { -65 },
                y,
                z + if self.female { 94 } else { 115 },
            ],
            right,
        )
    }
    /// 71EBE9…71ECA2 按 WORD、WORD、BYTE、WORD 传入距离、近距加成、次数及硬直。
    fn cross_data(r: &CharacterRuntime, m: &mut SkillModifierChain) -> Result<(i32, Vec<u8>)> {
        let s = GetSkill(&r.skills, CROSS)
            .filter(|s| s.level > 0)
            .context("missing CrossShoot skill")?;
        let mut bytes = Vec::with_capacity(7);
        for column in [1, 2] {
            bytes.extend_from_slice(&(GetIntData(s, column, Some(m)) as u16).to_le_bytes());
        }
        bytes.push(GetIntData(s, 3, Some(m)) as u8);
        bytes.extend_from_slice(&(GetLevelData(s, 1, s.level, Some(m)) as u16).to_le_bytes());
        Ok((GetAttackBonusRate(s, 0, Some(m)) - 100, bytes))
    }
    /// 71EB8E…71ECA2 创建和接收共用同一组发射参数。944FC0 以 15h 携带的坐标放置实例。
    fn cross_shot(&self, r: &CharacterRuntime, m: &mut SkillModifierChain) -> Result<CrossShot> {
        let (parameter, bytes) = Self::cross_data(r, m)?;
        let (position, right) = self.muzzle(r);
        Ok(CrossShot {
            head: StationaryObjectPacket {
                owner: r.network_identity,
                identity: [u16::MAX; 2],
                index: BULLET,
                parameter,
                position: position.map(|x| x as i16),
                direction: right.into(),
                data: [],
            },
            bytes,
        })
    }

    /// 71EB6D 只在第一次到达第 3 帧处理。跨越开火和收招的长帧也先创建再退出。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        world: &mut ObjectWorld,
        particles: &mut ParticleScene,
        fx: &mut PlayerEffects,
        gun: &Gunner,
    ) -> Result<()> {
        if let Some(rose) = &mut self.rose {
            rose.advance(r, world, fx, gun)?;
        }
        if GetState(&r.action).job::<GunnerState>() != Some(GunnerState::CrossShoot)
            || crate::global::state::GetPauseType(&r.movement) == PauseKind::Full
        {
            return Ok(());
        }
        let now = r.resources.now_ms;
        if !self.fired
            && r.resources
                .motions
                .motion_snapshot()
                .is_some_and(|s| GetCurrentFrameIndex(&s) >= 3)
        {
            let (position, right) = self.muzzle(r);
            if IsMyControlObject(r) {
                let shot = self.cross_shot(r, m)?;
                crate::global::projectile::SendCreatePassiveObjectPacketPos(world, self.bullet.clone(), shot.head, shot.bytes, now, true)?;
            } else if !self.received {
                self.expected = Some(self.cross_shot(r, m)?);
            }
            r.resources.play("CROSS_SHOT");
            particles.emit_at(&self.shell, position, right, now)?;
            self.fired = true;
        }
        if IsMyControlObject(r) && ChargeTime::elapsed(&r.resources) >= self.finish {
            AddSetStatePacketActiveObject(&mut r.queue, CharacterState::Standing, vec![], 0, true);
        }
        Ok(())
    }
}

impl PlayerCharacter {
    /// 944F0D 的运动包仅允许当前席位创建，先校验去重再由管理者核对成员与发射参数。
    pub fn receive_rose_projectile(
        &mut self,
        p: dnf_protocol::peer::PassiveObjectPacket<dnf_protocol::peer::ParticleMovement>,
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        if IsMyControlObject(&self.runtime)
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || self
                .objects
                .instances
                .iter()
                .any(|o| o.network_identity() == Some(p.identity))
        {
            return Ok(false);
        }
        self.objects.receive_rose_emit(p, now)
    }
    /// 94500B 接收方从当前施放者的技能数据复核，不为同一次动作重放 15。
    pub fn receive_spitfire_stationary(&mut self, body: &[u8], seat: u8, now: i32) -> Result<bool> {
        let (p, data) = StationaryObjectPacket::<0>::decode_stationary_data(body)?;
        let Some(s) = &mut self.gunner_actions.spitfire_squad else {
            return Ok(false);
        };
        s.receive_stationary(
            &self.runtime,
            &mut self.skill_environment.modifier,
            &mut self.objects,
            (p, data),
            seat,
            now,
        )
    }
}

impl Squad {
    /// 94500B 战队与散弹枪共用来源验证。散弹枪允许同次出手的提前通知，核验完成才撤销快照。
    fn receive_stationary(
        &mut self,
        r: &CharacterRuntime,
        modifier: &mut SkillModifierChain,
        world: &mut ObjectWorld,
        (p, data): (StationaryObjectPacket<0>, &[u8]),
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        if IsMyControlObject(r)
            || r.hp.dead
            || p.owner.is_none()
            || p.owner != r.network_identity
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || world
                .instances
                .iter()
                .any(|o| o.network_identity() == Some(p.identity))
        {
            return Ok(false);
        }
        if (ROSE_MANAGER..=ROSE_LAST).contains(&p.index) {
            if let Some(rose) = &mut self.rose {
                return rose.receive(world, p, data, now);
            }
            return Ok(false);
        }
        if p.index != BULLET
            || self.received
            || GetState(&r.action).job::<GunnerState>() != Some(GunnerState::CrossShoot)
        {
            return Ok(false);
        }
        // 同批 05h 和 15h 可能先于观察席的动作推进。通过验证后不再采样第二次。
        let early;
        let shot = if let Some(shot) = &self.expected {
            shot
        } else {
            early = self.cross_shot(r, modifier)?;
            &early
        };
        if !p.matches_creation(&shot.head) || data != shot.bytes.as_slice() {
            return Ok(false);
        }
        crate::global::projectile::SendCreatePassiveObjectPacketPos(world, self.bullet.clone(), p, data.to_vec(), now, false)?;
        self.expected = None;
        self.received = true;
        Ok(true)
    }
}
