//! 70FC46、72266C 的蓄电、CNGunnerLaser 的生命期及 7066B0 的重火器后坐。
use crate::jobs::constants::gunner as skill_id;
use crate::character::movement_control::RateSource;
use crate::global::animation::{GetCurrentAnimation, GetCurrentFrameIndex, IsEnd};
use crate::global::attack::{GetCurrentAttackBonusRate, SetCurrentAttackBonusRate};
use crate::global::motion::{GetOppositeDirection, GetUniformVelocity};
use crate::global::object::{GetDirection, IsMyControlObject};
use crate::global::skill::{
    GetAttackBonusRate, GetIntData, GetLevelData, GetPower, GetSkill, GetSkillLevel,
};
use crate::global::state::AddSetStatePacketActiveObject;
use super::{GunnerState, launcher};
use crate::{
    action::{Command, Key},
    character::{
        StateRequest, StateRequestQueue,
        action_entry::{ActionEntryEnvironment, ActionEntryRequest, CommonActionState},
        charge::{ChargeInput, ChargeTime, SkillHold},
        movement::MovementDirection,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        runtime_resources::{ActionOutput, CharacterResources},
        skill_control::PlayerSkillControl,
        state::CharacterState,
    },
    jobs::{
        basic,
        player::{EffectAnimation, PlayerEffects},
    },
    numeric::truncate_i32,
    passive_object::{EffectClip, ObjectDefinition, ObjectSpawn, ObjectWorld, StationaryCreation},
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::{StationaryObjectPacket, passive_network};
use dnf_pvf::Archive;
use std::{collections::BTreeSet, ops::Range, sync::Arc};

mod extruder;
use super::heavy::{STEYR as ANTI_TANK, ADVANCE_WEAPON, DRAW_WEAPON};
pub(super) use extruder::EXTRUDER_READY;
pub(crate) use crate::jobs::constants::gunner::EXTRUDER;
pub(super) const BEAM: u16 = 22017;
#[cfg(test)]
#[path = "laser_test.rs"]
mod tests;

/// 7060B0 和 71D2FA 都通过当前动作的层表，离场仅移除本次持有的槽。
pub(super) struct Layers {
    pub(super) clips: Vec<EffectClip>,
    pub(super) slots: Option<Range<usize>>,
}
impl Layers {
    /// 所有路径来自原版构造器，未施放时不创建绘制时钟。
    pub(super) fn load(a: &Archive, names: &[&'static str]) -> Result<Self> {
        Ok(Self {
            clips: names
                .iter()
                .map(|&p| EffectClip::load(a, p))
                .collect::<Result<_>>()?,
            slots: None,
        })
    }
    /// 4C9216…4C9250 已经在场的附层继承角色速度，保留当前帧和已经推进的时间。
    pub(super) fn inherit_speed(&self, r: &CharacterRuntime, e: &mut PlayerEffects) -> Result<()> {
        if let Some(range) = self.slots.clone() {
            for entry in &mut e.animations[range] {
                entry.inherit_speed(r)?;
            }
        }
        Ok(())
    }
    /// +104 第七参为零时保留最后一帧，直到角色收到 +108 或动作替换。
    pub(super) fn attach_effect(
        &mut self,
        r: &CharacterRuntime,
        e: &mut PlayerEffects,
        i: usize,
        order: i32,
        offset: [i32; 2],
        detach_on_finish: bool,
    ) -> Result<()> {
        self.attach(r, e, i, order, offset, false)?;
        let slot = self.slots.as_ref().unwrap().start + i;
        e.animations[slot].animation.detach_on_finish = detach_on_finish;
        Ok(())
    }
    /// 70633D 同步武器层的逐帧延迟，独立附层保留自身 ANI 的延迟。
    pub(super) fn attach(
        &mut self,
        r: &CharacterRuntime,
        e: &mut PlayerEffects,
        i: usize,
        order: i32,
        offset: [i32; 2],
        weapon: bool,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        if self.slots.is_none() {
            let first = e.animations.len();
            for clip in &self.clips {
                e.animations.push(EffectAnimation::detached(clip.path.into(), 0, clip.start(now)?));
            }
            self.slots = Some(first..e.animations.len());
        }
        let entry = &mut e.animations[self.slots.as_ref().unwrap().start + i];
        let mut clock = self.clips[i].start(now)?;
        if weapon {
            let body = &GetCurrentAnimation(&r.resources.motions)
                .context("missing SubWeapon motion")?
                .1
                .clip;
            let mut clip = (*clock.clip).clone();
            clip.copy_frame_delays_from(body);
            clock.replace_instance_clip(Arc::new(clip));
        }
        // 4BBDEC 的 +104 末参为一。ADE6F1…ADE6FA 也把当前主体速度写入穿戴附层。
        if weapon {
            crate::global::animation::AddLayerAnimation(&mut clock, r.resources.animation_percent, now)?;
        } else {
            clock.setSpeedRate(r.resources.animation_percent, now)?;
        }
        entry.layer = order;
        entry.offset = offset;
        entry.animation = clock;
        entry.attached = true;
        Ok(())
    }
    /// 706365…7063B7 按 +2414 选择 A、B 在穿戴层内的顺序，两种武器同样复制主体帧延迟。
    pub(super) fn weapon_for_job(
        &mut self,
        r: &CharacterRuntime,
        e: &mut PlayerEffects,
        first: usize,
        female: bool,
    ) -> Result<()> {
        let [a, b] = if female { [3000, -1] } else { [0x867, 0x28b] };
        self.attach(r, e, first, a, [0; 2], true)?;
        self.attach(r, e, first + 1, b, [0; 2], true)
    }
    /// 按 +108 的引用范围解除挂接，保留其它动作的预载槽。
    pub(super) fn clear(&self, e: &mut PlayerEffects) {
        if let Some(range) = self.slots.clone() {
            for item in &mut e.animations[range] {
                item.attached = false;
            }
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Idle,
    Draw,
    Firing,
    Recoil,
}
pub(super) struct Laser {
    female: bool,
    layers: Layers,
    extruder: extruder::Extruder,
    turn: EffectClip,
    beam: Arc<ObjectDefinition>,
    stage: Stage,
    start: Option<i32>,
    limit: i32,
    released: i32,
    object: Option<u32>,
    glow: u8,
}

/// 70CE99 的 30 与 70F21D 的 26 各用本身的参数布局。
pub(super) fn handles(entry: &ActionEntryRequest) -> bool {
    match entry.state.job::<GunnerState>() {
        Some(GunnerState::Extruder) => true,
        Some(GunnerState::SubWeapon) => entry.arguments.first() == Some(&skill_id::LASER_RIFLE),
        Some(GunnerState::SubWeaponRecoil) => {
            matches!(entry.arguments.first(), Some(&skill_id::LASER_RIFLE | &ANTI_TANK))
        }
        _ => false,
    }
}

/// 710001、710015 的创建坐标按本次朝向反转横向距离。
fn muzzle(r: &CharacterRuntime, dx: i32, dz: i32) -> ([i32; 3], bool) {
    let [x, y, z] = r.position();
    let right = GetDirection(&r.resources) == MovementDirection::Right;
    ([x + if right { dx } else { -dx }, y, z + dz], right)
}
/// 70F368 将移动轴归零，所有武器层取当前主体安装后的倍率。
fn motion(
    r: &mut CharacterRuntime,
    request: ActionEntryRequest,
    body: usize,
    rate: i32,
    source: i32,
) -> Result<()> {
    basic::begin_extra(r, body, None)?;
    r.movement.SetStaticSpeedInfo(
        [source; 2],
        [1000, rate],
        [1.; 2],
        &mut r.physics,
        &mut r.resources,
    )?;
    CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
    basic::directions(r, [MovementDirection::Stopped; 2])?;
    basic::finish_motion(r, request)
}

impl Laser {
    /// 706128、70FC46 从同一目录装入主手武器、满蓄与发射附层。
    pub(super) fn load(a: &Archive, r: &mut CharacterRuntime, female: bool) -> Result<Self> {
        for i in [18, 19, 20] {
            r.resources.motions.load_extra(a, i, r.resources.now_ms)?;
        }
        // 70615B 与 70FD01…70FE59 只为这些武器和蓄电附层插入 AT。
        macro_rules! weapon {
            ($dir:literal, $p:literal) => {
                if female {
                    concat!("character/gunner/effect/animation/subweapon/", $dir, "/at", $p, ".ani")
                } else {
                    concat!("character/gunner/effect/animation/subweapon/", $dir, "/", $p, ".ani")
                }
            };
        }
        macro_rules! laser {
            ($p:literal) => { weapon!("laserrifleeffect", $p) };
        }
        Ok(Self {
            female,
            layers: Layers::load(
                a,
                &[
                    laser!("frontrapid1a"),
                    laser!("frontrapid1b"),
                    laser!("frontrapid2a"),
                    laser!("frontrapid2b"),
                    laser!("frontonce2a"),
                    laser!("frontonce2b"),
                    weapon!("steyrheavyrifle", "frontonce2a"),
                    weapon!("steyrheavyrifle", "frontonce2b"),
                    laser!("chargingeffect"),
                    "character/gunner/effect/animation/subweapon/laserrifleeffect/laserriflefullcharge2.ani",
                    "character/gunner/effect/animation/subweapon/laserrifleeffect/laserriflefullcharge1.ani",
                    laser!("chargefulleffect"),
                    laser!("charge_part"),
                    laser!("fullcharge_change"),
                    laser!("fullcharge_charge"),
                    laser!("firechargeeffect"),
                ],
            )?,
            extruder: extruder::Extruder::load(a, r, female)?,
            turn: EffectClip::load(a, "character/gunner/effect/animation/turningshoot.ani")?,
            beam: Arc::new(ObjectDefinition::load(a, BEAM.into())?),
            stage: Stage::Idle,
            start: None,
            limit: 0,
            released: 0,
            object: None,
            glow: 0,
        })
    }
    /// 71F158、712380 从当前场景读取效果质量。
    pub(super) fn set_view(&mut self, frame: crate::particle_quality::EffectFrame) {
        self.extruder.set_view(frame);
    }
    /// 706CF0 的拔击只读取拔枪时选中的两份武器动画。
    pub(super) fn draw_layers(&self) -> [&EffectClip; 2] {
        [&self.layers.clips[0], &self.layers.clips[1]]
    }
    /// 70633D 仅武器和 ChargingEffect 参与穿戴层合并。
    pub(super) fn equipment_slots(&self) -> Option<Range<usize>> {
        let first = self.layers.slots.as_ref()?.start;
        (self.stage != Stage::Idle).then_some(first..first + 9)
    }
    /// 区分 26 的普通重火器与使用本状态链的技能。
    pub(super) fn active(&self) -> bool {
        self.stage != Stage::Idle || self.extruder.active()
    }
    /// 71D342 从拔枪动作完成时才起计。状态时钟已扣除角色命中停顿。
    fn elapsed(&self, res: &CharacterResources) -> i32 {
        self.start.map_or(0, |start| {
            ChargeTime::elapsed(res)
                .wrapping_sub(start)
                .clamp(0, self.limit)
        })
    }
    /// 只有学习了蓄电激光炮才开放长按进度。
    pub(super) fn hold(&self, r: &CharacterRuntime, id: i32) -> Option<SkillHold> {
        if id == EXTRUDER { return Some(self.extruder.hold(r)); }
        (id == skill_id::LASER_RIFLE && GetSkillLevel(&r.skills, skill_id::LASER_RIFLE_CHARGE) > 0).then(|| {
            if self.stage == Stage::Draw {
                SkillHold::active(self.elapsed(&r.resources), self.limit)
            } else {
                SkillHold::default()
            }
        })
    }
    /// 72269E…7229EB 满蓄不自动开火，未学习蓄电时连第三项参数也不发送。
    pub(super) fn process(
        &mut self,
        keys: &ChargeInput,
        input: &PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        held: &BTreeSet<i32>,
        res: &CharacterResources,
    ) -> Result<bool> {
        if self.extruder.active() { return self.extruder.process(keys,input,queue,held,res); }
        if self.stage != Stage::Draw
            || self.start.is_none()
            || self.limit > 0 && keys.held(input, held, res)
        {
            return Ok(false);
        }
        let mut args = vec![skill_id::LASER_RIFLE, ADVANCE_WEAPON];
        if self.limit > 0 {
            args.push(self.elapsed(res));
        }
        Ok(AddSetStatePacketActiveObject(
            queue,
            CharacterState::for_job(GunnerState::SubWeapon),
            args,
            0,
            true,
        ))
    }
    /// 70BFB5…70C047 在打断和离场时撤销循环声及挂接，发射前打断不产生物件。
    pub(super) fn leave(
        &mut self,
        r: &mut CharacterRuntime,
        next: &StateRequest,
        e: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        if self.extruder.active() { return self.extruder.leave(next,e,w); }
        if self.stage == Stage::Firing && self.limit > 0 && self.released >= self.limit {
            w.outputs.push((
                0,
                r.position(),
                GetDirection(&r.resources) == MovementDirection::Right,
                Command::Shake([0, 0]),
            ));
        }
        if self.stage == Stage::Idle {
            return Ok(());
        }
        // 70BFF6…70C01D 从拔枪转入发射时仍保留 +37B4，不重启动画或重放声音。
        let charging = self.stage == Stage::Draw
            && next.state.job::<GunnerState>() == Some(GunnerState::SubWeapon)
            && next.arguments.starts_with(&[skill_id::LASER_RIFLE, ADVANCE_WEAPON]);
        let keep = self.layers.slots.as_ref().map(|s| s.start + 11)
            .filter(|&slot| charging && e.animations[slot].attached);
        self.layers.clear(e);
        if let Some(slot) = keep {
            e.animations[slot].attached = true;
        }
        if self.stage == Stage::Draw {
            r.resources.stop_sound_group(20);
        }
        if let Some(id) = self.object.take()
            && let Some(o) = w.instances.iter_mut().find(|o| o.id == id && !o.dead)
        {
            o.attack_enabled = false;
            if o.native_controls() {
                o.destroy()?;
            }
        }
        if !matches!(
            next.state.job::<GunnerState>(),
            Some(GunnerState::SubWeapon | GunnerState::SubWeaponRecoil)
        ) || next.arguments.first() != Some(&skill_id::LASER_RIFLE)
        {
            self.stage = Stage::Idle;
        }
        Ok(())
    }
    /// 70FC64、70FF67、70CE99 依次消费拔枪、射击、激光销毁后的后坐状态。
    pub(super) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        m: &mut SkillModifierChain,
        e: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        if entry.state.job::<GunnerState>() == Some(GunnerState::Extruder) {
            return self.extruder.enter(r,entry,m,e,w);
        }
        let id = entry.arguments[0];
        let s = GetSkill(&r.skills, id)
            .filter(|s| s.level > 0)
            .context("unlearned heavy weapon")?;
        if entry.state.job::<GunnerState>() == Some(GunnerState::SubWeaponRecoil) {
            return self.recoil(r, entry, e, w);
        }
        match entry.arguments.as_slice() {
            [skill_id::LASER_RIFLE, DRAW_WEAPON] => {
                self.limit = if let Some(c) = GetSkill(&r.skills, skill_id::LASER_RIFLE_CHARGE).filter(|s| s.level > 0) {
                    let limit = GetLevelData(c, 0, c.level, Some(m));
                    ChargeTime::fixed(limit)?;
                    limit
                } else {
                    0
                };
                self.start = None;
                self.glow = 0;
                let draw = GetIntData(s, 0, Some(m));
                ensure!(draw > 0, "invalid laser draw time");
                basic::begin_extra(r, 19, None)?;
                let duration = GetCurrentAnimation(&r.resources.motions)
                    .context("missing SubWeapon draw")?
                    .1
                    .clip
                    .duration_ms();
                let rate = super::heavy::draw_rate(
                    duration,
                    draw,
                    r.resources.attributes.jump_attack_speed,
                );
                r.movement.SetStaticSpeedInfo([RateSource::Fixed as i32; 2],
                    [1000, rate],
                    [1.; 2],
                    &mut r.physics,
                    &mut r.resources,
                )?;
                CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
                basic::directions(r, [MovementDirection::Stopped; 2])?;
                basic::finish_motion(r, entry)?;
                self.layers.weapon_for_job(r, e, 0, self.female)?;
                self.stage = Stage::Draw;
                r.resources.play(if self.female { "R_FG_LSHOT" } else { "GN_LASER" });
                r.resources.play("SUBWEAPON_DRAW");
                r.resources.sound_at_frame(3, "SUBWEAPON_GRAB");
            }
            [skill_id::LASER_RIFLE, ADVANCE_WEAPON, tail @ ..] if self.stage == Stage::Draw => {
                self.released = match tail {
                    [] if self.limit == 0 => 0,
                    &[v] if self.limit > 0 && (0..=self.limit).contains(&v) => v,
                    _ => anyhow::bail!("invalid LaserRifle charge"),
                };
                motion(r, entry, 20, 1000, 0)?;
                self.stage = Stage::Firing;
                self.layers.weapon_for_job(r, e, 2, self.female)?;
                r.resources.play(if self.female { "FG_LSHOT_SHOT" } else { "R_GN_LASER_SHOT" });
                if IsMyControlObject(r) {
                    if w.permits_creation(r.network_identity.map(Key::Character), BEAM.into()) {
                        self.spawn(r, m, w, None)?;
                    } else {
                        AddSetStatePacketActiveObject(
                            &mut r.queue,
                            CharacterState::Standing,
                            vec![],
                            0,
                            true,
                        );
                    }
                }
            }
            _ => anyhow::bail!("invalid LaserRifle state"),
        }
        Ok(())
    }
    /// 70CF14…70D179 两种重火器共用 18 号动作、反向减速和地面粒子。
    fn recoil(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        e: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        let laser = match entry.arguments.as_slice() {
            [skill_id::LASER_RIFLE, ADVANCE_WEAPON, t] if self.stage == Stage::Firing && *t == self.released => true,
            [ANTI_TANK, 0, 0] => false,
            _ => anyhow::bail!("invalid subweapon recoil"),
        };
        motion(r, entry, 18, 1000, 0)?;
        self.stage = Stage::Recoil;
        let speed = if laser {
            // 70CF69 查 71D427 置位的 +37DC，后坐武器层取本席满蓄动画进度。
            // glow 还在最前面区分了第一个蓄电层是否已经出现。
            if self.glow >= 2 {
                self.layers.weapon_for_job(r, e, 4, self.female)?;
            }
            self.layers.attach_effect(r, e, 15, if self.female { 1 } else { -1 }, [0; 2], false)?;
            let speed = GetUniformVelocity(100., 400., self.released, self.limit);
            if speed > 150 {
                let (position, right) = muzzle(r, 130, 0);
                w.effects.push(
                    self.turn
                        .CreateDrawOnlyObject(r.resources.now_ms, position, !right)?,
                );
            }
            speed
        } else {
            self.layers.weapon_for_job(r, e, 6, self.female)?;
            250
        };
        let back = GetOppositeDirection(GetDirection(&r.resources));
        basic::decelerate_axis(r, 0, speed, 0, -500)?;
        basic::directions(r, [back, MovementDirection::Stopped])?;
        let [x, y, _] = r.position();
        w.outputs.push((
            0,
            [x, y, 0],
            back == MovementDirection::Right,
            Command::Particle(r.resources.surface.movement_particle().into(), [0; 3]),
        ));
        Ok(())
    }
    /// 70FFD9…710026 控制端只发一份定点 15。67A280 在首次消费时重读技能列和装备。
    fn spawn(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        peer: Option<&StationaryObjectPacket<0>>,
    ) -> Result<()> {
        let [dx, dz] = if self.female { [270, 72] } else { [303, 83] };
        let (origin, right) = muzzle(r, dx, dz);
        let pos = peer.map_or(origin, |p| p.position.map(i32::from));
        let now = r.resources.now_ms;
        let s = &r.skills.skills[&skill_id::LASER_RIFLE];
        let c = GetSkill(&r.skills, skill_id::LASER_RIFLE_CHARGE).filter(|s| s.level > 0);
        let limit = c
            .map(|s| GetLevelData(s, 0, s.level, Some(m)))
            .unwrap_or_default();
        ensure!(
            c.is_none() || limit > 0,
            "invalid LaserRifleCharge duration"
        );
        let full = limit > 0 && self.released >= limit;
        let mut range = GetIntData(s, 1, Some(m));
        if let Some(c) = c.filter(|_| full) {
            range += GetIntData(c, 0, Some(m));
        }
        ensure!(range > 0, "invalid LaserRifle range");
        let id = w.stationary_with_binding(
            ObjectSpawn {
                definition: self.beam.clone(),
                level: self.released,
                master: r.network_identity.map(Key::Character),
            },
            pos,
            right,
            now,
            peer.map(|p| (p.identity[0], Some(p.identity[1]))),
        )?;
        let o = w
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing CNGunnerLaser")?;
        o.start_gunner_laser(range, full, now)?;
        let atk = o.attack.as_mut().context("missing LaserRifle ATK")?;
        let percent = GetAttackBonusRate(s, 1, Some(m));
        basic::set_skill_damage(atk, percent, GetPower(s, 0, Some(m)))?;
        let rate = launcher::attack_rate(r, m, skill_id::LASER_RIFLE);
        SetCurrentAttackBonusRate(atk, launcher::bonus(rate, percent));
        // 67A9C2…67A9EF 归一化固定攻击先乘完整的浮点返回值，最后存单精度。
        atk.damage = (f64::from(atk.damage) * rate) as f32;
        if let Some(c) = c {
            let bonus = (f64::from(GetLevelData(c, 1, c.level, Some(m)))
                * f64::from(0.01f32)
                * f64::from(self.released)
                / f64::from(limit)) as f32;
            atk.damage_bonus = truncate_i32(
                (1. + f64::from(bonus)) * f64::from(GetCurrentAttackBonusRate(atk) + 100) - 100.,
            );
        }
        if full && r.has_weapon_effect(0x7def) {
            atk.damage *= 1.2;
        }
        atk.stuck -= launcher::accuracy(r);
        if peer.is_none()
            && let Some(owner) = r.network_identity
        {
            o.stationary_creation = Some(Box::new(StationaryCreation::Empty(
                StationaryObjectPacket {
                    owner: Some(owner),
                    identity: [u16::MAX; 2],
                    index: BEAM,
                    parameter: self.released,
                    direction: right.into(),
                    position: pos.map(|p| p as i16),
                    data: [],
                },
                [u16::MAX, 0],
            )));
        }
        self.object = Some(id);
        if full && let Some(shake) = s.shake_screen(20000) {
            w.outputs.push((0, pos, right, Command::Shake(shake)));
        }
        Ok(())
    }
    /// 接收席只接受当前射击状态及其已验证的蓄力参数，不重复受理 15。
    pub(super) fn receive<const N: usize>(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        p: &StationaryObjectPacket<N>,
        seat: u8,
    ) -> Result<bool> {
        if p.index == 22237 {return self.extruder.receive(r,m,w,p,seat);}
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        if N != 0
            || IsMyControlObject(r)
            || self.stage != Stage::Firing
            || self.object.is_some()
            || p.index != BEAM
            || p.owner.is_none()
            || p.owner != r.network_identity
            || p.parameter != self.released
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || p.direction != right.into()
            || w.instances
                .iter()
                .any(|o| o.network_identity() == Some(p.identity))
        {
            return Ok(false);
        }
        let packet = StationaryObjectPacket {
            owner: p.owner,
            index: p.index,
            identity: p.identity,
            direction: p.direction,
            position: p.position,
            parameter: p.parameter,
            data: [],
        };
        self.spawn(r, m, w, Some(&packet))?;
        Ok(true)
    }

    /// 71D294 男枪第 3 帧、女枪第 4 帧开蓄电光，拔枪结束后才开始计时；67A248 由发射者请求后坐。
    pub(super) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        e: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        // 522D60 在停顿期间不积分，4A8B75 仍会读取已经停止的水平轴。
        if self.stage != Stage::Recoil && crate::global::state::GetPauseType(&r.movement) == crate::character::state::PauseKind::Full {
            return Ok(());
        }
        if self.extruder.active() {return self.extruder.advance(r,m,e,w);}
        self.layers.inherit_speed(r, e)?;
        match self.stage {
            Stage::Draw => {
                let body = r
                    .resources
                    .motions
                    .motion_snapshot()
                    .context("missing LaserRifle action")?;
                let (frame, order) = if self.female { (4, 3000) } else { (3, 1000) };
                if self.limit > 0 && GetCurrentFrameIndex(&body) >= frame && self.glow == 0 {
                    self.layers.attach_effect(r, e, 8, order, [0; 2], false)?;
                    r.resources
                        .outputs
                        .push(ActionOutput::StatusLoop("LASERGUN_CHARGE_LOOP".into(), 20));
                    self.glow = 1;
                }
                if body.finished && self.start.is_none() {
                    self.start = Some(ChargeTime::elapsed(&r.resources));
                }
                if self.limit > 0 && self.elapsed(&r.resources) >= self.limit && self.glow == 1 {
                    for (i, order) in [(9, 1), (10, 2), (11, 1), (12, 3)] {
                        // 71D377…71D3D2 只给共用的两层满蓄闪光传局部偏移。
                        let offset = if self.female && i < 11 { [-25, 13] } else { [0; 2] };
                        self.layers.attach_effect(r, e, i, order, offset, false)?;
                    }
                    r.resources.stop_sound_group(20);
                    r.resources.play("GHOSTSLASH_CHARGE_END");
                    self.glow = 2;
                }
                let first = self.layers.slots.as_ref().unwrap().start;
                if self.glow == 2 && IsEnd(&e.animations[first + 9].animation) {
                    for i in [9, 10] {
                        e.animations[first + i].attached = false;
                    }
                    self.layers.attach(r, e, 13, 2, [0; 2], false)?;
                    self.glow = 3;
                }
                if self.glow == 3 && IsEnd(&e.animations[first + 11].animation) {
                    self.layers.attach_effect(r, e, 14, 4, [0; 2], false)?;
                    self.glow = 4;
                }
            }
            Stage::Firing
                if IsMyControlObject(r)
                    && self
                        .object
                        .is_some_and(|id| !crate::global::object::IsExistObject(w, id)) =>
            {
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::for_job(GunnerState::SubWeaponRecoil),
                    vec![skill_id::LASER_RIFLE, ADVANCE_WEAPON, self.released],
                    0,
                    true,
                );
            }
            // 71DB75 调 +E8 → 4A69C0，按公共水平运动方向的停止值收招。
            Stage::Recoil
                if crate::character::ground_motion::ground_directions(&r.physics)[0]
                    == MovementDirection::Stopped =>
            {
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::Standing,
                    vec![],
                    0,
                    r.controlling,
                );
            }
            _ => {}
        }
        Ok(())
    }
}
