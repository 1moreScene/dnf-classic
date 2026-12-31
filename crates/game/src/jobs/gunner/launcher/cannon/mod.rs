//! 加农炮和普通射击共用状态 8、末发动作、拔枪速度和装填。1A 只传状态计时器。
use crate::global::animation::{IsEnd, SetfRotateAngle};
use crate::global::attack::SetCustomDamageType;
use crate::global::object::{GetDirection, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetSkill};
use super::*;
use crate::{
    character::{
        StateRequestQueue,
        actions::CommonActionControl,
        charge::{ChargeInput, ChargeTime, SkillHold},
        player_skill_environment::PlayerSkillEnvironment,
        runtime_resources::CharacterResources,
        skill_control::PlayerSkillControl,
    },
    jobs::{
        basic,
        gunner::{GunnerState, launcher_laser::Layers},
        player::PlayerCharacter,
    },
    passive_object::{
        AimCone, AimTarget, GraphicObject, GraphicReference, ObjectDefinition, Projectile,
    },
};
use dnf_protocol::peer::{
    PassiveObjectPacket, SkillEffectPacket, StationaryObjectPacket, StraightParticle,
    passive_network,
};
use std::{
    collections::BTreeSet,
    sync::atomic::{AtomicBool, Ordering},
};
pub(in crate::jobs) use crate::jobs::constants::gunner::LAUNCHER_CANNON as ID;

pub(super) const BALL: u16 = crate::passive_object::PassiveObject::CANNON_BALL;

/// 充能球缩放、闪光、满蓄与维持附层。
#[derive(Clone, Copy, PartialEq, Eq)]
enum ChargeEffect {
    Charging,
    Flash,
    Full,
    Holding,
}

pub(in crate::jobs) struct Cannon {
    input: ChargeInput,
    layers: Layers,
    ball: Projectile,
    full: Projectile,
    charged: EffectClip,
    blast: Arc<ObjectDefinition>,
    pub(in crate::jobs) targets: Vec<AimTarget>,
    clock: ChargeTime,
    draw: i32,
    full_ms: i32,
    auto_ms: i32,
    pub(super) armor: bool,
    ready: bool,
    phase: ChargeEffect,
    release: Option<i32>,
    notice: Option<SkillEffectPacket<4>>,
    pending: AtomicBool,
}

impl Cannon {
    /// 70BB47 被打断或换房后旧的 1A 及物件创建资格不再生效。
    pub(in crate::jobs) fn leave(&mut self, fx: &mut PlayerEffects) {
        self.layers.clear(fx);
        self.targets.clear();
        self.pending.store(false, Ordering::Relaxed);
        self.release = None;
        self.notice = None;
    }
    /// 7166D9 与 71B5C0 的 3+2+3 个 ANI 只解析一次。满蓄的 OBJ 用自己的攻击资料零。
    pub(super) fn load(a: &Archive) -> Result<Self> {
        macro_rules! path {
            ($suffix:literal) => {
                concat!(
                    "character/gunner/effect/animation/cannonball/",
                    $suffix,
                    ".ani"
                )
            };
        }
        let path = "character/gunner/particle/cannonball.ptl";
        Ok(Self {
            input: Default::default(),
            layers: Layers::load(
                a,
                &[
                    path!("ball1"),
                    path!("ball2"),
                    path!("ball3"),
                    path!("charge1"),
                    path!("charge2"),
                    path!("shoot1"),
                    path!("shoot2"),
                    path!("shoot3"),
                ],
            )?,
            ball: Projectile::load(a, BALL.into(), path)?,
            full: Projectile::load_with_attack(a, BALL.into(), path, Some(0))?,
            charged: EffectClip::load(
                a,
                "passiveobject/character/gunner/animation/cannonball/fullcharge.ani",
            )?,
            blast: Arc::new(ObjectDefinition::load(a, 22239)?),
            targets: vec![],
            clock: Default::default(),
            draw: 0,
            full_ms: 0,
            auto_ms: 0,
            armor: false,
            ready: false,
            phase: ChargeEffect::Charging,
            release: None,
            notice: None,
            pending: Default::default(),
        })
    }
    /// 6FDF20 的方向切换与 7167ED 的枪口旋转。传回角色局部 X、Z。
    fn muzzle(female: bool, down: bool) -> [i32; 2] {
        match (female, down) {
            (false, false) => [148, 104],
            (false, true) => [146, 56],
            (true, false) => [164, 89],
            (true, true) => [152, 43],
        }
    }
    /// 716644 先保存 702E90 已按攻速处理的起手时间，再读本次蓄力时长与满蓄等待时间。
    pub(super) fn start(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        draw: i32,
        mode: usize,
        female: bool,
    ) -> Result<()> {
        let s = GetSkill(&r.skills, ID)
            .filter(|s| s.level > 0)
            .context("unlearned CannonBall")?;
        self.draw = draw;
        self.full_ms = GetIntData(s, 0, Some(m));
        self.clock = ChargeTime::fixed(self.full_ms)?;
        self.auto_ms = draw + self.full_ms + GetIntData(s, 1, Some(m));
        self.ready = false;
        self.phase = ChargeEffect::Charging;
        self.release = None;
        self.pending.store(false, Ordering::Relaxed);
        let [x, z] = Self::muzzle(female, mode == 1);
        self.layers.attach_effect(r, fx, 0, 2, [x, -z], false)?;
        self.layers.attach_effect(r, fx, 3, 1, [x, -z], false)?;
        let base = self.layers.slots.as_ref().unwrap().start;
        fx.animations[base].scale = 0.1;
        fx.animations[base + 3].animation.rotation = if mode == 1 { -0.4 } else { 0. };
        Ok(())
    }
    /// 70902C…7091DD。第二个蓄力层按其自身总时长提前出现，球的三段共用同一锚点。
    pub(super) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        elapsed: i32,
        female: bool,
    ) -> Result<()> {
        self.layers.inherit_speed(r, fx)?;
        if elapsed >= self.draw && !self.ready {
            r.resources.play(if female {
                "FG_CANNONBALL_GET"
            } else {
                "GN_CANNONBALL_GET"
            });
            r.resources.play("CANNONBALL_READY");
            self.ready = true;
        }
        let base = self.layers.slots.as_ref().unwrap().start;
        let offset = fx.animations[base].offset;
        let full = self.draw + self.full_ms;
        if matches!(self.phase, ChargeEffect::Charging | ChargeEffect::Flash) {
            fx.animations[base].scale =
                crate::random::interpolate_range(0.1, 1., elapsed, full) as f32;
        }
        match self.phase {
            ChargeEffect::Charging if elapsed >= full - fx.animations[base + 4].animation.clip.duration_ms() => {
                self.layers.attach(r, fx, 4, 3, offset, false)?;
                self.phase = ChargeEffect::Flash;
            }
            ChargeEffect::Flash if elapsed >= full => {
                fx.animations[base].attached = false;
                self.layers.attach(r, fx, 1, 2, offset, false)?;
                self.phase = ChargeEffect::Full;
            }
            ChargeEffect::Full if IsEnd(&fx.animations[base + 1].animation) => {
                fx.animations[base + 1].attached = false;
                self.layers.attach_effect(r, fx, 2, 2, offset, false)?;
                self.phase = ChargeEffect::Holding;
            }
            _ => {}
        }
        Ok(())
    }
    /// 71B539…71B998 脱离枪口的三个特效共用坐标。普通攻击的发射器和特殊弹均不参与。
    pub(super) fn shoot(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        fx: &mut PlayerEffects,
        mode: usize,
        female: bool,
        grade: usize,
    ) -> Result<()> {
        self.layers.clear(fx);
        let [dx, dz] = Self::muzzle(female, mode == 1);
        let [x, y, z] = r.position();
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        let position = [x + if right { dx } else { -dx }, y, z + dz];
        // 71B5C0…71B6F6 → 4BA680、51F090。低档只登记 Shoot1，高档将 Shoot3
        // 插入来源前面。改变角色状态不会撤掉已脱离枪口的独立场景动画。
        let count = if grade > 1 { 3 } else { 1 };
        for (i, clip) in self.layers.clips[5..].iter().take(count).enumerate() {
            let reference = r.network_identity.map(|id| GraphicReference {
                object: GraphicObject::Network(id),
                before: i == 2,
            });
            let mut effect = clip.referenced(r.resources.now_ms, position, right, reference)?;
            if mode == 1 {
                SetfRotateAngle(&mut effect.animation, -0.4);
            }
            w.effects.push(effect);
        }
        if IsMyControlObject(r) {
            if m.ai.is_none()
                && let Some(shake) = r.skills.skills[&ID].shake_screen(-1)
            {
                w.outputs
                    .push((0, r.position(), right, crate::action::Command::Shake(shake)));
            }
            if w.permits_creation(r.network_identity.map(crate::action::Key::Character), BALL.into()) {
                self.create(r, m, w, mode, female, None)?;
            }
        }
        r.resources.play("CANNONBALL_SHOT");
        r.resources.play(if female {
            "FG_CANNONBALL_FIRE"
        } else {
            "GN_CANNONBALL_FIRE"
        });
        Ok(())
    }
    /// 71B71D…71B950，生命期在 7 字节附加数据中，原 PTL 本身没有 life。
    pub(super) fn create(
        &self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        mode: usize,
        female: bool,
        packet: Option<PassiveObjectPacket>,
    ) -> Result<()> {
        let elapsed = self.release.context("missing CannonBall release")? - self.draw;
        let s = GetSkill(&r.skills, ID).context("missing CannonBall")?;
        let (percent, full) = self.clock.resolve(
            elapsed,
            GetAttackBonusRate(s, 0, Some(m)),
            GetAttackBonusRate(s, 1, Some(m)),
        )?;
        let life = GetIntData(s, 2, Some(m));
        let (speed, _) = self.clock.resolve(
            elapsed,
            GetIntData(s, 3, Some(m)),
            GetIntData(s, 4, Some(m)),
        )?;
        let scale = u16::try_from(GetIntData(s, if full { 6 } else { 5 }, Some(m)))?;
        let limits = [7, 8].map(|i| GetIntData(s, i, Some(m)));
        ensure!(
            life > 0 && speed > 0 && limits.iter().all(|&x| x >= 0),
            "invalid CannonBall motion"
        );
        let template = if full { &self.full } else { &self.ball };
        let gun = template.with_speed(speed);
        let [dx, dz] = Self::muzzle(female, mode == 1);
        let [x, y, z] = r.position();
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        let base = [0, if mode == 1 { -23 } else { 0 }];
        let cone = AimCone {
            origin: [x + if right { dx } else { -dx }, y, z + dz],
            right,
            base,
            limits,
            range: gun.range(life),
            size: [100, 50, 100],
        };
        let mut data = vec![u8::from(full)];
        data.extend(life.to_le_bytes());
        data.extend(scale.to_le_bytes());
        let parameter = percent - 100;
        let (position, angles) = if let Some(p) = &packet {
            let a = [i32::from(p.motion.yaw), i32::from(p.motion.pitch)];
            ensure!(
                self.pending.load(Ordering::Relaxed)
                    && p.parameter == parameter
                    && p.data == data
                    && p.secondary == [u16::MAX, 0]
                    && (0..2).all(|i| a[i].abs_diff(base[i]) <= limits[i] as u32),
                "invalid CannonBall creation"
            );
            (p.motion.position, a)
        } else {
            let delta = crate::global::projectile::FindShootingTarget(&self.targets, &cone).1;
            (cone.origin, [delta[0], base[1] + delta[1]])
        };
        let motion = StraightParticle {
            position,
            right,
            straight_x: true,
            speed: gun.speed(),
            yaw: angles[0].try_into()?,
            pitch: angles[1].try_into()?,
            roll: 0,
            // 4496EB 未写 life 的 +59 为零，弹体寿命在额外七字节中。
            life: gun.movement(position, right, angles[0].try_into()?)?.life,
            alpha: gun.alpha(),
        };
        if let Some(p) = &packet {
            ensure!(p.motion == motion, "invalid CannonBall movement");
        }
        let now = r.resources.now_ms;
        let o = gun.fire_at_level(w, now, position, right, motion.life, angles, parameter)?;
        o.install_cannon(
            now,
            life,
            scale,
            parameter,
            full.then_some((&self.charged, self.blast.clone())),
            r.network_identity,
        )?;
        if let Some(p) = packet {
            o.receive_projectile(p.identity);
            self.pending.store(false, Ordering::Relaxed);
        } else if let Some(owner) = r.network_identity {
            o.register_creation(owner, [u16::MAX, 0], motion, parameter, data)?;
        }
        Ok(())
    }
}

impl Gunner {
    /// 71BED3 → DF2844+2FC → 4F8D60 仅末发拔枪阶段开启，70BB41 在进入蓄力或离场前撤销。
    pub(in crate::jobs::gunner) fn end_cannon_draw(&mut self, r: &mut CharacterRuntime) -> Result<()> {
        if self.cannon.armor {
            SetCustomDamageType(&mut r.resources.motions, None, r.resources.now_ms)?;
            self.cannon.armor = false;
        }
        Ok(())
    }

    /// 进入其它职业动作时不一定经过普通射击的 enter，先丢弃本轮未发出的子弹和松键资格。
    pub(in crate::jobs) fn cancel_cannon(&mut self, fx: &mut PlayerEffects) -> bool {
        if !matches!(
            self.current,
            Stage::Drawing { skill: Some(ID) }
                | Stage::Firing(Shot {
                    skill: Some(ID),
                    ..
                })
                | Stage::Reload(Shot {
                    skill: Some(ID),
                    ..
                })
        ) {
            return false;
        }
        self.current = Stage::Idle;
        self.cannon.leave(fx);
        true
    }

    /// 724CB4 只有手炮可消耗技能。键盘、触摸快捷栏和指令共用首次记录的发动键组。
    pub(in crate::jobs) fn process_cannon(
        &mut self,
        c: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        held: &BTreeSet<i32>,
        res: &CharacterResources,
        identity: Option<[u16; 2]>,
    ) -> Result<bool> {
        if !c.controlling || c.pause_kind == PauseKind::Full {
            return Ok(false);
        }
        // 724CEA 只在发动时匹配键组。状态 28 转入普攻拔枪后，重复匹配会清空 724ED7 要检查的原按键。
        if matches!(self.current, Stage::Drawing { skill: Some(ID) }) {
            return Ok(false);
        }
        if let Stage::Firing(Shot {
            skill: Some(ID), ..
        }) = &self.current
            && self.cannon.release.is_none()
        {
            let elapsed = ChargeTime::elapsed(res);
            if !self.cannon.input.held(input, held, res) || elapsed >= self.cannon.auto_ms {
                let at = elapsed.max(self.cannon.draw);
                self.cannon.release = Some(at);
                self.cannon.notice = identity.map(|identity| SkillEffectPacket {
                    identity,
                    skill: ID as u8,
                    data: at.to_le_bytes(),
                });
            }
            return Ok(false);
        }
        // 724D08 只限制首次发动。724DEB…724ED7 的松键和超时检查不再读取武器。
        Ok(self.ammo.kind == GunnerWeapon::HandCannon
            && basic::ground_skill_allowed(c)
            && self.cannon.input.matched(input, ID)?
            && basic::request_matched_skill(
                input,
                queue,
                ID,
                CharacterState::for_job(GunnerState::NormalAttackSkill),
                &[FINAL_SHOT, ID],
            )?)
    }
    /// 708E9F 的 1A 时间是绝对状态毫秒，后摇由当前武器重新求值。
    pub(super) fn update_cannon(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        fx: &mut PlayerEffects,
        elapsed: i32,
        grade: usize,
    ) -> Result<()> {
        let Some(at) = self.cannon.release else {
            return self.cannon.advance(r, fx, elapsed, self.female);
        };
        let delay = self.delay(r, m, 1);
        let rate = self.reload_rate(r, m);
        let Stage::Firing(s) = &mut self.current else {
            return Ok(());
        };
        if !s.fired && elapsed >= at {
            s.fired = true;
            s.release(at, delay, rate);
            r.resources.motions.seek_frame(1, r.resources.now_ms)?;
            self.cannon.shoot(r, m, w, fx, s.mode, self.female, grade)?;
        } else if s.fired && elapsed >= s.end {
            self.finish(r, false, m)?;
        }
        Ok(())
    }
    /// 仅在末发动作等待 1A 的阶段装入瞄准目标。
    pub(in crate::jobs) fn aiming_cannon(&self) -> bool {
        matches!(
            self.current,
            Stage::Firing(Shot {
                skill: Some(ID),
                fired: false,
                ..
            })
        )
    }
    /// 对手机长按提示扣除拔枪前摇，满蓄后保留松开窗口。
    pub(in crate::jobs) fn cannon_hold(&self, r: &CharacterRuntime) -> Option<SkillHold> {
        if matches!(self.current, Stage::Drawing { skill: Some(ID) }) {
            Some(SkillHold::active(0, 0))
        } else if self.aiming_cannon() {
            Some(SkillHold::active(
                (ChargeTime::elapsed(&r.resources) - self.cannon.draw).max(0),
                self.cannon.full_ms,
            ))
        } else {
            (self.ammo.kind == GunnerWeapon::HandCannon).then(SkillHold::default)
        }
    }
}
impl PlayerCharacter {
    /// 724ED7 发送松键时间。先于同帧的 15 排入队列。
    pub(crate) fn take_cannon_release(&mut self) -> Option<SkillEffectPacket<4>> {
        self.profession.gunner_mut()?.cannon.notice.take()
    }
    /// 708E9F 只接纳本轮第一次释放，接收席不读本机按键。
    pub fn receive_cannon_release(&mut self, p: SkillEffectPacket<4>) -> bool {
        let Some(g) = self.profession.gunner_mut() else {
            return false;
        };
        g.receive_cannon_release(&self.runtime, p)
    }
    /// 60051C 爆炸由角色拥有，源弹只有一份资格。
    pub fn receive_cannon_explosion(
        &mut self,
        p: StationaryObjectPacket<4>,
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        if IsMyControlObject(&self.runtime)
            || p.index != 22239
            || p.owner.is_none()
            || p.owner != self.runtime.network_identity
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
        {
            return Ok(false);
        }
        self.objects.receive_cannon_blast(p, now)
    }
}

impl Gunner {
    /// 708E9F 松键时间不能短于同次拔枪。仅在核验后开启原射击资格。
    fn receive_cannon_release(&mut self, r: &CharacterRuntime, p: SkillEffectPacket<4>) -> bool {
        let time = i32::from_le_bytes(p.data);
        if p.skill != ID as u8
            || IsMyControlObject(r)
            || r.network_identity != Some(p.identity)
            || !self.aiming_cannon()
            || self.cannon.release.is_some()
            || time < self.cannon.draw
        {
            return false;
        }
        self.cannon.release = Some(time);
        self.cannon.pending.store(true, Ordering::Relaxed);
        true
    }
}
