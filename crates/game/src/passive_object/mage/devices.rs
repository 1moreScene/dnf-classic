//! CNMage 的装置派生类。15h 只携带构造值与各类的附加数据，主附动画按实例计时。

// 装置从使魔出现开始。钻孔车落地后弹起，融合装置的结束段由各自的结束通知驱动。
const DEVICE_START: i32 = crate::passive_object::state::FIRST_CUSTOM as i32;
const DEVICE_ASSEMBLY: i32 = 3;
const DEVICE_OPERATING: i32 = 4;
const DRILL_FALL: i32 = 4;
const DRILL_BOUNCE: i32 = 5;
const DRILL_READY: i32 = 6;
const FUSION_OPERATING: i32 = 3;
const FUSION_ENDING: i32 = 4;
const PLUTO_PUNCH: i32 = 4;
const PLUTO_END: i32 = 5;

use crate::character::active_status::ActiveStatus;
use crate::global::attack::{AddHitObject, SetCurrentAttackPower};
use crate::global::skill::{GetPower, GetSkill};
use super::*;
use crate::{attack::AttackActiveStatus, character::equipment_effects::object_in_range};
use crate::jobs::mage::witch::devices as templates;
use dnf_protocol::peer::SkillTargetPacket;

// 618E2A 的定义表用 DWORD。只从同一份 WORD 模板扩宽，不能截断传入的对象号。
pub(crate) const ANTI_GRAVITY_STARTER: u32 = templates::ANTI_GRAVITY_STARTER as u32;
pub(crate) const MEGA_DRILL: u32 = templates::MEGA_DRILL as u32;
pub(crate) const FLUORE_COLLIDER: u32 = templates::FLUORE_COLLIDER as u32;
pub(crate) const HEATING_FURNACE: u32 = templates::HEATING_FURNACE as u32;
pub(crate) const FLUORE_RASA: u32 = templates::FLUORE_RASA as u32;
pub(crate) const LANTERN_FACTORY: u32 = templates::LANTERN_FACTORY as u32;
pub(crate) const FROST_SPIN_MACHINE: u32 = templates::FROST_SPIN_MACHINE as u32;
pub(crate) const FUSION_END: u32 = templates::FUSION_END as u32;

mod collider;
pub(crate) use collider::{ADD_TARGETS, REMOVE_TARGETS};

/// 1Ah 的物件命令。标识相同，按物件类别和附加区长度分派。
pub(crate) const GRAVITY_END: u8 = 0;
pub(crate) const FACTORY_RATE: u8 = 0;
pub(crate) const FLUORE_TARGETS: u8 = 0;
mod fluore_rasa;
mod frost_spin;
mod pluto;
mod rasa_render;
mod thunder;
mod update;

pub(in crate::passive_object) struct DeviceDefinition {
    etc: Vec<AttachedClip>,
    flash: Vec<EffectClip>,
    thunder: Vec<EffectClip>,
    pub(super) rasa_clips: Vec<EffectClip>,
    fire: Vec<Arc<crate::particle_scene::GraphicSource>>,
    great: Option<EffectClip>,
    smoke: Vec<EffectClip>,
    target: Vec<EffectClip>,
    sd: BTreeMap<String, i32>,
}

#[derive(Default)]
pub(in crate::passive_object) struct Device {
    phase: i32,
    start: i32,
    duration: i32,
    grade: i32,
    interval: [i32; 2],
    emission: Option<crate::interval_timer::IntervalTimer>,
    next: i32,
    max_hp: Option<i32>,
    height: i32,
    radius: i32,
    max_targets: usize,
    pub(in crate::passive_object) collider: Option<Box<collider::Collider>>,
    signalled: bool,
    warning: bool,
    origin: [i32; 3],
    pub(in crate::passive_object) x_acceleration: i32,
    goal: [i32; 3],
    volley: u8,
    groups: BTreeMap<u8, HitGroup>,
    event: Option<u32>,
    targets: Vec<Identity>,
    rasa_layers: rasa_render::Layers,
    pending_thunder: Vec<AttachedAnimation>,
    fire_start: [Option<i32>; 6],
    rasa: BTreeMap<Identity, crate::interval_timer::IntervalTimer>,
    rasa_bound: BTreeMap<Identity, i32>,
    rasa_keys: BTreeMap<Identity, u32>,
    rasa_hits: std::collections::BTreeSet<Identity>,
    scan: Option<crate::interval_timer::IntervalTimer>,
    elevated: bool,
}

impl DeviceDefinition {
    /// 687DC0、6918B0、69DB30。保留 OBJ 原动作表，构造器额外加载的动画紧随其后。
    pub(in crate::passive_object) fn load(
        a: &Archive,
        index: u32,
        owner: &str,
        names: &[String],
    ) -> Result<Arc<Self>> {
        let mut etc = Vec::new();
        for name in names {
            etc.push(AttachedClip::load(a, owner, name, 0, 0)?);
        }
        let extra: &[&str] = match index {
            ANTI_GRAVITY_STARTER => &[
                "tube-normal",
                "tube-failed",
                "tube-success",
                "tube-great",
                "tube-dust",
            ],
            MEGA_DRILL => &[
                "fail_n",
                "fail_d",
                "fail1",
                "fail2",
                "success_n",
                "success_d",
                "great_n",
                "great_d",
                "great1",
                "great2",
                "appeardrillsuccess",
                "appearglowsuccess",
                "appeardrillgreat",
                "appearglowgreat",
            ],
            FLUORE_COLLIDER => &[
                "fail_n",
                "fail_d",
                "fail1",
                "fail2",
                "success_n",
                "success_d",
                "great_n",
                "great_d",
                "great1",
                "great2",
            ],
            _ => &[],
        };
        let dir = match index {
            ANTI_GRAVITY_STARTER => "AntiGravity",
            MEGA_DRILL => "MegaDrill",
            FLUORE_COLLIDER => "FluoreCollider",
            _ => "",
        };
        for (n, name) in extra.iter().enumerate() {
            let familiar = if index == FLUORE_COLLIDER || index == MEGA_DRILL && n < 10 {
                "Familiar/"
            } else {
                ""
            };
            etc.push(AttachedClip::load(
                a,
                owner,
                &format!("Animation/{dir}/{familiar}{name}.ani"),
                0,
                0,
            )?);
        }
        let sd = if matches!(index, MEGA_DRILL | FLUORE_COLLIDER | FUSION_END) {
            dnf_pvf::sd::Document::parse(&a.read("data/skill/mage.sd")?)?
                .integers
                .into_iter()
                .collect()
        } else {
            BTreeMap::new()
        };
        let smoke = if index == ANTI_GRAVITY_STARTER {
            [
                "passiveobject/character/mage/animation/antigravity/smoke1.ani",
                "passiveobject/character/mage/animation/antigravity/smoke2.ani",
                "passiveobject/character/mage/animation/antigravity/smoke3.ani",
                "passiveobject/character/mage/animation/antigravity/smoke4.ani",
            ]
            .into_iter()
            .map(|p| EffectClip::load(a, p))
            .collect::<Result<_>>()?
        } else if index == FLUORE_COLLIDER {
            [
                "passiveobject/character/mage/animation/fluorecollider/smoke1.ani",
                "passiveobject/character/mage/animation/fluorecollider/smoke2.ani",
            ]
            .into_iter()
            .map(|p| EffectClip::load(a, p))
            .collect::<Result<_>>()?
        } else {
            Vec::new()
        };
        let target = if index == ANTI_GRAVITY_STARTER {
            [
                "passiveobject/character/mage/animation/antigravity/target-normal.ani",
                "passiveobject/character/mage/animation/antigravity/target-dodge.ani",
            ]
            .into_iter()
            .map(|p| EffectClip::load(a, p))
            .collect::<Result<_>>()?
        } else {
            Vec::new()
        };
        let flash = if matches!(index, MEGA_DRILL | FLUORE_COLLIDER) {
            [
                "character/mage/effect/animation/familiar/flashfail.ani",
                "character/mage/effect/animation/familiar/flashsuccess1.ani",
                "character/mage/effect/animation/familiar/flashsuccess2.ani",
                "character/mage/effect/animation/familiar/flashgreat1.ani",
                "character/mage/effect/animation/familiar/flashgreat2.ani",
            ]
            .into_iter()
            .map(|p| EffectClip::load(a, p))
            .collect::<Result<_>>()?
        } else {
            Vec::new()
        };
        let great = (index == FLUORE_COLLIDER)
            .then(|| {
                EffectClip::load(
                    a,
                    "passiveobject/character/mage/animation/fluorecollider/familiar/great_d2.ani",
                )
            })
            .transpose()?;
        let thunder = if index == FLUORE_COLLIDER {
            thunder::load(a)?
        } else {
            Vec::new()
        };
        let rasa_clips = rasa_render::load(a, index)?;
        let fire = if matches!(index, FLUORE_RASA | LANTERN_FACTORY | FROST_SPIN_MACHINE | FUSION_END) {
            (1..=4)
                .map(|i| {
                    crate::global::particle::CreateParticleCreater(
                        a,
                        &format!("passiveobject/common/particle/fireexplosionparticle{i}.ptl"),
                    )
                })
                .collect::<Result<_>>()?
        } else {
            Vec::new()
        };
        Ok(Arc::new(Self {
            etc,
            sd,
            smoke,
            target,
            flash,
            great,
            thunder,
            rasa_clips,
            fire,
        }))
    }
}

impl PassiveObject {
    /// 4AA9E0 换主动画时清除前一批附层，无主动画的装置以第一张附层的完成事件换段。
    fn machine_motion(
        &mut self,
        d: &DeviceDefinition,
        body: Option<usize>,
        layers: &[(usize, i32)],
        now: i32,
    ) -> Result<()> {
        if let Some(index) = body {
            let c = d.etc.get(index).context("missing device motion")?;
            self.install_motion(c.path.clone(), Some(c.clip.clone()), now)?;
        } else {
            self.attached.clear();
        }
        for &(i, layer) in layers {
            self.machine_layer(d, i, layer, now)?;
        }
        Ok(())
    }

    /// +104 的图层属于本体，图层自身不参与攻击判定。
    fn machine_layer(
        &mut self,
        d: &DeviceDefinition,
        i: usize,
        layer: i32,
        now: i32,
    ) -> Result<()> {
        let mut a = d
            .etc
            .get(i)
            .context("missing device layer")?
            .start(now, 0.)?;
        a.layer = layer;
        self.attached.push(a);
        Ok(())
    }

    /// 69DB30 和 6918B0 所使用的使魔结果，保留失败及大成功分支的额外两层。
    fn machine_familiar(&mut self, d: &DeviceDefinition, base: usize, now: i32) -> Result<()> {
        let first = base
            + match self.level {
                0 => 0,
                1 => 4,
                2 => 6,
                _ => anyhow::bail!("invalid device grade"),
            };
        self.machine_motion(d, Some(first), &[(first + 1, 1)], now)?;
        if self.level != 1 {
            self.machine_layer(d, first + 2, 2, now)?;
            self.machine_layer(d, first + 3, 3, now)?;
        }
        // 69E83D、691EB6 仅第一张闪光写 4BA080(3)。690173 两层共用纵向 -30。
        let offset = if self.definition.index == FLUORE_COLLIDER {
            [0, -30]
        } else {
            [-22, -29]
        };
        let range = match self.level {
            0 => 0..1,
            1 => 1..3,
            _ => 3..5,
        };
        for (i, clip) in d.flash[range].iter().enumerate() {
            let mut clock = clip.start(now)?;
            if i == 0 {
                clock.set_flip_type(3);
            }
            self.attached.push(AttachedAnimation {
                offset,
                clock,
                path: clip.path.to_owned(),
                scale: 1.,
                ground: false,
                layer: 4 + i as i32,
            });
        }
        Ok(())
    }

    /// 688280、691F60、695750、693340。按发送端宽度依次读取，HP、攻击力和持续时间分开安装。
    pub(in crate::passive_object) fn install_device(
        &mut self,
        source: &CharacterRuntime,
        m: &mut SkillModifierChain,
        data: &[u8],
    ) -> Result<()> {
        let factory::Class::Device(d) = &self.definition.class else {
            anyhow::bail!("missing device")
        };
        let d = d.clone();
        let now = self.motion.spawn.at;
        let index = self.definition.index;
        let mut s = Device {
            phase: DEVICE_START,
            start: now,
            origin: self.position(),
            ..Device::default()
        };
        let mut b = dnf_protocol::Reader::new(data);
        let mut damage = self.level;
        self.attack_enabled = false;
        if matches!(index, ANTI_GRAVITY_STARTER | MEGA_DRILL | FLUORE_COLLIDER | HEATING_FURNACE) {
            ensure!((0..=2).contains(&self.level), "invalid device grade");
            s.grade = self.level;
        }
        match index {
            ANTI_GRAVITY_STARTER => {
                let scale = i32::from(b.u16()?);
                s.radius = 200 * scale / 100;
                let skill = GetSkill(&source.skills, crate::jobs::constants::mage::ANTI_GRAVITY_STARTER).context("missing anti gravity")?;
                damage = GetPower(skill, s.grade, Some(m));
                if s.grade == 2 {
                    self.attack
                        .as_mut()
                        .context("missing anti gravity ATK")?
                        .elemental_properties
                        .insert(2);
                }
                self.machine_motion(&d, None, &[(0, 1), (1, 2), (2, 3), (3, -1)], now)?;
                for i in 4..=9 {
                    self.machine_layer(&d, i, if i % 2 == 0 { -1 } else { 4 }, now)?;
                }
                for a in &mut self.attached[3..] {
                    a.ground = true;
                    a.scale = scale as f32 * 0.01;
                }
            }
            23048 | 23049 | 23053 => self.attack_enabled = true,
            MEGA_DRILL => {
                self.vanish_on_collision = false;
                self.bounded = true;
                damage = b.u32()? as i32;
                s.max_hp = Some(b.u32()? as i32);
                self.machine_familiar(&d, 1, now)?;
            }
            FLUORE_COLLIDER => {
                s.duration = b.u32()? as i32;
                s.interval = [i32::from(b.u16()?), i32::from(b.u16()?)];
                s.collider = Some(collider::Collider::new(
                    s.interval[0],
                    [
                        i32::from(b.u16()?),
                        i32::from(b.u16()?),
                        i32::from(b.u16()?),
                        i32::from(b.u16()?),
                    ],
                ));
                s.radius = i32::from(b.u16()?);
                s.height = i32::from(b.u16()?);
                s.max_targets = usize::from(b.u8()?);
                s.max_hp = Some(b.u32()? as i32);
                damage = b.u32()? as i32;
                let _explosion = b.u32()?;
                if s.grade == 2 {
                    self.attack
                        .as_mut()
                        .context("missing collider ATK")?
                        .active_status[0] = AttackActiveStatus {
                        status: ActiveStatus::Lightning as i32,
                        probability: f32::from_bits(b.u32()?),
                        level: i32::from(b.u8()?),
                        duration: b.u32()? as i32,
                        parameters: vec![b.u32()? as i32],
                    };
                }
                self.machine_familiar(&d, 23, now)?;
            }
            HEATING_FURNACE => {
                ensure!(i32::from(b.u8()?) == s.grade, "invalid furnace grade");
                s.duration = b.u32()? as i32;
                s.max_hp = Some(i32::from(b.u16()?));
                s.max_targets = usize::from(b.u8()?);
                self.machine_layer(&d, 0, -1, now)?;
                let speed = source.movement.animation_rate as f32 * 0.1;
                if let Some(a) = &mut self.animation {
                    a.setSpeedRate(speed, now)?;
                }
                self.attached[0].clock.setSpeedRate(speed, now)?;
            }
            23058 => {
                s.grade = i32::from(b.u8()?);
                ensure!((0..=2).contains(&s.grade), "invalid stone grade");
                damage = if s.grade == 0 { i32::from(b.u16()?) } else { 0 };
                let variant = usize::from(b.u8()?);
                ensure!(variant < 2, "invalid stone animation");
                for axis in &mut s.goal {
                    *axis = b.u32()? as i32;
                }
                let scale = b.u16()?;
                let rotation = f32::from_bits(b.u32()?);
                s.volley = b.u8()?;
                ensure!(
                    (80..110).contains(&scale) && (0.0..6.28).contains(&rotation) && s.goal[2] == 0,
                    "invalid stone data"
                );
                for layer in 0..=s.grade as usize {
                    let mut a = d.etc[variant + layer * 2].start(now, rotation)?;
                    a.scale = f32::from(scale) * 0.01;
                    a.layer = layer as i32 + 1;
                    self.attached.push(a);
                }
                self.attack_enabled = true;
            }
            FLUORE_RASA => {
                s.interval = [i32::from(b.u16()?); 2];
                s.height = i32::from(b.u16()?);
                s.radius = 250;
                s.scan = Some(crate::interval_timer::IntervalTimer::new(
                    250, -1, true, true,
                ));
                self.attack
                    .as_mut()
                    .context("missing Fluore Rasa ATK")?
                    .active_status[0] = AttackActiveStatus {
                    status: ActiveStatus::Hold as i32,
                    probability: f32::from_bits(b.u32()?),
                    level: i32::from(b.u16()?),
                    duration: b.u32()? as i32,
                    parameters: Vec::new(),
                };
                self.machine_motion(&d, None, &[(0, 1), (1, 2), (2, 1), (3, 2), (4, 3)], now)?;
                for a in &mut self.attached[..2] {
                    a.ground = true;
                }
            }
            LANTERN_FACTORY | FROST_SPIN_MACHINE | FUSION_END => {
                if index != FUSION_END {
                    s.interval = [self.level, i32::from(b.u16()?)];
                    s.emission = Some(crate::interval_timer::IntervalTimer::new(
                        self.level, -1, false, true,
                    ));
                    if index == FROST_SPIN_MACHINE {
                        s.scan = Some(crate::interval_timer::IntervalTimer::new(
                            50, 10, false, false,
                        ));
                    }
                } else {
                    s.duration = d.sd["fc pluto punch stay time"];
                }
                self.machine_layer(&d, 0, 1, now)?;
            }
            23066 => self.install_frost_spin(&mut s, &d, b.u8()?, now)?,
            _ => anyhow::bail!("device parameters not registered {index}"),
        }
        b.finish()?;
        if let Some(attack) = &mut self.attack {
            SetCurrentAttackPower(attack, damage as f32);
        }
        if s.max_hp.is_some() {
            self.hp = s.max_hp;
        }
        self.mage_device = Some(Box::new(s));
        Ok(())
    }

    /// 688CA0 的受击回调按工厂模板分派，不要求装置仍能主动扫描目标。
    pub(crate) fn anti_gravity_starter(&self) -> bool {
        self.definition.index == ANTI_GRAVITY_STARTER
    }

    /// 694290、698D50 的单字节速率只属于两种发射装置，不能按觉醒整段编号认领。
    pub(crate) fn fusion_rate_source(&self) -> bool {
        matches!(self.definition.index, LANTERN_FACTORY | FROST_SPIN_MACHINE)
    }

    /// 6885DD 的 4A8E70 查询装置本身，688646 调用 4FAF50(1,0)，不再抽取 STUCK。
    pub fn gravity_direct(&self) -> bool {
        self.anti_gravity_starter() && self.mage_device.is_some()
    }

    /// 6885E6 至 68862D 只从目标取横坐标，纵坐标、高度和朝向都属于装置。
    pub(in crate::passive_object) fn gravity_point(
        &self,
        x: i32,
    ) -> crate::collision::CollisionBox {
        let [_, y, z] = self.position();
        crate::collision::CollisionBox::from_bounds([
            x + if self.motion.right { 1 } else { -1 },
            y,
            z + 32,
            0,
            0,
            0,
        ])
    }

    /// 仅装置控制席对范围内的受体发出直接接触，普通爆炸仍由受击席判框。
    pub fn pending_gravity_contact(&self, at: [i32; 3]) -> bool {
        !self.remote
            && !self.dead
            && self.attack_enabled
            && self.gravity_direct()
            && self.device_contact(at)
    }

    /// 接收时按装置位置和通知里的目标横坐标校验，不用接收时已移动的角色重做判定。
    pub fn accept_gravity_contact(&mut self, p: &dnf_protocol::peer::HitPacket) -> bool {
        if !self.remote
            || self.dead
            || !self.gravity_direct()
            || self.peer_id != Some(p.attacker)
            || p.stuck
        {
            return false;
        }
        let x = f32::from_bits(p.contact_x_bits);
        let [sx, y, z] = self.position();
        let Some(radius) = self.mage_device.as_ref().map(|s| s.radius) else {
            return false;
        };
        if !x.is_finite() || (x - sx as f32).abs() > radius as f32 {
            return false;
        }
        let target_x = x as i32 - if self.motion.right { 1 } else { -1 };
        self.device_contact([target_x, y, z])
            && crate::combat::hit_dispatch::quantize_hit_contact(self.gravity_point(target_x))
                == (p.contact_x_bits, p.contact_remaining)
            && AddHitObject(
                &mut self.history,
                crate::combat::hit_history::HitHistory::party_target(p.target),
            )
    }

    /// 687FB0 初次范围直击。电圈的 693890 只筛选新受体，不能在这里重复碰撞。
    pub(in crate::passive_object) fn device_contact(&self, at: [i32; 3]) -> bool {
        let Some(d) = self.mage_device.as_ref() else {
            return false;
        };
        if d.max_targets > 0 && self.history.objects.len() >= d.max_targets {
            return false;
        }
        let here = self.position();
        match self.definition.index {
            ANTI_GRAVITY_STARTER => object_in_range(here, at, d.radius - 1),
            _ => false,
        }
    }

    /// 构造时分配的装置耐久不能被受击后的当前值覆盖。
    pub(in crate::passive_object) fn device_hp(&self) -> Option<i32> {
        self.mage_device.as_ref()?.max_hp
    }

    /// 状态 4 才可操作，等待状态没有移动和操纵权限。
    pub(crate) fn machine_ready(&self) -> bool {
        self.mage_device
            .as_ref()
            .is_some_and(|s| s.phase == if self.definition.index == MEGA_DRILL { DRILL_READY } else { DEVICE_OPERATING })
    }

    /// 派生事件只有持有者可取走一次，观察席从 15h 收取结果。
    pub(crate) fn take_device_event(&mut self) -> Option<u32> {
        self.mage_device.as_mut()?.event.take()
    }

    /// 688CA0 实际 +268 命中过的完整身份，供 6885C5 的身体物件共同排除。
    pub(crate) fn gravity_target(
        &mut self,
        target: Identity,
        at: [i32; 3],
        right: bool,
        now: i32,
    ) -> Result<()> {
        if self.anti_gravity_starter()
            && let Some(d) = self.mage_device.as_mut()
            && d.grade != 0
            && !d.targets.contains(&target)
            && let factory::Class::Device(def) = &self.definition.class
        {
            d.targets.push(target);
            // 688E32…688F28 按受体方向和当时坐标在其后插入两份独立图形，之后不绑定坐标。
            let anchor = crate::passive_object::GraphicReference {
                object: crate::passive_object::GraphicObject::Network(target),
                before: false,
            };
            for clip in &def.target {
                self.contact_effects
                    .push(clip.referenced(now, at, right, Some(anchor))?);
            }
        }
        Ok(())
    }

    /// 688280 本轮的所有目标在检查完后一次转交 CNBodyHit。
    pub(crate) fn take_gravity_targets(&mut self) -> Vec<Identity> {
        self.mage_device
            .as_mut()
            .map_or_else(Vec::new, |s| std::mem::take(&mut s.targets))
    }

    /// 反重力追加效果保留本次档位和全体直击名单，落地后一次取走。
    pub(crate) fn bind_gravity(&mut self, grade: i32, ids: &[Identity]) {
        if let Some(s) = self.mage_device.as_mut() {
            s.grade = grade;
            s.targets = ids.to_vec();
        }
        self.exclude_targets(ids);
    }

    /// 保留 688280 安装时的档位，施术者退出和换装不会重新抽签。
    pub(crate) fn gravity_great(&self) -> bool {
        self.mage_device.as_ref().is_some_and(|s| s.grade == 2)
    }

    /// 5D5040 只有观察过正高度的对象才会触发一次落地。
    pub(crate) fn gravity_landed(&mut self, z: i32) -> bool {
        let Some(s) = self.mage_device.as_mut() else {
            return false;
        };
        if z > 0 {
            s.elevated = true;
            false
        } else {
            std::mem::take(&mut s.elevated)
        }
    }

    /// 696FD0 用这两个字节选择石块爆炸并保留同一批编号。
    pub(crate) fn furnace_data(&self) -> Option<(i32, u8)> {
        self.mage_device.as_ref().map(|s| (s.grade, s.volley))
    }

    /// 695890、696450 用原炉体与批次号索引。石块只转交分组，实际统计对象为它的爆炸。
    pub(crate) fn furnace_group(&mut self, seq: u8) -> Option<HitGroup> {
        let s = self.mage_device.as_mut()?;
        if self.definition.index == HEATING_FURNACE {
            Some(
                s.groups
                    .entry(seq)
                    .or_insert_with(|| HitGroup::limited(s.max_targets as i32))
                    .clone(),
            )
        } else {
            s.groups.get(&seq).cloned()
        }
    }

    /// 696FD0 的后继即使晚于炉体退出也保留其所属批次。
    pub(crate) fn bind_furnace_group(&mut self, group: HitGroup) {
        if self.definition.index == 23058
            && let Some(s) = self.mage_device.as_mut()
        {
            s.groups.insert(s.volley, group);
        } else {
            self.bind_group(&group);
        }
    }

    /// 73A9B0 只改下标 17、19 的轮盘动画速度。命中时钟仍取 690F76 的第一个间隔。
    pub(crate) fn collider_speed(&mut self, n: i32, speed: f32, now: i32) -> Result<()> {
        if let Some(s) = self.mage_device.as_mut() {
            s.max_targets = n.max(0) as usize;
        }
        let factory::Class::Device(d) = &self.definition.class else {
            return Ok(());
        };
        for a in &mut self.attached {
            if [17, 19].into_iter().any(|i| a.path == d.etc[i].path) {
                a.clock.setSpeedRate(speed, now)?;
            }
        }
        Ok(())
    }

    /// 6906B6、696510、73A786 在每个独立粒子中顺序覆盖全部帧，粒子继续独立运行。
    pub(crate) fn device_pieces(&mut self, mut point: [i32; 3], _now: i32) {
        let (path, image) = match self.definition.index {
            MEGA_DRILL => (
                "character/mage/effect/particle/megadrilldestroy.ptl",
                "character/mage/effect/megadrill/body_particle.img",
            ),
            FLUORE_COLLIDER => (
                "passiveobject/character/mage/particle/fluorecolliderdestroy.ptl",
                "character/mage/effect/fluorecollider/parts.img",
            ),
            HEATING_FURNACE => (
                "passiveobject/character/mage/particle/heatingfurnacedestroy.ptl",
                "character/mage/effect/heatingfurnace/piece.img",
            ),
            _ => return,
        };
        point[2] += if self.definition.index == MEGA_DRILL {
            70
        } else {
            100
        };
        self.outputs.push((
            self.id,
            point,
            self.motion.right,
            Command::IndexedParticle(path.into(), image.into()),
        ));
    }

    /// 696510 仅由炉体的 1Ah 消费者播放一次解体，所属席另发 15h 爆炸。
    pub(crate) fn furnace_finish(&mut self, now: i32) -> bool {
        let Some(s) = self.mage_device.as_mut() else {
            return false;
        };
        if s.warning {
            return false;
        }
        s.warning = true;
        self.class_sound("ANTIGRAVITY_EXP");
        self.device_pieces(self.position(), now);
        true
    }

    /// 694537、698F09 先调用创建接口，再交付 1Ah。冰块走物件创建后的队列，灯笼随 16h 交付。
    pub(crate) fn fire_factory(
        &mut self,
        percent: u8,
        now: i32,
    ) -> Result<Option<dnf_protocol::nudp::PeerMessage>> {
        if !self.native_controls() || !self.device_rate(percent, now)? {
            return Ok(None);
        }
        let Some(identity) = self.network_identity() else {
            return Ok(None);
        };
        let msg = dnf_protocol::peer::SkillEffectPacket {
            identity,
            skill: FACTORY_RATE,
            data: [percent],
        }
        .message();
        if self.definition.index == FROST_SPIN_MACHINE {
            self.messages.push(msg);
            return Ok(None);
        }
        Ok(Some(msg))
    }

    /// 694290、698D50 消费装置本身的单字节通知，只改下轮间隔，保留原时钟与计数。
    pub(crate) fn device_rate(&mut self, percent: u8, now: i32) -> Result<bool> {
        if self.dead || !self.fusion_rate_source() {
            return Ok(false);
        }
        let Some(d) = self.mage_device.as_mut().filter(|d| d.phase == FUSION_OPERATING) else {
            return Ok(false);
        };
        let Some(timer) = d.emission.as_mut() else {
            return Ok(false);
        };
        let ratio = |a, b| crate::random::interpolate_range(a, b, i32::from(percent), 100);
        let interval =
            crate::numeric::truncate_i32(ratio(d.interval[0] as f32, d.interval[1] as f32));
        timer.setParameter(interval, -1, false, true);
        if self.definition.index == FROST_SPIN_MACHINE {
            for layer in &mut self.attached {
                layer.clock.setSpeedRate(ratio(300., 400.) as f32, now)?;
            }
        }
        Ok(true)
    }
}

impl PassiveObject {
    /// 68898C、690CD1、693A61、694548 先识别数据形态。APC 的登记范围不能用玩家单次技能的筛选条件替代。
    pub(in crate::passive_object) fn device_effect_source(&self, body: dnf_protocol::peer::SkillEffectData<'_>, apc: bool) -> bool {
        let (header, data) = body.parts();
        let skill = header.skill;
        let index = self.definition.index;
        let registered = apc && matches!(index, ANTI_GRAVITY_STARTER | FLUORE_COLLIDER | HEATING_FURNACE | FLUORE_RASA | LANTERN_FACTORY | FROST_SPIN_MACHINE);
        match (skill, data) {
            (GRAVITY_END, []) if registered || self.gravity_direct() => true,
            (FACTORY_RATE, [_]) if registered || self.fusion_rate_source() => true,
            (FLUORE_TARGETS, _)
                if (registered || self.fluore_circle())
                    && SkillTargetPacket::decode_body(body).is_ok() =>
            {
                true
            }
            (ADD_TARGETS | REMOVE_TARGETS, _) if registered || index == FLUORE_COLLIDER => {
                SkillTargetPacket::decode_byte_count(body).is_ok()
            }
            (s, _) if crate::jobs::player::PlayerCharacter::DEVICE_EFFECTS.contains(&s) => {
                registered || index == HEATING_FURNACE
            }
            _ => false,
        }
    }
}
