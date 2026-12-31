//! 61592D 的五个 CNPriest 工厂。角色只负责生成，主体碰撞、附层和退场都在物件世界推进。

const ATTACK_START: u8 = crate::passive_object::state::FIRST_CUSTOM;
const ATTACK_RELEASE: u8 = 3;
const JUDGEMENT_FINISH: u8 = 4;
const JUDGEMENT_END: u8 = 5;

use crate::character::active_status::ActiveStatus;
use crate::global::animation::{GetAnimationFrameIndex, GetFrameStartTime, IsEnd};
use crate::global::attack::{SetCurrentAttackBonusRate, SetCurrentAttackPower};
use super::*;
mod judgement;
mod spear;
use crate::{
    character::active_status::ActiveStatusSource,
    interval_timer::IntervalTimer,
    particle_scene::{GraphicSource, MotionEmitter},
};

pub(crate) struct Template {
    pub(crate) definition: Arc<ObjectDefinition>,
    pub(crate) motion: Option<Arc<ParticleDocument>>,
    clips: Vec<AttachedClip>,
    swords: Option<Box<judgement::Swords>>,
    second: Option<AttackInfo>,
    particles: Vec<Arc<GraphicSource>>,
}

impl Template {
    /// 6A6F50、6A8630、6B23B0、6AC530 依赖的槽以原始顺序载入，不对同文件名的独立槽去重。
    pub(crate) fn load(a: &Archive, index: u32) -> Result<Self> {
        use factory::Class::*;
        let d = Arc::new(ObjectDefinition::load(a, index)?);
        let (count, motion, ptl): (_, _, &[&str]) = match &d.class {
            CNDeflectWall => (14, None, &["deflectwall"]),
            CNFlashGlobe => (5, Some("flashglobe"), &[]),
            CNSpearOfVictory => (3, Some("spearofvictory"), &[]),
            CNHammerOfContrition => (0, None, &[]),
            CNJudgement => (63, None, &["judgementbreak", "judgementglass"]),
            _ => anyhow::bail!("unexpected CNPriest object"),
        };
        ensure!(
            d.document.motions.len() == count,
            "invalid CNPriest motions {index}"
        );
        let clips = d
            .document
            .motions
            .iter()
            .map(|name| AttachedClip::load(a, &d.owner, name, 0, 1))
            .collect::<Result<_>>()?;
        let motion = motion
            .map(|n| moving::load_motion(a, &format!("character/priest/particle/{n}.ptl")))
            .transpose()?;
        let second = if matches!(d.class, CNFlashGlobe | CNJudgement) {
            d.additional_attack(a, 0)?
        } else {
            None
        };
        let particles = ptl
            .iter()
            .map(|n| {
                crate::global::particle::CreateParticleCreater(
                    a,
                    &format!("passiveobject/character/priest/particle/{n}.ptl"),
                )
            })
            .collect::<Result<_>>()?;
        let swords = matches!(d.class, CNJudgement)
            .then(|| judgement::Swords::load(a))
            .transpose()?;
        Ok(Self {
            definition: d,
            motion,
            clips,
            second,
            particles,
            swords,
        })
    }

    /// +FC 安装主动画。状态内的独立附层由 +104 和 +108 控制。
    fn main(&self, o: &mut PassiveObject, i: usize, now: i32, scale: f32) -> Result<()> {
        let mut clip = self.clips[i].clone();
        clip.scale_boxes(scale);
        o.motion_path = Some(clip.path.clone());
        o.animation = Some(clip.start(now, 0.)?.clock);
        o.attachment_frame = None;
        Ok(())
    }
    /// +104 的地面位、层次、相对坐标与结束卸载均属于当前实例。
    fn layer(
        &self,
        o: &mut PassiveObject,
        i: usize,
        now: i32,
        layer: i32,
        ground: bool,
        keep: bool,
        scale: f32,
        offset: [i32; 2],
    ) -> Result<()> {
        let mut sub = self.clips[i].start(now, 0.)?;
        // 6A860B 和 6AD102…6AD1D8 分别修改圣光球地面层、正义审判指定槽的动画实例。
        use factory::Class::{CNFlashGlobe, CNJudgement};
        match (&self.definition.class, i) {
            (CNJudgement, 2 | 17 | 21 | 39 | 40 | 56) => sub.clock.set_flip_type(1),
            (CNFlashGlobe, 1) | (CNJudgement, 3..=8 | 32 | 33 | 41..=44 | 57 | 58 | 60..=62) => {
                sub.clock.set_flip_type(3);
            }
            _ => {}
        }
        sub.offset = offset;
        sub.ground = ground;
        sub.layer = layer;
        sub.scale = scale;
        sub.clock.detach_on_finish = !keep;
        o.attached.push(sub);
        Ok(())
    }
    /// 保留每个动作槽的独立时钟，尤其是重复的天使风和爆光。
    fn sub<'a>(&self, o: &'a PassiveObject, i: usize) -> Option<&'a CNRDAnimation> {
        o.attached
            .iter()
            .find(|a| self.clips[i].owns(&a.clock))
            .map(|a| &a.clock)
    }
    /// 额外攻击信息另装固定值。重置命中历史，使爆炸可以独立命中。
    fn explosion(&self, o: &mut PassiveObject, damage: i32) -> Result<()> {
        let mut atk = self.second.clone().context("missing CNPriest finish ATK")?;
        SetCurrentAttackPower(&mut atk, damage as f32 * o.fixed_damage_scale);
        o.attack = Some(atk);
        o.attack_enabled = true;
        o.history.reset_for_attack();
        Ok(())
    }
}

pub(crate) struct Instance {
    template: Arc<Template>,
    started: i32,
    phase: Phase,
}

enum Phase {
    Wall {
        speed: i32,
        half: [i32; 2],
        height: i32,
        push_speed: i32,
        pulls: crate::character::pull::ContactPulls,
        duration: i32,
        opened: bool,
        broken: bool,
        previous: i32,
    },
    Globe {
        hits: IntervalTimer,
        duration: i32,
        damage: i32,
        radius: i32,
        stun: crate::attack::AttackActiveStatus,
        flashed: bool,
    },
    Spear {
        full: bool,
        remaining: i32,
        duration: i32,
        landed: bool,
        targets: BTreeMap<Identity, spear::Binding>,
    },
    Judgement {
        circle: Box<judgement::Circle>,
        scale: f32,
        hits: IntervalTimer,
        duration: i32,
        damage: [i32; 2],
        ended: bool,
        broken: usize,
        shake: Option<[i32; 2]>,
    },
}

impl PassiveObject {
    /// 同一个 15h 解码器服务于本地创建和验证后的远端物件。DWORD、WORD 都按小端且不对齐。
    pub(crate) fn install_crusader_attack(
        &mut self,
        t: Arc<Template>,
        data: &[u8],
        now: i32,
        shake: Option<[i32; 2]>,
    ) -> Result<()> {
        use factory::Class::*;
        ensure!(
            self.crusader_attack.is_none() && Arc::ptr_eq(&self.definition, &t.definition),
            "invalid CNPriest object"
        );
        let word = |i: usize| i32::from(u16::from_le_bytes([data[i], data[i + 1]]));
        let long = |i: usize| i32::from_le_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]);
        let atk = self.attack.as_mut().context("missing CNPriest attack")?;
        let damage = match self.definition.class {
            CNDeflectWall if data.len() == 18 => long(14),
            CNFlashGlobe if data.len() == 24 => self.level,
            CNSpearOfVictory if data.len() == 11 => {
                SetCurrentAttackBonusRate(atk, word(1) as i16 as i32);
                if data[0] >= 100 {
                    atk.hit_wav = "R_SQUARESWDC_HIT".into();
                }
                long(3)
            }
            CNHammerOfContrition if data.is_empty() => self.level,
            CNJudgement if data.len() == 14 => self.level,
            _ => anyhow::bail!("invalid CNPriest object data"),
        };
        SetCurrentAttackPower(atk, damage as f32 * self.fixed_damage_scale);
        let phase = match self.definition.class {
            CNDeflectWall => {
                // 6A7AD8、6A7ADF 清除移动碰撞销毁和中心边界位，消失由时间及盾的耐久决定。
                self.vanish_on_collision = false;
                self.bounded = false;
                self.received_state = Some(ATTACK_START);
                self.hp = Some(self.level);
                self.damage_box_enabled = true;
                t.main(self, 0, now, 1.)?;
                for offset in [[-78, 40], [78, -40]] {
                    t.layer(self, 6, now, 1, true, true, 1., offset)?;
                }
                self.class_sound("DW_OPEN");
                Phase::Wall {
                    speed: word(0),
                    half: [word(2), word(4)],
                    height: word(6),
                    push_speed: word(8),
                    pulls: Default::default(),
                    duration: long(10),
                    opened: false,
                    broken: false,
                    previous: now,
                }
            }
            CNFlashGlobe => {
                self.received_state = Some(ATTACK_START);
                t.layer(self, 0, now, -1, false, true, 1., [0; 2])?;
                t.layer(self, 1, now, 0, true, true, 1., [0; 2])?;
                Phase::Globe {
                    hits: IntervalTimer::new(word(0), -1, false, false),
                    duration: long(2),
                    damage: long(6),
                    radius: word(10),
                    stun: crate::attack::AttackActiveStatus {
                        status: ActiveStatus::Stun as i32,
                        probability: f32::from_bits(long(12) as u32),
                        level: f32::from_bits(long(16) as u32) as i32,
                        duration: long(20),
                        parameters: vec![],
                    },
                    flashed: false,
                }
            }
            CNSpearOfVictory => {
                let full = data[0] >= 100;
                if full {
                    t.main(self, 0, now, 1.)?;
                }
                Phase::Spear {
                    full,
                    remaining: self.level,
                    duration: long(7),
                    landed: false,
                    targets: BTreeMap::new(),
                }
            }
            CNJudgement => {
                ensure!(word(4) > 0, "invalid Judgement duration");
                self.received_state = Some(ATTACK_START);
                self.attack_enabled = false;
                let scale = word(0) as f32 * 0.0025;
                for i in 2..=8 {
                    t.layer(self, i, now, i as i32, true, true, scale, [0; 2])?;
                }
                Phase::Judgement {
                    circle: judgement::Circle::new(self, now),
                    scale,
                    hits: IntervalTimer::new(word(2), -1, false, true),
                    duration: word(4),
                    damage: [long(6), long(10)],
                    ended: false,
                    broken: 0,
                    shake,
                }
            }
            CNHammerOfContrition => return Ok(()),
            _ => unreachable!(),
        };
        self.crusader_attack = Some(Box::new(Instance {
            template: t,
            started: now,
            phase,
        }));
        Ok(())
    }

    /// 6A7518 护盾耐久为创建实参。消散后不再接收耐久变化。
    pub(super) fn deflect_hp(&self) -> Option<i32> {
        (matches!(self.definition.class, factory::Class::CNDeflectWall)
            && self.received_state == Some(ATTACK_START))
        .then_some(self.level)
    }
    /// 6A6C27 在真实耐久下降时播放一次受击附层。
    pub(super) fn deflect_hit(&mut self, now: i32) -> Result<()> {
        if let Some(v) = &self.crusader_attack {
            let t = v.template.clone();
            t.layer(self, 7, now, 1, false, false, 1., [0; 2])?;
            self.class_sound("DW_DEFENCE");
        }
        Ok(())
    }

    /// 6B21E0 只由非 STUCK 接触扣减穿刺次数，不截断 PTL 轨迹。
    pub(super) fn spear_contact(&mut self) {
        if let Some(Phase::Spear {
            remaining,
            landed: false,
            ..
        }) = self.crusader_attack.as_deref_mut().map(|v| &mut v.phase)
        {
            *remaining -= 1;
            if *remaining <= 0 {
                self.attack_enabled = false;
            }
        }
    }
    /// 6AC9F0 施法者停止引导后由场地决定何时转入天使阶段。
    pub(crate) fn end_judgement(&mut self) {
        if let Some(Phase::Judgement { ended, .. }) =
            self.crusader_attack.as_deref_mut().map(|v| &mut v.phase)
        {
            *ended = true;
        }
    }
    /// 766597 检查场地状态，无须等待天使退场。
    pub(crate) fn judgement_finished(&self) -> bool {
        self.dead || matches!(self.received_state, Some(JUDGEMENT_FINISH | JUDGEMENT_END))
    }

    /// 6A89F0 遍历活动对象。受体与球横坐标相同的情形无朝向限制。
    fn globe_flash(&mut self, radius: i32, stun: &crate::attack::AttackActiveStatus) {
        let point = self.position();
        let team = self.candidate().team;
        let source = self
            .inherited_attack
            .map(|s| s.status_source(self.local_identity()))
            .unwrap_or(ActiveStatusSource {
                identity: Some(self.local_identity()),
                level: self.source_level,
                ..Default::default()
            });
        for target in self.native_targets.iter() {
            let c = target.candidate;
            let [x, y, _] = c.position;
            if !c.alive
                || !team
                    .zip(c.team)
                    .is_some_and(|(a, b)| self.can_attack_team(a, b))
                || (x < point[0] && !c.right)
                || (x > point[0] && c.right)
                || ((point[0] - x) as f32).hypot((point[1] - y) as f32) as i32 > radius
            {
                continue;
            }
            self.native_target_commands.push(NativeTargetCommand {
                target: c.key,
                action: NativeTargetAction::TryActiveStatus {
                    slot: stun.clone(),
                    source,
                },
            });
        }
    }
    /// 942C54 在改变附层、伤害或耐久之前检查真实前置状态。重复包不重启任何计时器。
    pub(crate) fn accepts_crusader_state(&self, state: u8, args: &[i32]) -> Option<bool> {
        let source = self.received_state;
        Some(match &self.crusader_attack.as_deref()?.phase {
            Phase::Wall { .. } if state == crate::passive_object::state::DAMAGE => {
                matches!(args,[_,hp,_,_,_,a,b] if self.deflect_hp().is_some_and(|v|*hp<=v)&&u16::try_from(*a).is_ok()&&u16::try_from(*b).is_ok())
            }
            Phase::Wall { .. } | Phase::Globe { .. } => {
                source == Some(ATTACK_START) && state == ATTACK_RELEASE && args.is_empty()
            }
            Phase::Judgement { .. } => {
                matches!(
                    (source, state, args),
                    (Some(ATTACK_START), ATTACK_RELEASE, []) | (Some(ATTACK_START), JUDGEMENT_FINISH, [0]) | (Some(JUDGEMENT_FINISH), JUDGEMENT_END, [])
                ) || matches!((source,state,args),(Some(ATTACK_RELEASE),JUDGEMENT_FINISH,[ms]) if *ms>=0)
            }
            Phase::Spear { .. } => false,
        })
    }
    /// 6ACB25 切入天使阶段使用控制端报告的累计引导时间，观察端不按网络到达时间重复估算。
    pub(super) fn crusader_state(&mut self, state: u8, args: &[i32], now: i32) -> Result<()> {
        ensure!(
            self.accepts_crusader_state(state, args) == Some(true),
            "invalid Crusader object state"
        );
        let Some(mut v) = self.crusader_attack.take() else {
            return Ok(());
        };
        let result = v.transition(self, state, args, now);
        self.crusader_attack = Some(v);
        result.map(|_| ())
    }
    /// 每次只推进此实例。离场和命中回调可以独立取走同一个世界的其他实例。
    pub(super) fn advance_crusader_attack(
        &mut self,
        now: i32,
        live: bool,
        bodies: &[MovementBody],
        map: Option<&crate::world::CNRDMap>,
    ) -> Result<Option<[i32; 2]>> {
        let Some(mut state) = self.crusader_attack.take() else {
            return Ok(None);
        };
        let result = state.advance(self, now, live, bodies, map);
        self.crusader_attack = Some(state);
        result
    }
}

impl Instance {
    /// 6A733F、6A8BA0、6B20E0、6AC9F0 分别使用创建时刻或最近一次换段的相对时钟。
    fn advance(
        &mut self,
        o: &mut PassiveObject,
        now: i32,
        live: bool,
        bodies: &[MovementBody],
        map: Option<&crate::world::CNRDMap>,
    ) -> Result<Option<[i32; 2]>> {
        let t = &self.template;
        let elapsed = now.wrapping_sub(self.started);
        let frame = o
            .animation
            .as_ref()
            .and_then(|a| GetAnimationFrameIndex(a))
            .unwrap_or_default();
        let finished = o.animation.as_ref().is_some_and(|a| IsEnd(a));
        let pos = o.position();
        match &mut self.phase {
            Phase::Wall {
                speed,
                half,
                height,
                duration,
                opened,
                broken,
                previous,
                ..
            } => {
                if o.received_state == Some(ATTACK_START) {
                    for a in o.attached.iter_mut().filter(|a| a.ground) {
                        a.clock.alpha_override =
                            Some(((elapsed - 90).clamp(0, 180) * 255 / 180) as u8);
                    }
                    if frame >= 1 && !*opened {
                        *opened = true;
                        for i in 1..=5 {
                            t.layer(o, i, now, -(i as i32), false, true, 1., [0; 2])?;
                        }
                        o.play_motion_sound(10000, "DW_MOVE_LOOP");
                    }
                    let dir = if o.motion.right { 1 } else { -1 };
                    let team = o.candidate().team;
                    let blocked = bodies.iter().any(|b| {
                        if !matches!(b.key, Key::Character(_) | Key::Monster(_))
                            || team == Some(b.foot.team)
                        {
                            return false;
                        }
                        *opened
                            && wall_distance(dir, pos, *half, *height, b.foot.position)
                                .is_some_and(|d| d < 0)
                    });
                    if *opened && !blocked {
                        let dt = now.saturating_sub(*previous).max(0);
                        o.motion.position[0] += (*speed * dir) as f32 * dt as f32 / 1000.;
                    }
                    *previous = now;
                    if elapsed >= *duration || o.hp.is_some_and(|v| v <= 0) {
                        return self.request(o, ATTACK_RELEASE, &[], now);
                    }
                } else {
                    if !*broken && frame >= 1 {
                        crate::global::particle::AddParticleObject(MotionEmitter::new(
                            &t.particles[0],
                            [pos[0], pos[1], pos[2] + 70],
                            1.,
                            now,
                        ), &mut o.motion_emitters);
                        *broken = true;
                    }
                    if finished {
                        o.request_native_removal()?;
                    }
                }
            }
            Phase::Globe {
                hits,
                duration,
                radius,
                stun,
                flashed,
                ..
            } => {
                if o.received_state == Some(ATTACK_START) {
                    if hits.isOnEvent(elapsed) {
                        o.history.reset_for_attack();
                    }
                    if frame >= 2 && o.particle.is_none() {
                        let doc = t.motion.clone().context("missing FlashGlobe motion")?;
                        o.motion = moving::initial_motion(
                            &moving::movement(&doc, pos, o.motion.right)?,
                            now,
                        );
                        o.particle = Some(doc);
                    }
                    if finished {
                        let clock = o
                            .animation
                            .as_mut()
                            .context("missing FlashGlobe animation")?;
                        clock.seek_elapsed(GetFrameStartTime(clock, 2), now)?;
                        if let Some(sub) = o.attached.iter_mut().find(|a| t.clips[0].owns(&a.clock))
                        {
                            sub.clock
                                .seek_elapsed(GetFrameStartTime(&sub.clock, 2), now)?;
                        }
                    }
                    if elapsed >= *duration {
                        return self.request(o, ATTACK_RELEASE, &[], now);
                    }
                } else {
                    if !*flashed && frame >= 3 {
                        o.attached.retain(|a| !a.ground);
                        o.class_sound("FG_EXPLOSION");
                        o.globe_flash(*radius, stun);
                        *flashed = true;
                    }
                    if finished {
                        o.request_native_removal()?;
                    }
                }
            }
            Phase::Spear {
                landed,
                full,
                duration,
                targets,
                ..
            } => {
                targets.retain(|id, t| {
                    o.native_targets
                        .iter()
                        .any(|v| v.candidate.network == Some(*id) && v.candidate.alive)
                        && t.advance(pos, o.motion.right, map)
                });
                if !*landed && pos[2] <= 0 {
                    *landed = true;
                    self.started = now;
                    o.attack_enabled = false;
                    t.layer(o, 1 + usize::from(*full), now, 1, false, false, 1., [0; 2])?;
                } else if *landed && elapsed >= *duration {
                    o.request_native_removal()?;
                }
            }
            Phase::Judgement {
                circle,
                scale,
                hits,
                duration,
                ended,
                broken,
                ..
            } => {
                circle.advance(o, t, now, elapsed, o.received_state == Some(ATTACK_RELEASE))?;
                *ended |= !live;
                if o.received_state == Some(ATTACK_START) {
                    if !t.sub(o, 2).is_some_and(|a| IsEnd(a)) {
                        return Ok(None);
                    }
                    let ended = *ended;
                    return if ended {
                        self.request(o, JUDGEMENT_FINISH, &[0], now)
                    } else {
                        self.request(o, ATTACK_RELEASE, &[], now)
                    };
                }
                match o.received_state {
                    Some(ATTACK_START | ATTACK_RELEASE) => {
                        let age = now.wrapping_sub(self.started).clamp(0, *duration);
                        if hits.isOnEvent(age) {
                            o.attack_enabled = true;
                            o.history.reset_for_attack();
                        }
                        let finish = *ended || age >= *duration;
                        let n = (age * 3 / *duration) as usize;
                        while *broken < n {
                            let start = 9 + 2 * *broken;
                            for i in start..start + 2 {
                                t.layer(o, i, now, i as i32, true, false, *scale, [0; 2])?;
                            }
                            crate::global::particle::AddParticleObject(MotionEmitter::new(
                                &t.particles[0],
                                pos,
                                *scale,
                                now,
                            ), &mut o.motion_emitters);
                            *broken += 1;
                        }
                        if finish {
                            return self.request(o, JUDGEMENT_FINISH, &[age], now);
                        }
                    }
                    Some(JUDGEMENT_FINISH)
                        if t.sub(o, 18)
                            .is_some_and(|a| GetAnimationFrameIndex(a).is_some_and(|f| f >= 17) || IsEnd(a)) =>
                    {
                        return self.request(o, JUDGEMENT_END, &[], now);
                    }
                    Some(JUDGEMENT_END) if t.sub(o, 56).is_some_and(|a| IsEnd(a)) => {
                        o.request_native_removal()?
                    }
                    _ => {}
                }
            }
        }
        Ok(None)
    }
}

/// 6A6CF0 先检查 Y、Z，再在当前受体的 Y 处计算斜面和脚点的有符号距离。
fn wall_distance(
    dir: i32,
    wall: [i32; 3],
    half: [i32; 2],
    height: i32,
    point: [i32; 3],
) -> Option<i32> {
    let dy = point[1] - wall[1];
    let dx = dir * (point[0] - wall[0]) + dy * 2;
    (point[2] <= height && dy.abs() <= half[1] && dx.abs() <= half[0]).then_some(dx)
}

impl ObjectWorld {
    /// 6A7353 墙面展开后才参与牵引扫描。
    pub fn has_deflect_pull(&self) -> bool {
        self.instances.iter().any(|o| {
            !o.dead
                && o.deflect_hp().is_some()
                && matches!(
                    o.crusader_attack.as_deref().map(|v| &v.phase),
                    Some(Phase::Wall { opened: true, .. })
                )
        })
    }

    /// 6A7130、6A7687 按每名受体的 Y 单独投影前缘。S4 是 X 轴速度，Y 轴保持原值。
    pub(crate) fn collect_deflect_pulls(
        &mut self,
        now: i32,
        actors: &[crate::character::pull::PullActor],
        output: &mut Vec<([u16; 2], [i32; 2])>,
    ) {
        for o in &mut self.instances {
            if o.dead || o.deflect_hp().is_none() {
                continue;
            }
            let team = o.candidate().team;
            let pos = o.position();
            let dir = if o.motion.right { 1 } else { -1 };
            let Some(Phase::Wall {
                opened: true,
                height,
                half,
                push_speed,
                pulls,
                ..
            }) = o.crusader_attack.as_deref_mut().map(|v| &mut v.phase)
            else {
                continue;
            };
            pulls.follow(
                now,
                actors,
                |a| {
                    if team == Some(i32::from(a.point.team)) {
                        return None;
                    }
                    let [x, y, _] = a.point.position;
                    let dx = wall_distance(dir, pos, *half, *height, a.point.position)?;
                    Some(([x + dir * (half[0] - dx), y], [*push_speed, 0]))
                },
                output,
            );
        }
    }
}

impl Instance {
    /// 4FD040 控制端在 15 之后提交一次状态，单人和联机共用同一状态切换。
    fn request(
        &mut self,
        o: &mut PassiveObject,
        state: u8,
        args: &[i32],
        now: i32,
    ) -> Result<Option<[i32; 2]>> {
        if !o.native_controls() {
            return Ok(None);
        }
        if let Some([network_id, object_id]) = o.network_identity() {
            o.messages.push(
                dnf_protocol::peer::ObjectMessage::State(SetStatePacket {
                    network_id,
                    object_id,
                    state,
                    arguments: args.to_vec(),
                })
                .message()?,
            );
        }
        self.transition(o, state, args, now)
    }

    /// 6A78C5、6A89C3、6AD2B0 分别安装各自的动作槽和命中阶段，并保留已有来源。
    fn transition(
        &mut self,
        o: &mut PassiveObject,
        state: u8,
        args: &[i32],
        now: i32,
    ) -> Result<Option<[i32; 2]>> {
        let t = &self.template;
        let pos = o.position();
        match (&mut self.phase, state, args) {
            (Phase::Wall { .. }, ATTACK_RELEASE, []) => {
                o.attack_enabled = false;
                o.damage_box_enabled = false;
                o.stop_motion_sound();
                o.attached.clear();
                t.main(o, 8, now, 1.)?;
                for i in 9..=13 {
                    t.layer(o, i, now, -((i - 8) as i32), false, false, 1., [0; 2])?;
                }
                o.class_sound("DW_OUT");
                o.received_state = Some(ATTACK_RELEASE);
            }
            (Phase::Globe { damage, .. }, ATTACK_RELEASE, []) => {
                o.received_state = Some(ATTACK_RELEASE);
                o.particle = None;
                o.motion.velocity = [0.; 3];
                o.attached.retain(|a| a.ground);
                t.main(o, 3, now, 1.)?;
                t.layer(o, 4, now, -1, false, true, 1., [0; 2])?;
                t.layer(o, 2, now, 1, false, false, 1., [0; 2])?;
                t.explosion(o, *damage)?;
                o.class_sound("FG_EXREADY");
            }
            (
                Phase::Judgement {
                    circle,
                    scale,
                    hits,
                    ..
                },
                ATTACK_RELEASE,
                [],
            ) => {
                self.started = now;
                t.main(o, 0, now, *scale)?;
                o.received_state = Some(ATTACK_RELEASE);
                o.attack_enabled = false;
                hits.resetInstant(200);
                circle.advance(o, t, now, 0, true)?;
            }
            (
                Phase::Judgement {
                    circle,
                    scale,
                    damage,
                    duration,
                    broken,
                    ..
                },
                JUDGEMENT_FINISH,
                [ms],
            ) => {
                let age = (*ms).clamp(0, *duration);
                while *broken < 3 {
                    let start = 9 + 2 * *broken;
                    for i in start..start + 2 {
                        t.layer(o, i, now, i as i32, true, false, *scale, [0; 2])?;
                    }
                    crate::global::particle::AddParticleObject(MotionEmitter::new(&t.particles[0], pos, *scale, now), &mut o.motion_emitters);
                    *broken += 1;
                }
                o.received_state = Some(JUDGEMENT_FINISH);
                o.attack_enabled = false;
                o.animation = None;
                o.motion_path = None;
                damage[1] = damage[0]
                    + ((damage[1] - damage[0]) as i64 * i64::from(age) / i64::from(*duration))
                        as i32;
                circle.finish(o, t, now)?;
                t.angel(o, now)?;
            }
            (
                Phase::Judgement {
                    circle,
                    scale,
                    damage,
                    shake,
                    ..
                },
                JUDGEMENT_END,
                [],
            ) => {
                o.received_state = Some(JUDGEMENT_END);
                o.attached.retain(|a| !a.ground);
                t.main(o, 1, now, *scale)?;
                t.explosion(o, damage[1])?;
                circle.explosion(now, pos);
                for i in 39..=62 {
                    let layer = match i {
                        39 => 10,
                        40 => 9,
                        41..=43 => 8,
                        44 => 7,
                        45..=51 => 12,
                        52..=55 => 11,
                        _ => i as i32,
                    };
                    let dy = match i {
                        42 => -50,
                        43 => -100,
                        _ => 0,
                    };
                    t.layer(o, i, now, layer, i >= 56, i == 56, *scale, [0, dy])?;
                }
                crate::global::particle::AddParticleObject(MotionEmitter::new(&t.particles[1], pos, *scale, now), &mut o.motion_emitters);
                if o.native_controls() {
                    return Ok(shake.take());
                }
            }
            _ => anyhow::bail!("unexpected Crusader state transition"),
        }
        Ok(None)
    }
}
