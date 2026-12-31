//! 610710 的 22273、22274 和 22275…22277。定点子弹没有运动块，刀刃的两次飞行各有一份 PTL。
/// 684F10 第二次飞行时记录刀刃轨迹，末段只画已有轨迹。
const TRACE_OUTBOUND: u8 = crate::passive_object::state::FIRST_CUSTOM;
const TRACE_SAMPLING: u8 = 3;
const TRACE_FADE: u8 = 4;

use crate::global::animation::SetfRotateAngle;
use crate::global::motion::GetUniformVelocity;
use super::*;
use dnf_protocol::peer::{ObjectMessage, SetStatePacket};

/// 610710 的两把旋转刀刃和站立、前冲、空中三种子弹。工厂使用 DWORD，15h 只发送 WORD。
pub const TWIN_BLADE: u32 = 22273;
pub const TWIN_TRACE: u32 = 22274;
pub const TWIN_GUN: u32 = 22275;
pub const TWIN_DASH_GUN: u32 = 22276;
pub const TWIN_JUMP_GUN: u32 = 22277;

pub(super) struct Blade {
    motion: Arc<ParticleDocument>,
    delay: Option<i32>,
    term: i32,
    hit: EffectClip,
    trail: Vec<EffectClip>,
}
struct Repeated {
    offset: [i32; 3],
    remaining: u8,
    last: i32,
    issued: u8,
    delivered: direct::Receipts,
}
pub(super) struct Flight {
    start: i32,
    lifetime_ms: i32,
    yaw: i16,
    count: u8,
    hits: BTreeMap<Identity, Repeated>,
    visual: SeededRandom,
    trail: Option<std::cell::RefCell<launcher_bomb::CNDrawFootprint>>,
}

impl Blade {
    /// 6850DC、685408 使用同一个运动脚本。只有 602BD0 读取追击间隔和出现延迟。
    pub(super) fn load(a: &Archive, trace: bool) -> Result<Box<Self>> {
        let motion = moving::load_motion(a, "character/gunner/particle/twingunbladegunhawk.ptl")?;
        let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/gunner.sd")?)?;
        let delay = if trace {
            Some(sd.int("tb gunhawk trace delay")?)
        } else {
            None
        };
        let hit = EffectClip::load(
            a,
            "passiveobject/character/gunner/animation/twingunblade/gunhawkhit.ani",
        )?;
        let mut trail = Vec::new();
        if trace {
            for path in [
                "passiveobject/character/gunner/animation/twingunblade/gunhawktrace1.ani",
                "passiveobject/character/gunner/animation/twingunblade/gunhawktrace2.ani",
                "passiveobject/character/gunner/animation/twingunblade/gunhawktrace3.ani",
                "passiveobject/character/gunner/animation/twingunblade/gunhawktrace4.ani",
            ] {
                trail.push(EffectClip::load(a, path)?);
            }
        }
        Ok(Box::new(Self {
            trail,
            motion,
            delay,
            term: sd.int("tb gunhawk trace hit term")?,
            hit,
        }))
    }

    /// 684E50、684FD0 的运动时长是四字节，角度符号扩展，追加弹的次数按无符号字节读取。
    pub(super) fn read(&self, r: &mut dnf_protocol::Reader<'_>) -> Result<Box<Flight>> {
        let lifetime_ms = r.u32()? as i32;
        let yaw = r.u16()? as i16;
        let count = if self.delay.is_some() { r.u8()? } else { 0 };
        Ok(Box::new(Flight {
            lifetime_ms,
            yaw,
            count,
            start: 0,
            hits: BTreeMap::new(),
            visual: SeededRandom {
                seed: INITIAL_GLOBAL_RANDOM_SEED,
            },
            trail: None,
        }))
    }
}

impl Flight {
    /// 685060 与 685370 进入状态 2，后发刀刃先移除主体，不能在等待期间碰撞。
    pub(super) fn install(&mut self, o: &mut PassiveObject) -> Result<()> {
        self.start = o.last;
        self.visual = o.random;
        o.received_state = Some(TRACE_OUTBOUND);
        let factory::Class::TwinBlade(b) = &o.definition.class else {
            anyhow::bail!("invalid TwinGunblade owner")
        };
        if b.delay.is_some() {
            // 602C45 → 685A40。八个模板按 i & 3 取图，分别给 AD8EB0 整数角，不占用命中随机序列。
            let mut random = o.random;
            let rotations = (0..8)
                .map(|_| {
                    let n =
                        crate::random::next_time_random(None, &mut random, &mut || o.last as u32)
                            % 100;
                    let angle = GetUniformVelocity(-10., 10., n as i32, 99);
                    crate::global::math::ToRadian(angle as f64) as f32
                })
                .collect();
            self.trail = Some(std::cell::RefCell::new(
                launcher_bomb::CNDrawFootprint::ordered(0., random, rotations),
            ));
            self.visual = random;
            o.install_motion(String::new(), None, o.last)
        } else {
            self.launch(o, o.last)
        }
    }

    /// 521F20 使用当前三轴原点、朝向和 +4C 角度，投射物积分、地图裁剪交给公共运动块。
    fn launch(&self, o: &mut PassiveObject, now: i32) -> Result<()> {
        let factory::Class::TwinBlade(b) = &o.definition.class else {
            anyhow::bail!("invalid TwinGunblade motion")
        };
        let mut p = moving::movement(&b.motion, o.position(), o.motion.right)?;
        p.rotation[0] = self.yaw;
        o.install_particle_motion(b.motion.clone(), &p, 0, now)
    }
}

impl PassiveObject {
    /// 68520A 的动作通知由控制席发出，双方在 6853D7 选择原 OBJ 的基本动作。
    pub(super) fn twin_state(&mut self, state: u8, now: i32) -> Result<()> {
        ensure!(
            self.definition.index == TWIN_TRACE && self.received_state == Some(TRACE_OUTBOUND) && state == TRACE_SAMPLING,
            "invalid trace state"
        );
        let b = &self.definition.basic;
        self.install_motion(b.path.clone(), b.clip.clone(), now)?;
        let f = self
            .additional
            .twin
            .take()
            .context("missing TwinGunblade movement")?;
        f.launch(self, now)?;
        self.additional.twin = Some(f);
        self.received_state = Some(state);
        Ok(())
    }

    /// 685BD0 按受体身份登记一次，以原接触中心相对受体原点的位移保留后续接触。
    pub(super) fn twin_impact(
        &mut self,
        contact: crate::collision::CollisionBox,
        t: &ContactTarget,
        now: i32,
    ) -> Result<()> {
        let hit = match &self.definition.class {
            factory::Class::TwinBullet(hit) => hit,
            factory::Class::TwinBlade(b) => &b.hit,
            _ => return Ok(()),
        };
        let point = contact.center();
        if let Some(f) = &mut self.additional.twin
            && f.count > 0
            && let Some(id) = t.identity
        {
            f.hits.entry(id).or_insert_with(|| Repeated {
                offset: std::array::from_fn(|i| point[i] - t.position[i]),
                remaining: f.count - 1,
                last: now,
                issued: 0,
                delivered: Default::default(),
            });
        }
        // 685755、685976、685E76 的 Y 取受体 +9C，指定追击登记仍保存三轴接触中心。
        let mut fx =
            hit.CreateDrawOnlyObject(now, [point[0], t.position[1], point[2]], self.motion.right)?;
        // 6148B9、6148F5、614931 → 602A80 → 5EBA30。三种枪口共用一个类型，+87C 对应 0、1、2。
        match self.definition.index {
            TWIN_BLADE | TWIN_TRACE => {
                // 6859AC、685EB2 → D248F4+14C → 4A5EC0，4A73D4 交 AD7AA0 叠加实例角度。
                if let Some(f) = &mut self.additional.twin {
                    let n =
                        crate::random::next_time_random(None, &mut f.visual, &mut || now as u32)
                            % 100;
                    SetfRotateAngle(
                        &mut fx.animation,
                        crate::random::interpolate_range(-0.8, 0.8, n as i32, 99) as f32,
                    );
                }
            }
            TWIN_DASH_GUN => {
                fx.right = true;
                if let Some(owner) = self
                    .native_targets
                    .iter()
                    .find(|target| Some(target.candidate.key) == self.master)
                {
                    let pos = self.position();
                    let src = owner.candidate.position;
                    SetfRotateAngle(
                        &mut fx.animation,
                        crate::global::math::Atan2(f64::from(pos[2] - src[2]), f64::from(pos[0] - src[0])) as f32,
                    );
                }
            }
            TWIN_JUMP_GUN => SetfRotateAngle(&mut fx.animation, -std::f32::consts::FRAC_PI_4),
            _ => {}
        }
        self.contact_effects.push(fx);
        Ok(())
    }

    /// 684E10、685180。每次至多提交一次指定目标命中，由 13h 的公共路径处理受击与伤害。
    pub(super) fn advance_twin(&mut self, now: i32) -> Result<()> {
        let controls = self.native_controls();
        let def = self.definition.clone();
        let factory::Class::TwinBlade(b) = &def.class else {
            return Ok(());
        };
        let Some(f) = &mut self.additional.twin else {
            return Ok(());
        };
        if let Some(delay) = b.delay
            && self.received_state == Some(TRACE_OUTBOUND)
        {
            if controls && now.wrapping_sub(f.start) >= delay {
                self.twin_state(TRACE_SAMPLING, now)?;
                if let Some([network_id, object_id]) = self.peer_id {
                    self.messages.push(
                        ObjectMessage::State(SetStatePacket {
                            network_id,
                            object_id,
                            state: TRACE_SAMPLING,
                            arguments: vec![],
                        })
                        .message()?,
                    );
                }
            }
            return Ok(());
        }
        // D22D94+2C → 4A23D0 读取 93D282 写回的 +9C，有效单位为毫秒。
        let remaining = f.lifetime_ms.wrapping_sub(self.motion.elapsed_ms(now));
        if controls && remaining <= 0 {
            return self.destroy();
        }
        // D83114+14 → 684D60…684E05 的 AD79D0 同时作用于主体及其 ETC 0，追击物件没有此覆盖。
        if b.delay.is_none() {
            let alpha = GetUniformVelocity(0., 255., remaining, 100);
            self.motion.alpha = alpha as f32 / 255.;
        }
        for (&id, hit) in &mut f.hits {
            if hit.remaining == 0 || now.wrapping_sub(hit.last) < b.term {
                continue;
            }
            if controls && let Some(t) = self.native_targets.iter().find(|t| {
                t.candidate.network == Some(id)
                    || matches!(t.candidate.key,Key::Monster(key)|Key::Character(key) if key==id)
            }) {
                let origin =
                    std::array::from_fn(|i| (t.candidate.position[i] + hit.offset[i]) as f32);
                hit.issued += 1;
                self.native_hits.push(NativeHit {
                    target: t.candidate.key,
                    contact: crate::collision::CollisionBox {
                        origin,
                        size: [0.; 3],
                    },
                    flags: [1, 1],
                });
            }
            hit.remaining -= 1;
            hit.last = hit.last.wrapping_add(b.term);
        }
        Ok(())
    }
}

impl PassiveObject {
    /// 685495 等待状态没有有效的攻击图形，提前到达的 13 不能占用第一次碰撞。
    pub(super) fn accepts_blade_phase(&self) -> bool {
        self.additional
            .twin
            .as_ref()
            .is_none_or(|_| self.definition.index != TWIN_TRACE || self.received_state == Some(TRACE_SAMPLING))
    }

    /// 已登记的指定受体才可从 4FAF50 旁路普通碰撞历史，普通帧不能再次命中。
    pub(crate) fn has_direct_repeat(&self, id: Identity) -> bool {
        self.additional
            .twin
            .as_ref()
            .and_then(|f| f.hits.get(&id))
            .is_some_and(|h| h.delivered.len() < usize::from(h.issued))
    }

    /// 控制端以实际发出的次数为限。另一席按 S10 的剩余次数去重，不以本机较慢的渲染时钟拒收。
    pub(super) fn consume_direct_repeat(&mut self, p: &dnf_protocol::peer::HitPacket) -> bool {
        let local = self.native_controls();
        let Some(f) = &mut self.additional.twin else {
            return false;
        };
        let Some(h) = f.hits.get_mut(&p.target) else {
            return false;
        };
        let limit = if local {
            h.issued
        } else {
            f.count.saturating_sub(1)
        };
        p.contact_remaining[2..] == [0; 3] && h.delivered.accept(p, usize::from(limit), false)
    }
}

impl PassiveObject {
    /// D834AC+18C → 684F10。状态 3 采样，3 或 4 绘制。间距来自 685BA4，按原投影坐标插值。
    pub fn draw_twin_footprint(
        &self,
        now: i32,
        draw: impl FnMut(usize, &WorldAnimation) -> Result<()>,
    ) -> Result<()> {
        let Some(trail) = self
            .additional
            .twin
            .as_ref()
            .and_then(|flight| flight.trail.as_ref())
        else {
            return Ok(());
        };
        let factory::Class::TwinBlade(b) = &self.definition.class else {
            return Ok(());
        };
        if matches!(self.received_state, Some(TRACE_SAMPLING | TRACE_FADE)) {
            trail.borrow_mut().draw(
                (self.received_state == Some(TRACE_SAMPLING)).then(|| self.position()),
                50,
                now,
                &b.trail,
                draw,
            )?;
        }
        Ok(())
    }
}
