//! 70DBDD、70DDF3 的踏射和钉刺射。试探、抓取与每次射击分别经过角色状态和被动对象创建。
use crate::character::movement_control::RateSource;
use crate::global::animation::{
    GetAniFrameNumber, GetAnimationFrameIndex, GetCurrentAnimation, GetCurrentFrameIndex,
};
use crate::global::attack::GetCurrentAttackBonusRate;
use crate::global::object::{GetDirection, GetObjectWeight, GetState, GetZPos, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetPower, GetSkill, GetSkillLevel};
use crate::global::state::AddSetStatePacketActiveObject;
use super::{Gunner, GunnerState};
use crate::{
    character::{
        StateRequest,
        action_entry::{ActionEntryRequest, ActionMotion, CommonActionState},
        motion_player::AttackSelection,
        movement::MovementDirection,
        runtime::{CharacterRuntime, DefenseEvent},
        state::{CharacterState, PauseKind},
        weapon::{GunnerWeapon, WeaponSubType},
    },
    jobs::{
        basic,
        player::{EffectAnimation, FollowingEffect, PlayerEffects},
    },
    particle::Emitter,
    particle_scene::ParticleScene,
    passive_object::{
        EffectClip, ObjectDefinition, ObjectSpawn, ObjectWorld, PassiveObject, StationaryCreation,
    },
    skill::SkillModifierChain,
    world::CNRDMap,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::{PassiveObjectPacket, StationaryObjectPacket};
use dnf_pvf::Archive;
use std::sync::Arc;

use crate::jobs::constants::gunner::PUNISHER as ID;
pub(super) const SHOCK: u16 = 22207;

mod discharge;

/// 22 的 05 形状男女共用。确认目标后男枪手踩踏，女枪手先滑行。
pub(in crate::jobs) const CAPTURE: i32 = 0;
const SHOOT: i32 = 1;
const RELEASE: i32 = 2;
mod spriggan;
#[cfg(test)]
#[path = "punisher_test.rs"]
mod tests;

#[derive(Default)]
enum Phase {
    #[default]
    Idle,
    Try(Option<u32>),
    Slide,
    Tread,
    Shoot,
    End,
}

pub(in crate::jobs) struct Punisher {
    spriggan: Option<spriggan::Spriggan>,
    discharge: discharge::Discharge,
    attack: u32,
    first: usize,
    flashes: Vec<EffectClip>,
    shock: Arc<ObjectDefinition>,
    phase: Phase,
    target: super::GrabShotTarget<u32>,
    shock_created: bool,
    pending_bullet: bool,
    count: i32,
    limit: i32,
    protect: i32,
    stepped: bool,
}

/// 67790B…677A65 追加原武器百分比后才以实际合计倍率归一化技能固定伤害。
pub(super) fn install_bullet(
    attack: &mut crate::attack::AttackInfo,
    r: &CharacterRuntime,
    modifier: &mut SkillModifierChain,
) -> Result<()> {
    let skill = GetSkill(&r.skills, ID).context("missing Punisher")?;
    let rate = GetCurrentAttackBonusRate(attack).wrapping_add(GetAttackBonusRate(
        skill,
        0,
        Some(modifier),
    ));
    basic::set_skill_damage(attack, rate, GetPower(skill, 2, Some(modifier)))
}

/// CNTrodden 5D4D20 按角色朝向定位。踩下的第 4 帧将目标置于地面之下一个单位。
fn point(r: &CharacterRuntime, frame: i32) -> [i32; 3] {
    let [x, y, _] = r.position();
    [
        x + if GetDirection(&r.resources) == MovementDirection::Right {
            60
        } else {
            -60
        },
        y - 1,
        if frame == 4 { crate::character::grab::GrabFrame::GROUND_CONTACT_Z } else { 0 },
    ]
}

impl Punisher {
    /// CHR 额外动作 12、13 和攻击 2。705F18 的方向三按五类枪械取独立的枪口动画。
    pub(in crate::jobs) fn load(
        a: &Archive,
        r: &mut CharacterRuntime,
        layers: &mut Vec<EffectAnimation>,
        female: bool,
    ) -> Result<Self> {
        let res = &mut r.resources;
        for motion in [12, 13] {
            res.motions.load_extra(a, motion, res.now_ms)?;
        }
        let attack = res
            .load_attack(a, AttackSelection::Extra(2))?
            .context("missing TryTread ATK")?;
        let first = layers.len();
        let paths: &[(i32, &str)] = if female {
            &[(1, "character/gunner/effect/animation/attrytread.ani")]
        } else {
            &[
                (1, "character/gunner/effect/animation/trytread.ani"),
                (-1, "character/gunner/effect/animation/treadshootdust1.ani"),
                (1, "character/gunner/effect/animation/treadshootdust2.ani"),
                (2, "character/gunner/effect/animation/tread.ani"),
            ]
        };
        for &(layer, path) in paths {
            layers.push(EffectAnimation::cached(a, path, layer, res.now_ms)?);
        }
        let flashes = if female {
            [
                "character/gunner/effect/animation/shooteffect/attreadrevolver.ani",
                "character/gunner/effect/animation/shooteffect/attreadautomatic.ani",
                "character/gunner/effect/animation/shooteffect/attreadmusket.ani",
                "character/gunner/effect/animation/shooteffect/attreadhandcannon.ani",
                "character/gunner/effect/animation/shooteffect/attreadbowgun.ani",
            ]
        } else {
            [
                "character/gunner/effect/animation/shooteffect/treadrevolver.ani",
                "character/gunner/effect/animation/shooteffect/treadautomatic.ani",
                "character/gunner/effect/animation/shooteffect/treadmusket.ani",
                "character/gunner/effect/animation/shooteffect/treadhandcannon.ani",
                "character/gunner/effect/animation/shooteffect/treadbowgun.ani",
            ]
        }
        .into_iter()
        .map(|p| EffectClip::load(a, p))
        .collect::<Result<_>>()?;
        Ok(Self {
            spriggan: female.then(|| spriggan::Spriggan::load(a)).transpose()?,
            discharge: discharge::Discharge::load(a)?,
            attack,
            first,
            flashes,
            shock: Arc::new(ObjectDefinition::load(a, SHOCK.into())?),
            phase: Phase::Idle,
            target: super::GrabShotTarget::Empty,
            shock_created: false,
            pending_bullet: false,
            count: 0,
            limit: 0,
            protect: 0,
            stepped: false,
        })
    }

    /// 普通形态的 21、22 由本模块接管。
    pub(in crate::jobs) fn handles(&self, state: CharacterState) -> bool {
        matches!(
            state.job::<GunnerState>(),
            Some(GunnerState::TryTread | GunnerState::TreadShoot)
        )
    }

    /// 70A4BD 仅第一次有效命中可以请求抓取。
    pub(in crate::jobs) fn trying(&self, r: &CharacterRuntime) -> bool {
        GetState(&r.action).job::<GunnerState>() == Some(GunnerState::TryTread)
            && matches!(self.phase, Phase::Try(None))
    }

    /// 控制端发优先级四的确认请求。远端只记录已验证的接触。
    pub(in crate::jobs) fn contact(&mut self, r: &mut CharacterRuntime, id: [u16; 2]) {
        let key = crate::global::network::GetObjectId(id);
        if self.trying(r)
            && (!IsMyControlObject(r)
                || r.queue.pending.is_none()
                    && AddSetStatePacketActiveObject(
                        &mut r.queue,
                        CharacterState::for_job(GunnerState::TreadShoot),
                        vec![CAPTURE, key as i32],
                        4,
                        true,
                    ))
        {
            self.phase = Phase::Try(Some(key));
        }
    }

    /// 决斗场先验证敌对关系和 13，再把收到的 22 绑定到同一名受体。
    pub(in crate::jobs) fn bind_peer(&mut self, r: &CharacterRuntime, key: u32) -> bool {
        if IsMyControlObject(r)
            || GetState(&r.action).job::<GunnerState>() != Some(GunnerState::TryTread)
        {
            return false;
        }
        if self.trying(r) {
            self.phase = Phase::Try(Some(key));
        }
        matches!(self.phase,Phase::Try(Some(id)) if id==key)
    }

    /// 在旧动作退出前校验分段，禁止重复起踩、越过试探或追加超过次数的射击。
    pub(in crate::jobs) fn accepts(&self, r: &CharacterRuntime, request: &StateRequest) -> bool {
        if GetSkillLevel(&r.skills, ID) <= 0 {
            return false;
        }
        if request.state.job::<GunnerState>() == Some(GunnerState::TryTread) {
            return request.arguments.is_empty();
        }
        match (&self.phase, request.arguments.as_slice()) {
            (Phase::Try(Some(a)), [CAPTURE, b]) => *a == *b as u32,
            (Phase::Slide | Phase::Tread | Phase::Shoot, [SHOOT]) => {
                self.count < self.limit && !self.pending_bullet && self.shot_target().is_some()
            }
            (Phase::Slide | Phase::Shoot | Phase::Tread, [RELEASE]) => true,
            _ => false,
        }
    }

    /// 70BCFC 在状态 22 内重入保留附着关系，打断或正常结束时撤回本次所有层。
    pub(in crate::jobs) fn leave(
        &mut self,
        r: &mut CharacterRuntime,
        state: CharacterState,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        if !self.handles(GetState(&r.action)) {
            return Ok(());
        }
        let female = self.spriggan.is_some();
        if female && matches!(self.phase, Phase::Slide | Phase::Tread) {
            // 70BCDC 恢复 71CC60 关闭的受击框，同状态换段也要恢复。
            r.damage_box_enabled = true;
        }
        if state.job::<GunnerState>() == Some(GunnerState::TreadShoot) {
            return Ok(());
        }
        if GetState(&r.action).job::<GunnerState>() == Some(GunnerState::TreadShoot) {
            // 70BD8A 男踏射离开状态 22 才查当前武器。女钉刺射在结束段入口已经收枪。
            if !female && state == CharacterState::Standing
                && let Some(kind) = r.resources.gunner_weapon
            {
                r.resources.play(super::shooting::sounds(kind).holster);
            }
            // 70BDCE → 70C304，保护计时独立于下一个状态。
            r.start_defense_event(DefenseEvent::DisableDamageBox, self.protect)?;
        }
        for e in &mut fx.animations[self.first..self.first + if female { 1 } else { 4 }] {
            e.attached = false;
        }
        self.phase = Phase::Idle;
        self.target = super::GrabShotTarget::Empty;
        self.pending_bullet = false;
        Ok(())
    }

    /// 70DDF3 切换动作时由 703070 取速率。女枪手确认命中先保留余下的滑行。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        mut entry: ActionEntryRequest,
        modifier: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
        gun: &Gunner,
        weapon: WeaponSubType,
        particles: &mut ParticleScene,
    ) -> Result<()> {
        let WeaponSubType::Gunner(kind) = weapon else {
            anyhow::bail!("missing gunner weapon")
        };
        let now = r.resources.now_ms;
        let start = entry.state.job::<GunnerState>() == Some(GunnerState::TryTread);
        let args = entry.arguments.clone();
        let female = self.spriggan.is_some();
        if start {
            basic::begin_motion(r, 12, self.attack)?;
            self.phase = Phase::Try(None);
            CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
            if let Some(at) = &self.spriggan {
                at.slide(r)?;
            } else {
                basic::directions(r, [MovementDirection::Stopped; 2])?;
            }
            r.movement
                .SetStaticSpeedInfo([RateSource::Fixed as i32, RateSource::JumpAttack as i32], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        } else if let Some(at) = &mut self.spriggan
            && matches!(args.as_slice(), [CAPTURE, _])
        {
            // 70DE91 清除公共重播参数，70DEAB 标记当前帧声音已经播放。
            basic::begin_extra(r, 12, None)?;
            entry.reset_body_motion = false;
            at.bind(r);
        } else {
            basic::begin_extra(r, 13, None)?;
            CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
            basic::directions(r, [MovementDirection::Stopped; 2])?;
            let mut rate = gun.draw_rate(r);
            let skill = &r.skills.skills[&ID];
            if args == [SHOOT] {
                let base = GetIntData(skill, 0, None);
                self.limit = GetIntData(skill, 0, Some(modifier));
                if self.limit > base && base > 0 {
                    rate = rate.wrapping_mul(self.limit) / base;
                }
            }
            r.movement.SetStaticSpeedInfo([RateSource::Fixed as i32, RateSource::Fixed as i32],
                [1000, rate],
                [1.; 2],
                &mut r.physics,
                &mut r.resources,
            )?;
        }
        basic::finish_motion(r, entry)?;
        match args.as_slice() {
            [] => {
                r.resources.play("PUNISHER_SWING");
                PlayerEffects::start(
                    &mut fx.animations[self.first..=self.first],
                    r,
                    1.,
                    0,
                    [0; 2],
                )?;
            }
            &[CAPTURE, key] => {
                self.phase = if female { Phase::Slide } else { Phase::Tread };
                self.target = super::GrabShotTarget::Held(key as u32);
                self.stepped = false;
                self.shock_created = false;
                self.count = 0;
                self.protect = GetIntData(&r.skills.skills[&ID], 1, Some(modifier));
                self.limit = GetIntData(&r.skills.skills[&ID], 0, Some(modifier));
                if female {
                    return Ok(());
                }
                PlayerEffects::start(
                    &mut fx.animations[self.first + 1..self.first + 4],
                    r,
                    1.,
                    0,
                    [0; 2],
                )?;
                r.resources.sound_at_frame_with(6, super::shooting::draw_sound);
            }
            [SHOOT] => {
                self.phase = Phase::Shoot;
                self.count += 1;
                r.resources
                    .motions
                    .seek_frame(if female { 2 } else { 9 }, now)?;
                let flash = &self.flashes[kind.index()];
                let right = GetDirection(&r.resources) == MovementDirection::Right;
                let mut animation = flash.start(now)?;
                animation.setSpeedRate(r.resources.animation_percent, now)?;
                fx.following.push(FollowingEffect {
                    // 705FC9 → 728EE0 在本发扣除银弹之前取得变化值。
                    variation: [0, super::ammo::variation(r)],
                    path: flash.path.into(),
                    animation,
                    mirrored: !right,
                    offset: [0; 3],
                });
                r.resources.play(&gun.info.strings[3]);
                self.pending_bullet = !IsMyControlObject(r);
                if IsMyControlObject(r) {
                    let source = &gun.emitters[0];
                    let first = world.instances.len();
                    let pos = r.position().map(|v| v as f32);
                    source.emit(&mut Emitter::new(now), world, now, pos, right, || {
                        r.damage.random_value()
                    })?;
                    for o in &mut world.instances[first..] {
                        self.install(r, modifier, gun, o)?;
                        if let Some(owner) = r.network_identity {
                            source.register_emission(o, owner)?;
                        }
                    }
                }
                self.discharge.emit(r, kind, female, particles)?;
                if let Some(at) = &mut self.spriggan {
                    at.shoot(r)?;
                    if self.count == 1 {
                        r.resources.play(super::shooting::sounds(kind).draw);
                    }
                }
            }
            [RELEASE] => {
                self.phase = Phase::End;
                self.pending_bullet = false;
                r.resources
                    .motions
                    .seek_frame(if female { 4 } else { 13 }, now)?;
                if let Some(at) = &self.spriggan {
                    at.descend(r)?;
                    r.resources.play(super::shooting::sounds(kind).holster);
                }
            }
            _ => anyhow::bail!("invalid Punisher state"),
        }
        Ok(())
    }

    /// 6761A6 隐藏弹体，678454 指定被踩住的目标。方向三不再产生普通的撞地或撞墙反馈。
    fn install(
        &self,
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
        gun: &Gunner,
        o: &mut PassiveObject,
    ) -> Result<()> {
        let key = self.shot_target().context("missing tread target")?;
        gun.install_shot(o, r, modifier, 3, Some(ID), false)?;
        o.animation = None;
        o.collision = None;
        // 67662A…67665F 写入 +8A0，679DCB 由普通或银弹手弩箭尾读取。
        o.gunner_rotation = Some(if self.spriggan.is_some() {
            -0.785
        } else {
            -1.04
        });
        let [x, y, z] = self
            .spriggan
            .as_ref()
            .map_or_else(|| point(r, 9), |at| at.anchor);
        let offset = if self.spriggan.is_some() { 10 } else { 34 };
        let x = x + if GetDirection(&r.resources) == MovementDirection::Right {
            offset
        } else {
            -offset
        };
        o.bind_single_contact(
            crate::character::grab::Grab::target_identity(key as i32),
            crate::global::attack::GetActObjectOffsetBoundRect([x, y, z], [0, 0, 16]),
            [1, 1],
        );
        Ok(())
    }

    /// 远端仅消费本次 22[1] 对应的武器 PTL，15 不再创建另一份本机判交。
    pub(in crate::jobs) fn receive_bullet(
        &mut self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        gun: &Gunner,
        p: PassiveObjectPacket,
    ) -> Result<()> {
        ensure!(
            !r.controlling && self.pending_bullet && r.network_identity == Some(p.owner),
            "unexpected tread bullet"
        );
        let o = gun.emitters[0].receive_emission(world, r.resources.now_ms, p)?;
        self.install(r, modifier, gun, o)?;
        self.pending_bullet = false;
        Ok(())
    }

    /// 684C00、684C70 的固定攻击与排除名单都属于本次 22207，和抓取关系分开回收。
    fn shock(
        &mut self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        damage: i32,
        position: [i32; 3],
        right: bool,
        identity: Option<[u16; 2]>,
    ) -> Result<()> {
        let key = self.shot_target().context("missing tread target")?;
        let id = world.stationary_with_binding(
            ObjectSpawn {
                definition: self.shock.clone(),
                level: damage,
                master: r.network_identity.map(crate::action::Key::Character),
            },
            position,
            right,
            r.resources.now_ms,
            identity.map(|[net, uid]| (net, Some(uid))),
        )?;
        let o = world
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing CNTreadShootSub")?;
        if let Some(id) = identity {
            o.receive_projectile(id);
        }
        o.attack
            .as_mut()
            .context("missing tread sub attack")?
            .damage = damage as f32;
        o.exclude_target(crate::character::grab::Grab::target_identity(key as i32));
        if identity.is_none()
            && let Some(owner) = r.network_identity
        {
            o.stationary_creation = Some(Box::new(StationaryCreation::Empty(
                StationaryObjectPacket {
                    identity: [u16::MAX; 2],
                    owner: Some(owner),
                    index: SHOCK,
                    parameter: damage,
                    position: position.map(|v| v as i16),
                    direction: right.into(),
                    data: [],
                },
                [u16::MAX, 0],
            )));
        }
        self.shock_created = true;
        Ok(())
    }

    /// 721B8F 构造参数只接受当前技能的固定伤害，接收端不会按帧再造冲击波。
    pub(in crate::jobs) fn receive_shock(
        &mut self,
        r: &CharacterRuntime,
        modifier: &mut SkillModifierChain,
        world: &mut ObjectWorld,
        p: StationaryObjectPacket<0>,
    ) -> Result<bool> {
        if self.shock_created
            || self.shot_target().is_none()
            || !p.direction.horizontal()
            || p.parameter != GetPower(&r.skills.skills[&ID], 1, Some(modifier))
        {
            return Ok(false);
        }
        self.shock(
            r,
            world,
            p.parameter,
            p.position.map(i32::from),
            p.direction.initial_right(),
            Some(p.identity),
        )?;
        Ok(true)
    }

    /// 721AD0…721D4B 检查真实帧而非估计的墙钟。长帧跨过触发点时也只产生一个请求。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
        world: &mut ObjectWorld,
        map: Option<&CNRDMap>,
        gun: &Gunner,
        cut: Option<&mut crate::jobs::at_gunner::at_ranger_cut::VeiledCut>,
    ) -> Result<()> {
        if crate::global::state::GetPauseType(&r.movement) == PauseKind::Full || !self.handles(GetState(&r.action)) {
            return Ok(());
        }
        // 71CC3E 在控制端分支之前执行。旁观端也要完成滑行并改为后跳动作。
        if let Some(at) = &self.spriggan
            && matches!(self.phase, Phase::Slide | Phase::Tread)
        {
            r.damage_box_enabled = false;
            if matches!(self.phase, Phase::Slide) {
                if !r
                    .resources
                    .motions
                    .motion_snapshot()
                    .is_some_and(|b| b.finished)
                {
                    return Ok(());
                }
                at.jump(r, gun)?;
                if let Some(cut) = cut {
                    cut.jump(r, modifier, world)?;
                }
                self.phase = Phase::Tread;
            }
        }
        if !IsMyControlObject(r) {
            return Ok(());
        }
        let Some(body) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        let female = self.spriggan.is_some();
        let (shock_frame, first_shot, next_shot) = if female { (0, 1, 3) } else { (3, 8, 12) };
        let ended = if female {
            GetZPos(r) <= 0
        } else {
            body.finished
        };
        let next = match self.phase {
            Phase::Try(_) if body.finished => None,
            Phase::End if ended => None,
            Phase::Tread if GetCurrentFrameIndex(&body) >= shock_frame => {
                if !self.shock_created && self.target().is_some() {
                    let damage = GetPower(&r.skills.skills[&ID], 1, Some(modifier));
                    let [x, y, z] = r.position();
                    let right = GetDirection(&r.resources) == MovementDirection::Right;
                    let offset = if female { 0 } else { 60 };
                    self.shock(
                        r,
                        world,
                        damage,
                        [x + if right { offset } else { -offset }, y, z],
                        right,
                        None,
                    )?;
                }
                if GetCurrentFrameIndex(&body) < first_shot {
                    return Ok(());
                }
                Some(if self.target().is_some() { SHOOT } else { RELEASE })
            }
            Phase::Shoot if GetCurrentFrameIndex(&body) >= next_shot => {
                self.limit = GetIntData(&r.skills.skills[&ID], 0, Some(modifier));
                Some(if self.target().is_some() && self.count < self.limit {
                    SHOOT
                } else {
                    RELEASE
                })
            }
            _ => return Ok(()),
        };
        let (state, args) = match next {
            None => (CharacterState::Standing, vec![]),
            Some(n) => (CharacterState::for_job(GunnerState::TreadShoot), vec![n]),
        };
        if next == Some(SHOOT)
            && let Some(at) = &mut self.spriggan
        {
            at.prepare(r, world, map);
        }
        AddSetStatePacketActiveObject(&mut r.queue, state, args, 0, true);
        Ok(())
    }

    /// 仅确认状态暴露抓取身份，试探命中不会让受体提前进入状态九。
    pub(in crate::jobs) fn target(&self) -> Option<u32> {
        self.target.held()
    }

    /// 15 创建沿用本段 05 确认的身份，不能据此重新抓取受体。
    pub(in crate::jobs) fn shot_target(&self) -> Option<u32> {
        self.target.shot()
    }

    /// 5D4F72 只在男枪手的 CNTrodden 控制分支执行 5D4CA8 的落地和踩踏声。
    pub(in crate::jobs) fn stomps(&self) -> bool {
        self.spriggan.is_none() && self.target().is_some()
    }

    /// 失去原对象后终止下一次连射，不允许重用编号续接。
    pub(in crate::jobs) fn lost(&mut self, key: u32, controlling: bool) {
        if self.target() == Some(key) {
            self.target.release(controlling);
        }
    }

    /// 5D4ED0 在整段动作期间维持绑定，退出和施放者死亡立即解除。
    pub(in crate::jobs) fn follow(&self, r: &CharacterRuntime, key: u32) -> Option<[i32; 3]> {
        if self.target() != Some(key) || r.hp.dead {
            return None;
        }
        if let Some(at) = &self.spriggan {
            return Some(at.anchor);
        }
        Some(point(r, r.resources.motions.motion_snapshot()?.frame))
    }

    /// 5D4AB0、5D4C6D 读取施放者主体帧，连射时每次经过第十帧均重新定位。
    pub(in crate::jobs) fn grab_frame(
        &self,
        r: &CharacterRuntime,
    ) -> Option<crate::character::grab::GrabFrame> {
        use crate::character::grab::GrabFrame;
        self.target()?;
        if let Some(at) = &self.spriggan {
            return at.grab_frame(r);
        }
        Some(match r.resources.motions.motion_snapshot()?.frame {
            ..=2 => GrabFrame::Damage2,
            10 => GrabFrame::LandingStart,
            _ => GrabFrame::DownLast,
        })
    }

    /// 5D4ADB…5D4CA8 先查第二受击动作。踩下后共用受体倒地动作，按施放者帧定位。
    pub(in crate::jobs) fn pose(
        &mut self,
        r: &CharacterRuntime,
        t: &mut CharacterRuntime,
    ) -> Result<()> {
        use crate::character::grab::GrabFrame;
        let Some(frame) = self.grab_frame(r) else {
            return Ok(());
        };
        if GetState(&t.action) != CharacterState::Down {
            return Ok(());
        }
        let res = &mut t.resources;
        let body = if frame.down() {
            res.motions.body_motion(ActionMotion::DamageDown, 0)
        } else {
            res.motions
                .body_motion(ActionMotion::Damage2, 0)
                .or_else(|| res.motions.body_motion(ActionMotion::Damage1, 0))
        };
        if let Some(body) = body {
            let changed = GetCurrentAnimation(&res.motions).is_none_or(|(k, _)| k != body);
            if changed {
                res.motions.setCurrentAnimation(Some(body))?;
            }
            if let Some((_, anim)) = GetCurrentAnimation(&res.motions) {
                let at = frame.index(GetAniFrameNumber(anim), t.damage.frames.getDownBounceUpFrame());
                if changed || GetAnimationFrameIndex(anim) != Some(at as usize) {
                    res.motions.seek_frame(at, res.now_ms)?;
                    res.motions.set_paused(true, res.now_ms)?;
                }
            }
        }
        if self.stomps() && frame.down() && !self.stepped {
            for tag in GrabFrame::step_sounds(GetObjectWeight(&res.attributes)) {
                res.play(tag);
            }
            self.stepped = true;
        }
        Ok(())
    }
}
