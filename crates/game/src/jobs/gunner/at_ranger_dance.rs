//! CNGunner 共用状态 24。男枪 9 乱射、女枪 9 枪舞共用姿势与发射时钟。
//! 722219…72242F 提交 [姿势，累计动作时间，连按次数每秒乘千]。70EABD…70F0FA 接收。
use crate::global::animation::{
    CurrentAnimationProc, GetCurrentFrameIndex, ProcAnimation, Rewind,
    SetAnimationCurrentTimeByFrame, SetfRotateAngle,
};
use crate::global::attack::{GetCurrentAttackBonusRate, SetCurrentAttackBonusRate};
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetDirection, GetObjectTime, GetState, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetLevelData, GetSkill, GetSkillLevel};
use crate::global::state::AddSetStatePacketActiveObject;
use super::{Gunner, GunnerState};
use crate::{
    attack::AttackActiveStatus,
    character::{
        StateRequest, StateRequestQueue,
        action_entry::{ActionEntryRequest, CommonActionState},
        actions::{CommonActionControl, CommonCommandMatches},
        active_status::ActiveStatus,
        charge::ChargeTime,
        motion_player::AttackSelection,
        movement::MovementDirection,
        repeat_input::RepeatInput,
        runtime::CharacterRuntime,
        runtime_resources::{ActionOutput, CharacterResources},
        skill_availability::{BasicCommand, SkillAvailabilityAccess, SkillAvailabilityState},
        skill_control::PlayerSkillInput,
        skill_use::SkillUseOptions,
        state::{CharacterState, PauseKind},
        weapon::GunnerWeapon,
    },
    interval_timer::IntervalTimer,
    jobs::{
        basic,
        player::{EffectAnimation, PlayerEffects},
    },
    particle::Emitter,
    passive_object::{EffectClip, GraphicObject, GraphicReference, ObjectWorld, PassiveObject},
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::PassiveObjectPacket;
use dnf_pvf::Archive;
use std::{collections::BTreeSet, ops::Range};

const ID: i32 = 9;

/// DD4AB8 和 DD47B0 六个数组，按两次枪口的下标与姿势下标分别访问。
struct Motions {
    offsets: [[i32; 3]; 8],
    reverse: [bool; 8],
    angle: [f32; 8],
    before: [bool; 8],
    first: [i32; 4],
    last: [i32; 4],
}
const FEMALE: Motions = Motions {
    offsets: [
        [66, 0, 95],
        [62, 0, 81],
        [78, 0, 87],
        [-57, 0, 87],
        [35, 0, 68],
        [-35, 0, 116],
        [47, 0, 107],
        [-33, 0, 53],
    ],
    reverse: [false, false, false, true, false, true, false, true],
    angle: [0.17, -0.17, 0., 0., -0.615, 0.528, 0.55, -0.55],
    before: [false; 8],
    first: [0, 5, 10, 15],
    last: [4, 9, 14, 19],
};
const MALE: Motions = Motions {
    offsets: [
        [74, 0, 120],
        [80, 0, 108],
        [105, 0, 109],
        [-89, 0, 107],
        [15, 0, 116],
        [18, 0, 108],
        [63, 0, 80],
        [-29, 0, 123],
    ],
    reverse: [false, false, false, true, false, true, false, true],
    angle: [0.17, -0.17, 0., 0.174, 1.7, -0.628, -0.436, 0.436],
    before: [false, false, false, false, true, false, false, false],
    first: [0, 4, 9, 14],
    last: [3, 8, 13, 18],
};

/// 70254B、702A53 与 7222D6 共同处理首次使用与后续连按。
pub(super) fn enable(
    s: &SkillAvailabilityState,
    a: &mut impl SkillAvailabilityAccess,
) -> Result<()> {
    let active = s.state.job::<GunnerState>() == Some(GunnerState::RandomShoot);
    a.set_optional_skill_enabled(
        ID,
        active || matches!(s.state, CharacterState::Standing | CharacterState::Running),
    )?;
    if active {
        a.set_basic_enabled(BasicCommand::Attack, true)?;
        a.set_basic_enabled(BasicCommand::Jump, true)?;
    }
    Ok(())
}

pub(in crate::jobs) struct RandomShoot {
    motion: &'static Motions,
    attack: Option<u32>,
    slots: Range<usize>,
    fire: EffectClip,
    bullet: EffectClip,
    dust: [EffectClip; 2],
    pose: Option<usize>,
    offset: i32,
    flashed: bool,
    repeat: RepeatInput,
    timer: Option<IntervalTimer>,
    received: BTreeSet<[u16; 2]>,
}

impl RandomShoot {
    /// 70EBBB、70ECC6、70ED4C 和 70EF94，从本职业的 CHR 取得动作与女枪专有攻击。
    pub(in crate::jobs) fn load(
        a: &Archive,
        r: &mut CharacterRuntime,
        layers: &mut Vec<EffectAnimation>,
        female: bool,
    ) -> Result<Self> {
        let res = &mut r.resources;
        res.motions.load_extra(a, 15, res.now_ms)?;
        let attack = if female {
            Some(
                res.load_attack(a, AttackSelection::Extra(9))?
                    .context("missing ATRandomShoot ATK")?,
            )
        } else {
            None
        };
        let start = layers.len();
        let paths: &[(i32, &str)] = if female {
            &[
                (
                    3,
                    "character/gunner/effect/animation/shooteffect/atrandomshootblade1.ani",
                ),
                (
                    -3,
                    "character/gunner/effect/animation/shooteffect/atrandomshootblade2.ani",
                ),
                (
                    2,
                    "character/gunner/effect/animation/shooteffect/atrandomshootbody1.ani",
                ),
                (
                    1,
                    "character/gunner/effect/animation/shooteffect/atrandomshootbody2.ani",
                ),
            ]
        } else {
            &[
                (
                    2,
                    "character/gunner/effect/animation/shooteffect/randomshootbody1.ani",
                ),
                (
                    1,
                    "character/gunner/effect/animation/shooteffect/randomshootbody2.ani",
                ),
            ]
        };
        for &(layer, path) in paths {
            layers.push(EffectAnimation {
                variation: None,
                ground: false,
                alpha: None,
                layer,
                path: path.into(),
                animation: EffectClip::load(a, path)?.start(res.now_ms)?,
                attached: false,
                offset: [0; 2],
                scale: 1.,
            });
        }
        Ok(Self {
            motion: if female { &FEMALE } else { &MALE },
            attack,
            slots: start..layers.len(),
            fire: EffectClip::load(
                a,
                if female {
                    "character/gunner/effect/animation/shooteffect/atrandomshootfire.ani"
                } else {
                    "character/gunner/effect/animation/shooteffect/randomshootfire.ani"
                },
            )?,
            bullet: EffectClip::load(
                a,
                if female {
                    "character/gunner/effect/animation/bullet/atrandomshoot.ani"
                } else {
                    "character/gunner/effect/animation/bullet/randomshoot.ani"
                },
            )?,
            dust: [
                EffectClip::load(
                    a,
                    "character/gunner/effect/animation/musketdust/musketdustsmall5.ani",
                )?,
                EffectClip::load(
                    a,
                    "character/gunner/effect/animation/musketdust/musketdustlarge.ani",
                )?,
            ],
            pose: None,
            offset: 0,
            flashed: false,
            repeat: RepeatInput::default(),
            timer: None,
            received: BTreeSet::new(),
        })
    }

    /// 24 的过渡帧仍处于同一次施放之中。
    pub(in crate::jobs) fn active(&self) -> bool {
        self.pose.is_some()
    }

    /// 只接受本职业表注册的 24。
    pub(in crate::jobs) fn handles(&self, state: CharacterState) -> bool {
        state.job::<GunnerState>() == Some(GunnerState::RandomShoot)
    }

    /// 05 的姿势、累计动作时间与连打值都来自控制端，接收时不根据本地帧号再抽姿势。
    pub(in crate::jobs) fn accepts(&self, r: &CharacterRuntime, req: &StateRequest) -> bool {
        let &[pose, time, rate] = req.arguments.as_slice() else {
            return false;
        };
        !r.hp.dead
            && (0..4).contains(&pose)
            && if self.active() {
                GetState(&r.action) == req.state && time >= self.offset && rate >= 0
            } else {
                matches!(
                    GetState(&r.action),
                    CharacterState::Standing | CharacterState::Running
                ) && time == 0
                    && rate == 100
                    && GetSkillLevel(&r.skills, ID) > 0
            }
    }

    /// 728F50 以前段累计时间为基数，按本段的实际动画速度换算。
    fn age(&self, res: &CharacterResources, rate: i32) -> i32 {
        self.offset
            .wrapping_add(ChargeTime::elapsed(res).wrapping_mul(rate) / 1000)
    }

    /// 7221F6…722443 只有第一次匹配走 +78C，连打和跳跃均不再消费。
    pub(in crate::jobs) fn process(
        &mut self,
        c: &CommonActionControl,
        input: &mut impl PlayerSkillInput,
        q: &mut StateRequestQueue,
        commands: CommonCommandMatches,
        elapsed: i32,
        res: &CharacterResources,
        rate: i32,
        mut random: impl FnMut() -> u32,
    ) -> Result<bool> {
        if !c.controlling || c.pause_kind == PauseKind::Full {
            return Ok(false);
        }
        let state = CharacterState::for_job(GunnerState::RandomShoot);
        if matches!(c.state, CharacterState::Standing | CharacterState::Running) {
            if input.match_skill(ID)?.is_some() && input.use_skill(ID, SkillUseOptions::STANDARD)? {
                return Ok(AddSetStatePacketActiveObject(
                    q,
                    state,
                    vec![(random() % 4) as i32, 0, 100],
                    1,
                    true,
                ));
            }
            return Ok(false);
        }
        if c.state != state {
            return Ok(false);
        }
        let (Some(pose), Some(timer)) = (self.pose, self.timer.as_ref()) else {
            return Ok(false);
        };
        if commands.attack || input.match_skill(ID)?.is_some() {
            self.repeat.press(elapsed);
        }
        let mut requested = false;
        if commands.jump || timer.isEnd() {
            requested = AddSetStatePacketActiveObject(q, CharacterState::Standing, vec![], 0, true);
        }
        if c.animation_frame >= self.motion.last[pose] {
            let index = (random() % 3) as usize;
            let next = if index >= pose { index + 1 } else { index };
            requested |= AddSetStatePacketActiveObject(
                q,
                state,
                vec![
                    next as i32,
                    self.age(res, rate),
                    self.repeat.integer(elapsed, 1000.),
                ],
                0,
                true,
            );
        }
        Ok(requested)
    }

    /// 70EABD…70F0F4 更换姿势时更新倍率与上限，发射时钟、次数与连按历史跨姿势保留。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        m: &mut SkillModifierChain,
        e: &mut PlayerEffects,
        gun: &Gunner,
        quality: usize,
    ) -> Result<()> {
        let &[index, time, freq] = entry.arguments.as_slice() else {
            anyhow::bail!("invalid RandomShoot arguments")
        };
        let pose = usize::try_from(index)?;
        let first = *self
            .motion
            .first
            .get(pose)
            .context("invalid RandomShoot pose")?;
        let frame = first + i32::from(self.pose == Some(pose));
        let now = r.resources.now_ms;
        let weapon = r.resources.gunner_weapon.context("missing gun type")?;
        let skill = GetSkill(&r.skills, ID).context("missing RandomShoot")?;
        let max = GetIntData(skill, 1, Some(m)).wrapping_mul(1000);
        let mix = |a: i32, b: i32| GetUniformVelocity(a as f32, b as f32, freq, max);
        let speed = mix(100, GetIntData(skill, 2, Some(m)));
        let limit = mix(
            GetLevelData(skill, 1, skill.level, Some(m)),
            GetLevelData(skill, 2, skill.level, Some(m)),
        );
        let rate = r
            .resources
            .attributes
            .attack_speed
            .wrapping_mul(gun.columns()[6])
            .wrapping_mul(speed)
            / 10000;
        let fresh = self.pose.is_none();
        if fresh {
            self.received.clear();
            self.repeat.reset(GetObjectTime(r));
            self.timer = Some(IntervalTimer::new(
                GetIntData(skill, 0, Some(m)),
                limit,
                false,
                true,
            ));
            let sound = if weapon == GunnerWeapon::Bowgun {
                "R_BOWGUN_GRAZE_LOOP"
            } else {
                "R_GUN_GRAZE_LOOP"
            };
            r.resources
                .outputs
                .push(ActionOutput::StatusLoop(sound.into(), 18));
            if self.attack.is_some() {
                r.resources.play("R_FG_RANDOMSHOT");
            } else {
                r.resources.play("GN_RANDOMSHOT");
                r.resources.play("R_GN_RANDOMSHOT_CHANGE");
            }
        } else {
            self.timer
                .as_mut()
                .context("missing RandomShoot timer")?
                .setEventMaxCount(limit);
            if self.pose != Some(pose) {
                r.resources.play("R_QUICK_MOTION");
            }
        }
        if self.attack.is_some() {
            r.resources.play("GC_012");
        }
        self.pose = Some(pose);
        self.offset = time;
        self.flashed = false;
        basic::begin_extra(r, 15, self.attack)?;
        r.movement.SetStaticSpeedInfo(
            [0; 2],
            [1000, rate],
            [1.; 2],
            &mut r.physics,
            &mut r.resources,
        )?;
        if fresh {
            CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
            basic::directions(r, [MovementDirection::Stopped; 2])?;
        }
        if self.attack.is_some() {
            let skill = &r.skills.skills[&ID];
            let attack = &mut r.resources.motions.attack;
            SetCurrentAttackBonusRate(
                attack,
                GetAttackBonusRate(skill, 3, Some(m)).wrapping_sub(100),
            );
            if let Some(status) = attack.active_status.iter_mut().find(|v| v.status == 18) {
                let mut level = |column| GetLevelData(skill, column, skill.level, Some(m));
                *status = AttackActiveStatus {
                    status: ActiveStatus::Bleeding as i32,
                    probability: level(4) as f32 * 0.1,
                    level: level(5),
                    duration: level(6),
                    parameters: vec![level(7)],
                };
            }
        }
        basic::finish_motion(r, entry)?;
        r.resources.motions.seek_frame(frame, now)?;
        CurrentAnimationProc(&mut r.resources.motions, now)?;
        for layer in &mut e.animations[self.slots.clone()] {
            if fresh {
                layer.attached = quality != 0 || !matches!(layer.layer, 1 | 2);
            }
            if !layer.attached {
                continue;
            }
            Rewind(&mut layer.animation, now)?;
            layer.animation.set_speed(r.resources.animation_percent)?;
            SetAnimationCurrentTimeByFrame(&mut layer.animation, frame, now)?;
            ProcAnimation(&mut layer.animation, now)?;
        }
        Ok(())
    }

    /// 70BE35…70BEAF 在离开状态时停止枪声循环并解挂；已经注册的独立枪口按自身时钟结束。
    pub(in crate::jobs) fn leave(
        &mut self,
        r: &mut CharacterRuntime,
        next: CharacterState,
        e: &mut PlayerEffects,
    ) {
        if !self.active() || self.handles(next) {
            return;
        }
        self.pose = None;
        self.timer = None;
        self.received.clear();
        for layer in &mut e.animations[self.slots.clone()] {
            layer.attached = false;
        }
        r.resources.outputs.push(ActionOutput::StopSoundGroup(18));
    }

    /// 71CFB8…71D1C2 相对玩家的绘制顺序与相对出枪方向分开读取。
    fn flashes(&self, r: &CharacterRuntime, w: &mut ObjectWorld, pose: usize) -> Result<()> {
        let [x, y, z] = r.position();
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        for i in pose * 2..pose * 2 + 2 {
            let [dx, dy, dz] = self.motion.offsets[i];
            let reference = r.network_identity.map(|id| GraphicReference {
                object: GraphicObject::Network(id),
                before: self.motion.before[i],
            });
            let mut f = self.fire.referenced(
                r.resources.now_ms,
                [x + if right { dx } else { -dx }, y + dy, z + dz],
                right ^ self.motion.reverse[i],
                reference,
            )?;
            SetfRotateAngle(&mut f.animation, self.motion.angle[i]);
            w.effects.push(f);
        }
        Ok(())
    }

    /// 676664、678797 平射粒子完成武器和弹种初始化后，切换为原一帧范围攻击主体。
    fn install(
        &self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        gun: &Gunner,
        obj: &mut PassiveObject,
    ) -> Result<()> {
        gun.install_shot(obj, r, m, 0, Some(ID), false)?;
        let rotation = (f64::from(r.damage.random_value() % 628) * f64::from(0.01_f32)) as f32;
        obj.install_area_bullet(&self.bullet, rotation, r.resources.now_ms)
    }

    /// 71CF34 的随机原点沿用同一张 SKL 的宽、深、高；不能改用人物自身的碰撞足迹。
    fn emission_range(r: &CharacterRuntime, m: &mut SkillModifierChain) -> Result<[i32; 3]> {
        let skill = GetSkill(&r.skills, ID).context("missing RandomShoot skill")?;
        let range = [4, 5, 6].map(|i| GetIntData(skill, i, Some(m)));
        ensure!(range.iter().all(|v| *v > 0), "invalid RandomShoot range");
        Ok(range)
    }

    /// 944F1F、521FF4 按创建包写入原点。角色仍须在图内，范围弹可以在中心点边界之外。
    /// 用地图与抽样区间求所有可能原点，避免要求 04h 已抵达。实际出手、模板、运动及身份仍在接收时核对。
    pub(in crate::jobs) fn permits_origin(
        &self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        map: &crate::world::CNRDMap,
        point: [i32; 3],
    ) -> Result<bool> {
        if !self.active() {
            return Ok(false);
        }
        let [width, depth, height] = Self::emission_range(r, m)?;
        let possible = |value: i32, span: i32, extent: usize| {
            let value = i64::from(value);
            let half = i64::from(span / 2);
            value >= -half && value < extent as i64 + i64::from(span) - 1 - half
        };
        Ok((0..height).contains(&point[2])
            && possible(point[0], width, map.columns() * 16)
            && possible(point[1], depth, map.rows() * 12))
    }

    /// 944F1F 同一身份每次施放只接收一次，原 PTL 工厂继续校验全部运动与模板。
    pub(in crate::jobs) fn receive(
        &mut self,
        r: &mut CharacterRuntime,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        gun: &Gunner,
        p: PassiveObjectPacket,
    ) -> Result<()> {
        let id = p.identity;
        let limit = self.timer.as_ref().context("missing RandomShoot")?.getEventMaxCount();
        ensure!(
            !r.controlling
                && !r.hp.dead
                && r.network_identity == Some(p.owner)
                && !self.received.contains(&id)
                && (limit == -1 || (self.received.len() as i32) < limit),
            "unexpected RandomShoot emission"
        );
        let obj = gun.emitters[0].receive_emission(w, r.resources.now_ms, p)?;
        self.install(r, m, gun, obj)?;
        self.received.insert(id);
        Ok(())
    }

    /// 71CE0C…71CFB8 每发重新读取作用范围和当前枪型；两端都有烟尘与声音，只有控制端发弹。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        gun: &Gunner,
        quality: usize,
    ) -> Result<()> {
        let Some(pose) = self.pose else { return Ok(()) };
        if !self.handles(GetState(&r.action))
            || r.hp.dead
            || crate::global::state::GetPauseType(&r.movement) == PauseKind::Full
        {
            return Ok(());
        }
        let now = r.resources.now_ms;
        let age = self.age(&r.resources, r.movement.animation_rate);
        if self
            .timer
            .as_mut()
            .context("missing RandomShoot timer")?
            .isOnEvent(age)
        {
            let [width, depth, height] = Self::emission_range(r, m)?;
            let [x, y, _] = r.position();
            let mut draw = |n: i32| (r.damage.random_value() % n as u32) as i32;
            let point = [
                x + draw(width) - width / 2,
                y + draw(depth) - depth / 2,
                draw(height),
            ];
            if IsMyControlObject(r) {
                let start = w.instances.len();
                let source = &gun.emitters[0];
                source.emit(
                    &mut Emitter::new(now),
                    w,
                    now,
                    point.map(|n| n as f32),
                    point[0] >= x,
                    || r.damage.random_value(),
                )?;
                for obj in &mut w.instances[start..] {
                    self.install(r, m, gun, obj)?;
                    if let Some(owner) = r.network_identity {
                        source.register_emission(obj, owner)?;
                    }
                }
            }
            if quality != 0 && r.resources.gunner_weapon == Some(GunnerWeapon::Rifle) {
                for dust in &self.dust {
                    let reference = r.network_identity.map(|id| GraphicReference {
                        object: GraphicObject::Network(id),
                        before: true,
                    });
                    w.effects.push(dust.referenced(
                        now,
                        [point[0], point[1], 100],
                        GetDirection(&r.resources) == MovementDirection::Right,
                        reference,
                    )?);
                }
            }
            r.resources.play(&gun.info.strings[3]);
        }
        if !self.flashed
            && r.resources
                .motions
                .motion_snapshot()
                .is_some_and(|b| GetCurrentFrameIndex(&b) >= self.motion.first[pose] + 2)
        {
            self.flashes(r, w, pose)?;
            self.flashed = true;
        }
        Ok(())
    }
}

/// 67790B…6779C5 追加物理倍率，写入人型伤害率。女枪另从当前直接攻击取推力与半浮空力。
pub(super) fn install_bullet(
    attack: &mut crate::attack::AttackInfo,
    r: &CharacterRuntime,
    m: &mut SkillModifierChain,
    female: bool,
) -> Result<()> {
    let skill = GetSkill(&r.skills, ID).context("missing RandomShoot")?;
    attack.damage_bonus = GetCurrentAttackBonusRate(attack)
        .wrapping_add(GetAttackBonusRate(skill, 0, Some(m)).wrapping_sub(100));
    attack.human_damage_rate = GetIntData(skill, 3, Some(m)) as f32;
    if female {
        attack.lift_up = r.resources.motions.attack.lift_up / 2;
        attack.push_aside = r.resources.motions.attack.push_aside;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
