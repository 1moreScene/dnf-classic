//! 603F70 → D867B4。远古粒子炮的状态、攻击时钟和 1Ah 通知。
/// 65D6E0 装置的 05 状态与角色的乘坐阶段、1Ah 计量条各自独立。
const WAITING: u8 = crate::passive_object::state::FIRST_CUSTOM;
const DEPLOYING: u8 = 3;
pub(crate) const SUB_BEAM: u8 = 4;
pub(crate) const MAIN_BEAM: u8 = 5;
const FINISHING: u8 = 6;

/// 每次进入新动作时重置；副炮第二次判交后仍须等到攻击动画结束。
#[derive(Clone, Copy, PartialEq, Eq)]
enum BeamStep {
    Pending,
    Started,
    SecondHit,
    Complete,
}

/// 65B7D0 由按键次数换算计量档。退出时另发零档以隐藏装置。
pub(crate) const GAUGE_EMPTY: u8 = 0;
pub(crate) const GAUGE_FULL: u8 = 3;

use crate::global::animation::{AnimationProc, IsEnd, ProcAnimation, Rewind};
use crate::global::attack::SetCurrentAttackPower;
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetXPos, GetYPos};
use super::*;
use crate::{character::pull::PullActor, interval_timer::IntervalTimer};
use dnf_protocol::peer::SkillEffectPacket;
use std::collections::BTreeMap;
mod layers;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Parameters {
    pub duration: u16,
    pub count: u8,
    pub presses: u8,
    pub dragon: f32,
    pub damage: [i32; 3],
    pub stuck: f32,
}
impl Parameters {
    /// 65E130 除数与 65B7D0 的插值终点必须有效。
    pub(crate) fn validate(self) -> Result<()> {
        ensure!(
            self.count != 0
                && self.presses != 0
                && self.duration >= u16::from(self.count)
                && self.dragon.is_finite()
                && self.dragon >= 0.
                && self.stuck.is_finite()
                && self.damage.iter().all(|v| *v >= 0),
            "invalid Ancient Trigger parameters"
        );
        Ok(())
    }
    /// 715E83…715F83，创建参数单独携带小束伤害。
    pub(crate) fn encode(self) -> Vec<u8> {
        let mut bytes = self.duration.to_le_bytes().to_vec();
        bytes.extend([self.count, self.presses]);
        bytes.extend(self.dragon.to_le_bytes());
        bytes.extend(self.damage[1].to_le_bytes());
        bytes.extend(self.damage[2].to_le_bytes());
        if self.stuck != 0. {
            bytes.extend(self.stuck.to_le_bytes());
        }
        bytes
    }
    /// 65E0E0 按附加区实长判断可选的命中修正。
    pub(crate) fn decode(sub: i32, bytes: &[u8]) -> Result<Self> {
        let mut r = dnf_protocol::Reader::new(bytes);
        let p = Self {
            duration: r.u16()?,
            count: r.u8()?,
            presses: r.u8()?,
            dragon: f32::from_bits(r.u32()?),
            damage: [sub, r.u32()?.try_into()?, r.u32()?.try_into()?],
            stuck: if bytes.len() == 20 {
                f32::from_bits(r.u32()?)
            } else {
                0.
            },
        };
        r.finish()?;
        p.validate()?;
        Ok(p)
    }
}

pub(super) struct Resources {
    clips: Vec<AttachedClip>,
    muzzle: Vec<[i32; 2]>,
    attack: [AttackInfo; 3],
    velocity: i32,
    fire: Vec<Arc<crate::particle_scene::GraphicSource>>,
    poles: Vec<AttachedClip>,
    disappear: [EffectClip; 4],
}
impl Resources {
    /// 65D3E0 通过工厂预装原表。副炮同路径的八项使用各自帧时钟和坐标。
    pub(super) fn load(a: &Archive, owner: &str, d: &PassiveObjectDocument) -> Result<Box<Self>> {
        ensure!(d.motions.len() >= 98, "incomplete Ancient Trigger");
        let clips = d
            .motions
            .iter()
            .map(|name| AttachedClip::load(a, owner, name, 0, 0))
            .collect::<Result<Vec<_>>>()?;
        let atk = |i: usize| -> Result<AttackInfo> {
            ResourceCheck {
                strict: true,
                ..Default::default()
            }
            .attack(
                a,
                &relative(
                    owner,
                    d.attacks.get(i).context("missing Ancient Trigger attack")?,
                )?,
            )?
            .context("missing Ancient Trigger ATK")
        };
        let poles = [
            "pole",
            "poleflash1",
            "poleflash2",
            "poleflash3",
            "polegauge",
            "poledodge",
        ]
        .iter()
        .map(|name| {
            AttachedClip::load(
                a,
                owner,
                &format!("animation/ancienttrigger/{name}.ani"),
                0,
                0,
            )
        })
        .collect::<Result<_>>()?;
        let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/gunner.sd")?)?;
        macro_rules! vanish {
            ($n:literal) => {
                EffectClip::load(
                    a,
                    concat!(
                        "passiveobject/character/gunner/animation/ancienttrigger/disappear",
                        $n,
                        ".ani"
                    ),
                )?
            };
        }
        Ok(Box::new(Self {
            muzzle: Animation::parse_for_playback(&a.read(&clips[30].path)?)?
                .frames
                .into_iter()
                .map(|f| f.image_position)
                .collect(),
            clips,
            attack: [atk(0)?, atk(1)?, atk(2)?],
            velocity: sd.int("at y velocity")?,
            fire: (1..=4)
                .map(|i| {
                    crate::global::particle::CreateParticleCreater(
                        a,
                        &format!("passiveobject/common/particle/fireexplosionparticle{i}.ptl"),
                    )
                })
                .collect::<Result<_>>()?,
            poles,
            disappear: [vanish!("1"), vanish!("2"), vanish!("3"), vanish!("4")],
        }))
    }
}

pub(super) struct Trigger {
    data: Parameters,
    start: i32,
    step: BeamStep,
    count: u8,
    gauge: u8,
    local_view: bool,
    background: Vec<AttachedAnimation>,
    last_shake: Option<(i32, i32)>,
    hit: IntervalTimer,
    burst: IntervalTimer,
    stopped: bool,
    gone: bool,
    before_dragon: Option<f32>,
    pulls: BTreeMap<Identity, (i32, [f32; 2])>,
}

impl Trigger {
    /// 548E20 和 +114 的本机视角判断。满蓄持续震屏要等上一段结束才再申请。
    fn shake(&mut self, object: &mut PassiveObject, now: i32, [power, duration]: [i32; 2]) {
        if !self.local_view {
            return;
        }
        self.last_shake = Some((now, duration));
        object.outputs.push((
            object.id,
            object.position(),
            object.motion.right,
            Command::Shake([power, duration]),
        ));
    }
}

impl PassiveObject {
    /// 65BB26 的地图本机角色不包括同控制席的 APC。
    pub(crate) fn ancient_view(&mut self, local: bool) {
        if let Some(t) = &mut self.ancient_trigger {
            t.local_view = local;
        }
    }

    /// 65BB49 取 96、97 的点锚，朝左时交换两边。只有当前本机主人的背景交给画布。
    pub fn ancient_background(&self) -> &[AttachedAnimation] {
        self.ancient_trigger
            .as_ref()
            .filter(|t| t.local_view)
            .map_or(&[], |t| t.background.as_slice())
    }

    /// 65E3F9 首态 2 为创建的一部分，不另发一次 05。
    pub(crate) fn start_ancient_trigger(&mut self, p: Parameters, now: i32) -> Result<()> {
        p.validate()?;
        let factory::Class::CNAncientTrigger(d) = &self.definition.class else {
            anyhow::bail!("invalid Ancient Trigger class")
        };
        self.attack_enabled = false;
        self.received_state = Some(WAITING);
        self.ancient_trigger = Some(Box::new(Trigger {
            data: p,
            start: now,
            step: BeamStep::Pending,
            count: 0,
            gauge: GAUGE_EMPTY,
            local_view: false,
            background: Vec::new(),
            last_shake: None,
            hit: IntervalTimer::new(
                i32::from(p.duration) / i32::from(p.count),
                i32::from(p.count) - 1,
                false,
                false,
            ),
            burst: IntervalTimer::new(80, 3, true, true),
            stopped: false,
            gone: false,
            before_dragon: None,
            pulls: BTreeMap::new(),
        }));
        layers::poles(&mut self.attached, d, now, GAUGE_EMPTY)
    }

    /// 65D374 由来源退出动作通知物件。接收席等控制端的状态消息。
    pub(crate) fn detach_ancient_trigger(&mut self) {
        if let Some(s) = self.ancient_trigger.as_mut() {
            s.stopped = true;
        }
    }

    /// 65B860 镜头按炮体朝向和蓄电状态取点。
    pub(crate) fn ancient_camera_x(&self, now: i32) -> Option<i32> {
        let s = self.ancient_trigger.as_ref()?;
        let dx = match self.received_state? {
            WAITING => 50,
            DEPLOYING => GetUniformVelocity(50., 250., now.wrapping_sub(s.start), 300),
            _ if s.gauge == GAUGE_FULL => 400,
            _ => 250,
        };
        Some(GetXPos(self) + if self.motion.right { dx } else { -dx })
    }

    /// 65B7D0 用本次计数与上限的比例决定显示档，只有跨档才发送。
    pub(crate) fn press_ancient_trigger(&mut self, now: i32) -> Result<()> {
        if !self.native_controls() || self.received_state != Some(MAIN_BEAM) {
            return Ok(());
        }
        let Some(s) = self.ancient_trigger.as_mut() else {
            return Ok(());
        };
        if s.stopped || s.count >= s.data.presses {
            return Ok(());
        }
        s.count += 1;
        let stage = (u16::from(s.count) * u16::from(GAUGE_FULL) / u16::from(s.data.presses)) as u8;
        if stage > s.gauge {
            self.send_ancient_effect(stage, now)?;
        }
        Ok(())
    }

    /// 4F8E50 发 1Ah 时来源为物件自身，单人和控制方同样消费一次。
    fn send_ancient_effect(&mut self, stage: u8, now: i32) -> Result<()> {
        if self.ancient_effect(stage, now)?
            && let Some(identity) = self.peer_id
        {
            self.messages.push(
                SkillEffectPacket {
                    identity,
                    skill: stage,
                    data: [],
                }
                .message(),
            );
        }
        Ok(())
    }

    /// 65E500 的通知 0 由场景接手消失动画，3 切满蓄攻击，不重置已命中目标。
    pub(crate) fn ancient_effect(&mut self, stage: u8, now: i32) -> Result<bool> {
        let def = self.definition.clone();
        let factory::Class::CNAncientTrigger(d) = &def.class else {
            return Ok(false);
        };
        let point = self.position();
        let Some(s) = self.ancient_trigger.as_mut() else {
            return Ok(false);
        };
        if s.gone {
            return Ok(false);
        }
        if stage == GAUGE_EMPTY {
            if self.received_state != Some(FINISHING) {
                return Ok(false);
            }
            s.gone = true;
            self.ancient_disappear(d, now)?;
            return Ok(true);
        }
        if stage > GAUGE_FULL || stage <= s.gauge || self.received_state != Some(MAIN_BEAM) {
            return Ok(false);
        }
        s.gauge = stage;
        layers::poles(&mut self.attached, d, now, stage)?;
        if stage == GAUGE_FULL {
            let p = s.data;
            if s.local_view {
                for i in 0..2 {
                    let mut a = d.clips[96 + i].start(now, 0.)?;
                    a.offset = [
                        if (i == 0) == self.motion.right {
                            0
                        } else {
                            crate::world::VIEW_WIDTH
                        },
                        0,
                    ];
                    s.background.push(a);
                }
                self.outputs
                    .push((self.id, point, self.motion.right, Command::Shake([15, 200])));
                s.last_shake = Some((now, 200));
            }
            self.ancient_attack(d, p, 2);
            self.ancient_full_layers(d, now)?;
            self.play_motion_sound(10000, "ATRIGGER_3BEAM_LOOP");
            self.class_sound("ATRIGGER_3BEAM_SHOT");
            self.class_sound("FG_ATRIGGER_FULL");
        }
        Ok(true)
    }

    /// 65DC5D、65DCB7、65C3D9 切换 ATK 副本，原创建的等级伤害不重新采样。
    fn ancient_attack(&mut self, d: &Resources, p: Parameters, slot: usize) {
        let mut atk = d.attack[slot].clone();
        SetCurrentAttackPower(&mut atk, p.damage[slot] as f32);
        atk.stuck += p.stuck;
        self.attack = Some(atk);
    }

    /// 65C950 与 65C9A0 包围一次受体结算；恢复原值不做反向浮点除法。
    pub(crate) fn ancient_dragon(&mut self, dragon: bool, before: bool) {
        let Some(s) = self.ancient_trigger.as_mut() else {
            return;
        };
        let Some(atk) = self.attack.as_mut() else {
            return;
        };
        if let Some(v) = s.before_dragon.take() {
            SetCurrentAttackPower(atk, v);
        }
        if before && dragon && self.received_state == Some(MAIN_BEAM) {
            s.before_dragon = Some(atk.damage);
            atk.damage *= s.data.dragon;
        }
    }

    /// 65CA30 只记录小束第二轮的有效接触。牵引不改变受体的动作或朝向。
    pub(crate) fn ancient_pull_hit(&mut self, id: Identity, stuck: bool, fixture: bool, now: i32) {
        if !stuck
            && !fixture
            && self.received_state == Some(SUB_BEAM)
            && let Some(s) = self.ancient_trigger.as_mut()
            && matches!(s.step, BeamStep::SecondHit | BeamStep::Complete)
        {
            s.pulls.entry(id).or_insert((now, [0.; 2]));
        }
    }

    /// 65CA30 已有有效接触才需要牵引快照，未命中、STUCK 或已经清空的炮体均无需扫描。
    pub(crate) fn has_ancient_pull(&self) -> bool {
        !self.dead && self.ancient_trigger.as_ref().is_some_and(|s| !s.pulls.is_empty())
    }

    /// 5AC180 复用逐像素位移余数，Y 速度取 Gunner.sd，目标消失或进入固定状态时解绑。
    pub(crate) fn ancient_pulls(
        &mut self,
        now: i32,
        targets: &[PullActor],
        out: &mut Vec<(Identity, [i32; 2])>,
    ) {
        let y = GetYPos(self);
        let factory::Class::CNAncientTrigger(d) = &self.definition.class else {
            return;
        };
        let Some(s) = self.ancient_trigger.as_mut() else {
            return;
        };
        s.pulls.retain(|id, (last, fraction)| {
            let Some(t) = targets
                .iter()
                .find(|t| t.point.identity == *id && !t.fixture && !t.point.excluded)
            else {
                return false;
            };
            let pos = t.point.position;
            let dt = now.wrapping_sub(*last);
            if dt > 0 {
                let delta = crate::character::pull::displacement(
                    pos,
                    [pos[0], y],
                    [0, d.velocity],
                    dt,
                    fraction,
                );
                *last = now;
                if delta[1] != 0 {
                    out.push((*id, delta));
                }
            }
            pos[1] != y
        });
    }

    /// 65D6E0 的创建首态 2 已由 15h 安装，重放或倒序 05 不能重启判交及退场时钟。
    pub(crate) fn accepts_ancient_state(&self, next: u8, args: &[i32]) -> bool {
        args.is_empty()
            && self.ancient_trigger.is_some()
            && matches!(
                (self.received_state, next),
                (Some(WAITING), DEPLOYING) | (Some(DEPLOYING), SUB_BEAM) | (Some(SUB_BEAM), MAIN_BEAM) | (Some(WAITING..=MAIN_BEAM), FINISHING)
            )
    }

    /// 65D6E0 的阶段通知只允许前进，任何未结束阶段可因来源丢失直接进入 6。
    pub(super) fn ancient_state(&mut self, next: u8, now: i32) -> Result<bool> {
        let def = self.definition.clone();
        let factory::Class::CNAncientTrigger(d) = &def.class else {
            return Ok(false);
        };
        ensure!(
            self.accepts_ancient_state(next, &[]),
            "invalid Ancient Trigger transition"
        );
        let s = self
            .ancient_trigger
            .as_mut()
            .context("unbound Ancient Trigger")?;
        self.received_state = Some(next);
        s.start = now;
        s.step = BeamStep::Pending;
        let p = s.data;
        self.attack_enabled = false;
        match next {
            DEPLOYING => self.ancient_body(d, now)?,
            SUB_BEAM => {
                // 65CB30 的副炮分别在第 11、13 帧重开判交。
                self.begin_contact_series(2);
                self.ancient_attack(d, p, 0);
                self.history.reset_for_attack();
            }
            MAIN_BEAM => {
                s.hit.reset();
                self.begin_contact_series(usize::from(p.count));
                self.ancient_attack(d, p, 1);
                self.history.reset_for_attack();
                self.ancient_prepare_main(d, now)?;
            }
            FINISHING => {
                s.pulls.clear();
                self.notified_contacts = None;
                s.burst.reset();
                let full = s.gauge == GAUGE_FULL;
                self.stop_motion_sound();
                self.animation = None;
                self.motion_path = None;
                self.ancient_end_layers(d, now, full)?;
                self.class_sound(if full {
                    "ATRIGGER_3BEAM_FIN"
                } else {
                    "ATRIGGER_2BEAM_FIN"
                });
            }
            _ => unreachable!(),
        }
        Ok(true)
    }

    /// 65CB30 主体只提供判交，显示附层在 +FC 切换期间保留原来的时钟。
    fn ancient_hit_motion(&mut self, d: &Resources, id: usize, now: i32) -> Result<()> {
        let clip = &d.clips[id];
        let layers = std::mem::take(&mut self.attached);
        self.install_motion(clip.path.clone(), Some(clip.clip.clone()), now)?;
        self.attached = layers;
        self.attack_enabled = true;
        Ok(())
    }

    /// 65CB30 至 65D3C5 炮体自己的 +194，两个席位均推进动画；仅控制者请求换段和注销。
    pub(super) fn advance_ancient(&mut self, now: i32, alive: bool) -> Result<()> {
        let def = self.definition.clone();
        let factory::Class::CNAncientTrigger(d) = &def.class else {
            return Ok(());
        };
        let Some(mut s) = self.ancient_trigger.take() else {
            return Ok(());
        };
        let stage = self
            .received_state
            .context("missing Ancient Trigger state")?;
        let age = now.wrapping_sub(s.start);
        for a in &mut s.background {
            AnimationProc(&mut a.clock, now)?;
        }
        s.background.retain(|a| !IsEnd(&a.clock));
        let mut next = None;
        let mut retire = false;
        match stage {
            WAITING if age >= 160 => next = Some(DEPLOYING),
            DEPLOYING => {
                self.ancient_sub_offsets(d);
                let (frame, end) = self.ancient_frame(d, 5);
                if frame >= 1 && s.step == BeamStep::Pending {
                    s.step = BeamStep::Started;
                    s.shake(self, now, [15, 100]);
                }
                if frame >= 6 && s.step == BeamStep::Started {
                    s.step = BeamStep::SecondHit;
                    s.shake(self, now, [5, 200]);
                    self.ancient_hit_motion(d, 0, now)?;
                    if let Some(a) = &mut self.attack {
                        a.stuck += s.data.stuck;
                    }
                    self.ancient_appear(d, now)?;
                }
                if end {
                    next = Some(SUB_BEAM);
                }
            }
            SUB_BEAM => {
                self.ancient_sub_offsets(d);
                let (frame, end) = self.ancient_frame(d, 30);
                self.ancient_sub_lasers(d, frame, now, None)?;
                if frame >= 11 && s.step == BeamStep::Pending {
                    self.ancient_hit_motion(d, 1, now)?;
                    self.play_motion_sound(10000, "ATRIGGER_1BEAM_LOOP");
                    s.step = BeamStep::Started;
                }
                if frame >= 13 && s.step == BeamStep::Started {
                    self.history.reset_for_attack();
                    if let Some(a) = &mut self.animation {
                        Rewind(a, now)?;
                        ProcAnimation(a, now)?;
                    }
                    s.step = BeamStep::SecondHit;
                }
                if s.step == BeamStep::SecondHit && self.animation.as_ref().is_some_and(|a| IsEnd(a)) {
                    self.attack_enabled = false;
                    self.animation = None;
                    s.step = BeamStep::Complete;
                }
                if end {
                    next = Some(MAIN_BEAM);
                }
            }
            MAIN_BEAM => {
                self.ancient_sub_lasers(d, 14, now, Some(age))?;
                if s.step == BeamStep::Pending && self.ancient_frame(d, 53).1 {
                    self.ancient_hit_motion(d, 2, now)?;
                    self.ancient_main_layers(d, now)?;
                    s.shake(self, now, [15, 100]);
                    self.play_motion_sound(10000, "ATRIGGER_2BEAM_LOOP");
                    self.class_sound("ATRIGGER_2BEAM_SHOT");
                    s.step = BeamStep::Started;
                }
                if s.gauge == GAUGE_FULL
                    && s.last_shake
                        .is_none_or(|(t, duration)| now.wrapping_sub(t) >= duration)
                {
                    s.shake(self, now, [4, 200]);
                }
                if s.step == BeamStep::Started && s.hit.isOnEvent(age) {
                    self.history.reset_for_attack();
                }
                if s.hit.count() >= s.hit.getEventMaxCount()
                    && s.hit.getLastEventTime().is_some_and(|t| age >= t + 200)
                {
                    next = Some(FINISHING);
                }
            }
            FINISHING => {
                if s.burst.isOnEvent(age) {
                    let [x, y, z] = self.position();
                    let (dx, dz) =
                        [(110, 80), (-20, 120), (220, 130)][s.burst.count() as usize - 1];
                    let at = [x + if self.motion.right { dx } else { -dx }, y, z + dz];
                    for fire in &d.fire {
                        crate::global::particle::AddParticleObject(crate::particle_scene::MotionEmitter::new(
                                fire, at, 1.2, now,
                            ), &mut self.motion_emitters);
                    }
                    s.shake(self, now, [3, 50]);
                    self.class_sound("FIRE_EXPLOSION_CREATE");
                }
                retire = age >= 500;
            }
            _ => {}
        }
        if stage != FINISHING && (!alive || s.stopped) {
            next = Some(FINISHING);
        }
        self.ancient_trigger = Some(s);
        if self.native_controls() {
            if retire {
                self.send_ancient_effect(GAUGE_EMPTY, now)?;
                self.destroy()?;
            } else if let Some(state) = next {
                if let Some(queue) = &mut self.action_requests {
                    queue.push(state);
                }
                self.ancient_state(state, now)?;
            }
        }
        Ok(())
    }
}
