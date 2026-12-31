//! 600910 CNFlashMine。角色创建的定点物件沿用 4FA3A0 与 94500B。
/// 6687D8 埋设与引爆使用同一地雷身份。
pub(super) const FLASH_ARMED: u8 = crate::passive_object::state::FIRST_CUSTOM;
pub(super) const FLASH_EXPLODE: u8 = 3;

use crate::global::animation::GetAnimationFrameIndex;
use crate::global::motion::GetUniformVelocity;
use super::*;
use crate::{
    attack::AttackActiveStatus,
    particle_scene::{GraphicSource, ParticleScene},
};
use dnf_protocol::peer::StationaryObjectPacket;
use factory::Class;

pub(super) struct FlashMine {
    clips: Vec<AttachedClip>,
    stun: AttackInfo,
    debris: Arc<GraphicSource>,
    explosion: Arc<ObjectDefinition>,
    height: i32,
    alpha: u8,
}

impl FlashMine {
    /// 6684F0 只加载一份销毁粒子。6687D8 的 Z 偏移与等待透明度均由枪手 SD 提供。
    pub(super) fn load(pvf: &Archive, owner: &str, d: &PassiveObjectDocument) -> Result<Box<Self>> {
        let sd = dnf_pvf::sd::Document::parse(&pvf.read("data/skill/gunner.sd")?)?;
        let clips = [2, 1, 1, 1, 0, 0, 1, 1]
            .into_iter()
            .enumerate()
            .map(|(i, layer)| {
                AttachedClip::load(
                    pvf,
                    owner,
                    d.motions.get(i).context("missing FlashMine motion")?,
                    0,
                    layer,
                )
            })
            .collect::<Result<_>>()?;
        let path = relative(
            owner,
            d.attacks.first().context("missing FlashMine stun ATK")?,
        )?;
        Ok(Box::new(Self {
            clips,
            stun: ResourceCheck::default()
                .attack(pvf, &path)?
                .context("missing FlashMine stun")?,
            debris: crate::global::particle::CreateParticleCreater(pvf, &relative(owner, "Particle/FlashMineDestroy.ptl")?)?,
            explosion: Arc::new(ObjectDefinition::load(pvf, 22243)?),
            height: sd.int("fm exp z offset")?,
            alpha: sd.int("fm alpha")?.try_into()?,
        }))
    }
}

pub(super) struct Mine {
    payload: [u8; 4],
    delay: i32,
    radius: u16,
    stun: AttackActiveStatus,
    pub(super) published: bool,
    particles: bool,
    local_contact: bool,
    checked_radius: bool,
}

impl Mine {
    /// 6681C0 先读爆炸大小、引爆延迟、百分比加成、眩晕半径，再读三列异常参数。
    pub(super) fn read(r: &mut dnf_protocol::Reader<'_>) -> Result<Box<Self>> {
        let [a, b] = r.u16()?.to_le_bytes();
        let delay = i32::from(r.u16()?);
        let [c, d] = r.u16()?.to_le_bytes();
        let radius = r.u16()?;
        let stun = read_stun(r)?;
        Ok(Box::new(Self {
            payload: [a, b, c, d],
            delay,
            radius,
            stun,
            published: false,
            particles: false,
            local_contact: false,
            checked_radius: false,
        }))
    }
}

/// CNFlashMine 与 CNNielSnipingHit 共用的 FLOAT、WORD、DWORD 眩晕尾部。
pub(super) fn read_stun(r: &mut dnf_protocol::Reader<'_>) -> Result<AttackActiveStatus> {
    let probability = f32::from_bits(r.u32()?);
    ensure!(probability.is_finite(), "invalid stun probability");
    Ok(AttackActiveStatus {
        status: crate::character::active_status::ActiveStatus::Stun as i32,
        probability,
        level: i32::from(r.u16()?),
        duration: r.u32()? as i32,
        parameters: vec![],
    })
}

impl PassiveObject {
    /// 667DC0、668083 进入 2。只有基本动作可攻击，三层附加动画只绘制。
    pub(super) fn start_flash_mine(&mut self) -> Result<()> {
        let Class::CNFlashMine(def) = &self.definition.class else {
            return Ok(());
        };
        self.received_state = Some(FLASH_ARMED);
        self.vanish_on_collision = false;
        for i in [1, 2, 0] {
            self.attached
                .push(def.clips[i].start(self.motion.spawn.at, 0.)?);
        }
        Ok(())
    }

    /// 668870 活动受体接触即可引爆。切换动作只能由地雷控制端发布一次。
    pub(crate) fn flash_contact(&mut self, now: i32) -> Result<()> {
        if self.additional.mine.is_some()
            && self.received_state == Some(FLASH_ARMED)
            && self.native_controls()
        {
            self.request_action(ActionTarget::Custom(1), now)?;
        }
        Ok(())
    }

    /// 6688B3 只有当前屏幕的受击角色可以补发本次地雷的闪屏。
    pub(crate) fn local_flash_contact(&mut self) {
        if self.received_state == Some(FLASH_EXPLODE)
            && let Some(m) = &mut self.additional.mine
        {
            m.local_contact = true;
        }
    }

    /// 668580、600E3F 共享 600F60。仅在创建瞬间检查一次距离或视口，重绘不重新触发。
    pub fn take_spitfire_flash(
        &mut self,
        local: [i32; 3],
        now: i32,
        visible: impl FnOnce([i32; 3], [i32; 2]) -> bool,
    ) -> Option<crate::character::action_effects::FlashScreen> {
        if self.additional.flashed || self.dead {
            return None;
        }
        let origin = self.position();
        if let Some(m) = &mut self.additional.mine {
            let entered = self.visual_index == 2 && !std::mem::replace(&mut m.checked_radius, true);
            if !m.local_contact
                && !(entered
                    && crate::character::equipment_effects::object_in_range(
                        origin,
                        local,
                        i32::from(m.radius),
                    ))
            {
                return None;
            }
            self.additional.flashed = true;
        } else if matches!(self.definition.class, Class::CNNielSnipingHit(_))
            && GetAnimationFrameIndex(&self.attached.first()?.clock)? >= 1
        {
            self.additional.flashed = true;
            if !visible(origin, [200; 2]) {
                return None;
            }
        } else {
            return None;
        }
        Some(crate::character::action_effects::FlashScreen {
            origin,
            start: now,
            spans: [0, 0, 200],
            rgba: [255, 255, 255, 150],
            effect: 2,
            layer: dnf_pvf::town::Layer::Cover,
        })
    }

    /// 667FFD…66807E 转到 ETC 4，换上 ETC ATK 0 并清空等待期的命中表。
    pub(super) fn flash_state(&mut self, state: u8, now: i32) -> Result<bool> {
        let def = self.definition.clone();
        let Class::CNFlashMine(res) = &def.class else {
            return Ok(false);
        };
        ensure!(
            self.received_state == Some(FLASH_ARMED) && state == FLASH_EXPLODE,
            "invalid FlashMine state"
        );
        let mut attack = res.stun.clone();
        attack.active_status[0] = self
            .additional
            .mine
            .as_ref()
            .context("missing FlashMine data")?
            .stun
            .clone();
        self.attack = Some(attack);
        self.history.reset_for_attack();
        self.received_state = Some(state);
        self.last_class_reset = now;
        let body = &res.clips[4];
        self.install_motion(body.path.clone(), Some(body.clip.clone()), now)?;
        for i in [6, 7] {
            self.attached.push(res.clips[i].start(now, 0.)?);
        }
        Ok(true)
    }

    /// 667E91、667EBA、667EE3 和 67E49D 仅通过 AD79D0 改透明度，不能附加纯色图形效果。
    pub fn layer_alpha(&self, main: bool, path: &str) -> Option<u8> {
        if let Class::CNFlashMine(res) = &self.definition.class {
            if self.received_state == Some(FLASH_ARMED)
                && self.remote
                && self.animation.as_ref()?.frame? >= 15
                && (main || path == res.clips[2].path || path == res.clips[3].path)
            {
                return Some(res.alpha);
            }
            return None;
        }
        if main { self.scope_alpha() } else { None }
    }

    /// 667F4B 引爆时主体另用 AD7F30 图形效果衰减三百毫秒。
    pub(super) fn flash_color(&self) -> Option<[u8; 4]> {
        self.additional.mine.as_ref()?;
        let age = self.last.wrapping_sub(self.last_class_reset);
        let alpha = match self.received_state {
            Some(FLASH_EXPLODE) if (0..=300).contains(&age) => {
                GetUniformVelocity(255., 0., age, 300)
                    as u8
            }
            _ => return None,
        };
        Some([255, 255, 255, alpha])
    }

    /// 6685C0…66885F 等待末段换灯；引爆延迟完成后切换独立判定，保留 ExpEffect 的原时钟。
    pub(super) fn advance_flash(&mut self, now: i32, finished: bool) -> Result<bool> {
        let Some(m) = self.additional.mine.as_ref() else {
            return Ok(false);
        };
        let def = self.definition.clone();
        let Class::CNFlashMine(res) = &def.class else {
            unreachable!()
        };
        let age = now.wrapping_sub(self.last_class_reset);
        if self.received_state == Some(FLASH_ARMED) {
            if self.visual_index == 0 && age >= self.level - 2000 {
                self.attached.retain(|v| v.path != res.clips[2].path);
                self.attached.insert(1, res.clips[3].start(now, 0.)?);
                self.visual_index = 1;
            }
            if age >= self.level && self.native_controls() {
                self.request_action(ActionTarget::Custom(1), now)?;
            }
        } else if self.visual_index < 2 && age >= m.delay {
            let scale = f32::from(m.radius) * (1. / 210.);
            let mut body = res.clips[5].clone();
            body.scale_boxes(scale);
            let mut remain = std::mem::take(&mut self.attached);
            remain.retain(|v| v.path == res.clips[7].path);
            self.install_motion(body.path, Some(body.clip), now)?;
            self.additional.scale = Some(scale);
            self.attached = remain;
            self.visual_index = 2;
        } else if self.visual_index == 2 && finished && self.native_controls() {
            self.destroy()?;
        }
        Ok(true)
    }

    /// 668717…668779 单次触发 FlashMineDestroy.ptl，粒子数、运动和终止策略由 PTL 决定。
    pub(super) fn flash_particles(&mut self, scene: &mut ParticleScene, now: i32) -> Result<()> {
        let Class::CNFlashMine(res) = &self.definition.class else {
            return Ok(());
        };
        let [x, y, z] = self.position();
        if self.visual_index == 2
            && let Some(m) = &mut self.additional.mine
            && !m.particles
        {
            scene.emit_at(&res.debris, [x, y, z + 20], self.motion.right, now)?;
            m.particles = true;
        }
        Ok(())
    }

    /// 66877E…66881D 经 +2B4 取施放角色，子爆炸与眩晕判定各自有一次命中记录。
    pub(super) fn flash_explosion(&mut self, remote: bool) -> Option<Explosion> {
        if self.received_state != Some(FLASH_EXPLODE)
            || self.dead
            || self.remote != remote
            || !remote && self.visual_index != 2
        {
            return None;
        }
        let Class::CNFlashMine(res) = &self.definition.class else {
            return None;
        };
        let m = self.additional.mine.as_ref()?;
        if m.published {
            return None;
        }
        let [x, y, z] = self.position();
        let owner = match self.master {
            Some(Key::Character(id)) => Some(id),
            None => None,
            _ => return None,
        };
        let p = StationaryObjectPacket {
            owner,
            identity: [u16::MAX, 0],
            index: 22243,
            parameter: 0,
            position: [x, y, z + res.height].map(|v| v as i16),
            direction: self.motion.right.into(),
            data: [],
        };
        Some(Explosion {
            def: res.explosion.clone(),
            p,
            data: m.payload,
        })
    }
}

pub(super) struct Explosion {
    def: Arc<ObjectDefinition>,
    p: StationaryObjectPacket<0>,
    data: [u8; 4],
}

impl ObjectWorld {
    /// 15h 存在独立的接收时钟。按同源状态 3、坐标和完整尾部核对创建，拒绝重放。
    pub(crate) fn receive_flash_explosion(
        &mut self,
        p: StationaryObjectPacket<0>,
        data: &[u8],
        now: i32,
    ) -> Result<bool> {
        for o in &mut self.instances {
            if let Some(b) = o.flash_explosion(true)
                && p.owner == b.p.owner
                && p.position == b.p.position
                && p.parameter == b.p.parameter
                && p.direction == b.p.direction
                && data == b.data
            {
                o.additional.mine.as_mut().unwrap().published = true;
                crate::global::projectile::SendCreatePassiveObjectPacketPos(self, b.def, p, b.data.to_vec(), now, false)?;
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// 收集阶段不改变物件表长度，遍历结束再分配 22243 的独立编号。
    pub(super) fn spawn_flash_explosions(
        &mut self,
        explosions: Vec<Explosion>,
        now: i32,
    ) -> Result<()> {
        for e in explosions {
            if self.permits_creation(e.p.owner.map(Key::Character), e.def.index) {
                crate::global::projectile::SendCreatePassiveObjectPacketPos(self, e.def, e.p, e.data.to_vec(), now, true)?;
            }
        }
        Ok(())
    }
}
pub(super) mod c4;
pub(super) mod niel;

#[cfg(test)]
mod peer_state_test;
