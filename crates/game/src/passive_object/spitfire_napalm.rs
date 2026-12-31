//! 613DA6、613DE4、6145D9、614615。CNNapalmBomb 落地后保留其 15h 身份，独立爆炸使用 22210 或 22259。
use dnf_pvf::equipment::change_status as stat;
use crate::global::animation::IsEnd;
use crate::global::motion::GetUniformVelocity;
use crate::global::object::GetZPos;
use super::*;
use crate::{
    character::equipment_effects::{
        AuraActor, AuraChanges, AuraSource, CNRDAuraModule, object_in_range,
    },
    interval_timer::IntervalTimer,
    particle_scene::{GraphicSource, ParticleScene},
};
use dnf_pvf::equipment::{ChangeStatus, ItemAura};
use factory::Class;

/// 67D720、67D810 按 +898 选择区域、独立火苗或电火花和 PTL 发射器。子物件按自己的 OBJ 表装配。
pub(super) struct Resources {
    pub(super) photon: bool,
    layers: Box<[AttachedClip]>,
    fire: EffectClip,
    flame: Option<EffectClip>,
    light: Arc<GraphicSource>,
    child: Arc<ObjectDefinition>,
}
impl Resources {
    /// 67D7AD、67D976、67DBE5。女枪的六层由原 OBJ 按常驻、出现、消失分三组。
    pub(super) fn load(a: &Archive, owner: &str, d: &PassiveObjectDocument, photon: bool) -> Result<Box<Self>> {
        ensure!(d.motions.len() == if photon { 6 } else { 2 }, "missing NapalmBomb area layers");
        let (fire, light, child) = if photon {
            ("passiveobject/character/gunner/animation/atnapalmbomb/areaspark.ani", "Particle/ATNapalmBombAreaFireLight.ptl", 22259)
        } else {
            ("passiveobject/character/gunner/animation/napalmbomb/areafire1.ani", "Particle/NapalmBombAreaFireLight.ptl", 22210)
        };
        Ok(Box::new(Self {
            photon,
            layers: d.motions.iter().enumerate()
                .map(|(i, path)| AttachedClip::load(a, owner, path, 0, (i % 2) as i32))
                .collect::<Result<_>>()?,
            fire: EffectClip::load(a, fire)?,
            // 67DA71…67DB15 只有燃烧区域另挂 AreaFire2，光子电火花跳过该层。
            flame: (!photon).then(|| EffectClip::load(a, "passiveobject/character/gunner/animation/napalmbomb/areafire2.ani")).transpose()?,
            light: crate::global::particle::CreateParticleCreater(a, &relative(owner, light)?)?,
            child: Arc::new(ObjectDefinition::load(a, child)?),
        }))
    }

    /// 67DD65…67DE35 六层共享圆形区域的比例，始终只挂一对。+108 不移除其他来源的附层。
    fn show(&self, active: &mut Vec<AttachedAnimation>, first: usize, scale: f32, now: i32) -> Result<()> {
        active.retain(|v| !self.layers.iter().any(|layer| layer.owns(&v.clock)));
        for clip in &self.layers[first..first + 2] {
            let mut layer = clip.start(now, 0.)?;
            layer.clock.detach_on_finish = false;
            layer.scale = scale;
            active.push(layer);
        }
        Ok(())
    }

    /// 67CE0E 查询 ETC 2 的结束位，再以 AD8720 所取 ETC 4 的实际时长倒推退场时刻。
    fn advance_photon(&self, active: &mut Vec<AttachedAnimation>, remain: i32, now: i32) -> Result<()> {
        if let Some(layer) = active.iter().find(|v| self.layers[2].owns(&v.clock)) {
            if IsEnd(&layer.clock) {
                let scale = layer.scale;
                self.show(active, 0, scale, now)?;
            }
        } else if remain <= self.layers[4].clip.duration_ms()
            && let Some(layer) = active.iter().find(|v| self.layers[0].owns(&v.clock)) {
            let scale = layer.scale;
            self.show(active, 4, scale, now)?;
        }
        Ok(())
    }
}

pub(super) struct Bomb {
    bonus: i32,
    diameter: u16,
    base: u16,
    aura: CNRDAuraModule,
    changes: [ChangeStatus; 2],
    damage: f32,
    interval: i32,
    tick: IntervalTimer,
    flames: IntervalTimer,
    landed: Option<i32>,
    due: bool,
    started: bool,
}

impl Bomb {
    /// 67D090 按 WORD 顺序取两个直径，后者整除二作范围半径。+890 和 +894 保存百分数。
    pub(super) fn read(r: &mut dnf_protocol::Reader<'_>) -> Result<Box<Self>> {
        let bonus = i32::from(r.u16()?);
        let diameter = r.u16()?;
        let radius = i32::from(r.u16()?) / 2;
        let mut change = |kind| -> Result<ChangeStatus> {
            Ok(crate::global::status::CreateChangeStatus(kind, true, -(f32::from(r.u16()?) * 0.1)))
        };
        let changes = [change(stat::MOVE_SPEED)?, change(stat::JUMP_POWER)?];
        let damage = r.u32()? as f32;
        let interval = i32::from(r.u16()?);
        let base = r.u16()?;
        ensure!(
            base > 0 && radius > 0 && interval > 0,
            "invalid NapalmBomb size or interval"
        );
        // 67DC21…67DC64，102A120 为场地纵轴比例，火苗与攻击使用独立的 B2FA40。
        let area = 29_i64 * i64::from(radius) * i64::from(radius) * 4 / 100;
        let cadence = 5_000_000i64
            .checked_div(area)
            .context("zero NapalmBomb area")?;
        ensure!(cadence > 0, "invalid NapalmBomb fire cadence");
        Ok(Box::new(Self {
            bonus,
            diameter,
            base,
            damage,
            aura: CNRDAuraModule::new(
                ItemAura {
                    radius,
                    change: changes[0].clone(),
                },
                None,
                None,
            ),
            changes,
            interval,
            tick: IntervalTimer::new(interval, -1, true, false),
            flames: IntervalTimer::new(cadence.try_into()?, -1, false, true),
            landed: None,
            due: false,
            started: false,
        }))
    }
    /// 67D25F 只缩放飞行主体。爆炸的攻击力另传给子物件，区域 ATK 只保存固定魔法伤害。
    pub(super) fn scale(&self) -> f32 {
        f32::from(self.diameter) / f32::from(self.base)
    }
    /// 67D1C8 固定列写入 +5D8，普通动画碰撞不介入 67D57F 指定接触。
    pub(super) fn install(&self, o: &mut PassiveObject) -> Result<()> {
        o.attack.as_mut().context("missing NapalmBomb ATK")?.damage =
            self.damage * o.fixed_damage_scale;
        o.vanish_on_collision = false;
        o.attack_enabled = false;
        Ok(())
    }
}

impl PassiveObject {
    /// 5EC8B0、5F6A30 安装伤害加成、负一层和相同的尺寸，主体保留唯一爆炸框。
    pub(super) fn install_napalm_explosion(&mut self, scale: f32) -> Result<()> {
        let Class::CNNapalmBombExplosion(layer) = &self.definition.class else {
            return Ok(());
        };
        let mut layer = layer.start(self.last, 0.)?;
        layer.scale = scale;
        self.attached.push(layer);
        self.attack
            .as_mut()
            .context("missing NapalmBombExplosion ATK")?
            .damage_bonus = self.level;
        self.vanish_on_collision = false;
        self.class_sound("BOMB_05");
        Ok(())
    }

    /// 67DB90 用父物件为直接来源。落点 X 与 PTL 采样时刻有关，Y、Z 固定，附加区仅含爆炸直径。
    pub(super) fn napalm_creation(&self) -> Option<source_creation::Creation> {
        let Class::CNNapalmBomb(d) = &self.definition.class else {
            return None;
        };
        let n = self.additional.napalm.as_ref()?;
        let [x, y, _] = self.position();
        Some(source_creation::Creation {
            definition: d.child.clone(),
            level: n.bonus,
            position: [x, y, 0],
            direction: dnf_protocol::peer::ObjectDirection::Neutral,
            owner: self.peer_id,
            master: Some(self.candidate().key),
            controller: self.creation_controller.or(self.peer_id),
            data: n.diameter.to_le_bytes().to_vec(),
            fixed_axes: [false, true, true],
            character_parameters: false,
        })
    }

    /// 67DB30 落地后拆 PTL 和主体，67CDF0 仅给两层实例写透明度。期限、攻击与火苗各自计时。
    pub(super) fn advance_napalm(&mut self, now: i32, finished: bool) -> Result<bool> {
        let def = self.definition.clone();
        if matches!(def.class, Class::CNNapalmBombExplosion(_)) {
            if finished && self.native_controls() {
                self.destroy()?;
            }
            return Ok(true);
        }
        let Class::CNNapalmBomb(d) = &def.class else {
            return Ok(false);
        };
        let Some(n) = self.additional.napalm.as_ref() else {
            return Ok(true);
        };
        if n.landed.is_none() {
            if GetZPos(self) > 0 {
                return Ok(true);
            }
            let scale = n.aura.aura.radius as f32 * (1. / 225.);
            self.motion.position[2] = 0.;
            self.particle = None;
            self.motion.velocity = [0.; 3];
            self.install_motion(String::new(), None, now)?;
            self.outputs.push((
                self.id,
                self.position(),
                self.motion.right,
                Command::Shake([4, 400]),
            ));
            if self.native_controls()
                && let Some(c) = self.napalm_creation()
            {
                self.source_children.push(c);
            }
            d.show(&mut self.attached, if d.photon { 2 } else { 0 }, scale, now)?;
            self.play_motion_sound(10000, if d.photon { "BECK_CIRCLE_LOOP" } else { "SIZZLE_LOOP" });
            self.attack_enabled = true;
            // 67D4E0 非立即计时，先判断寿命再检查周期，仍须通过光环实际成员校验。
            let interval = self.additional.napalm.as_ref().unwrap().interval;
            self.begin_contact_series((self.level.saturating_sub(1).max(0) / interval) as usize);
            self.additional.napalm.as_mut().unwrap().landed = Some(now);
        }
        let controls = self.native_controls();
        let n = self.additional.napalm.as_mut().unwrap();
        let age = now.wrapping_sub(n.landed.unwrap());
        if age >= self.level {
            if controls {
                self.destroy()?;
            }
            return Ok(true);
        }
        if n.tick.isOnEvent(age) {
            self.history.reset_for_attack();
            n.due = controls;
        }
        let remain = self.level - age;
        if d.photon {
            d.advance_photon(&mut self.attached, remain, now)?;
            return Ok(true);
        }
        let alpha = if remain <= 1000 {
            Some((remain * 255 / 1000) as u8)
        } else if age <= 1000 {
            Some((age * 255 / 1000) as u8)
        } else {
            None
        };
        for (i, layer) in self.attached.iter_mut().enumerate() {
            layer.clock.alpha_override = if let Some(a) = alpha {
                Some(a)
            } else if i == 0 {
                Some(255)
            } else {
                let elapsed = crate::animation::triangle_phase((age - 1000) as u64, 500)? as i32;
                Some(GetUniformVelocity(255., 128., elapsed, 500) as u8)
            };
        }
        Ok(true)
    }

    /// 67DE7E 在落地后才调用范围模块。房间据此收集怪物与 APC，无需其他光环共同存在。
    pub(crate) fn napalm_aura(&self) -> Option<&CNRDAuraModule> {
        let n = self.additional.napalm.as_deref()?;
        n.landed.map(|_| &n.aura)
    }

    /// 67DE7E、578430、67D640。43 号附加在进入时安装，离开及来源销毁后由公共属性投影撤销。
    pub(super) fn scan_napalm(
        &mut self,
        now: i32,
        team: u16,
        actors: &[AuraActor],
        out: &mut AuraChanges,
    ) {
        let owner = AuraActor {
            identity: self.local_identity(),
            position: self.position(),
            team,
            excluded: false,
        };
        let Some(n) = self
            .additional
            .napalm
            .as_mut()
            .filter(|n| n.landed.is_some())
        else {
            return;
        };
        let source = AuraSource {
            actor: out.owner.unwrap_or(owner.identity),
            object: Some((self.id, self.motion.spawn.at)),
        };
        let scanned = n
            .aura
            .scan_field(now, 250, owner, actors, true, 43, source, out);
        for &id in &n.aura.members {
            out.maintain_pair(source, id, 43, scanned, |_| true, |_| n.changes.clone());
        }
        // 67D4E0 只在控制席的 B2FAA0 到期时提交，按成员身份取当前脚底，先前没消费的命中不跨轮复用。
        if !std::mem::take(&mut n.due) {
            return;
        }
        self.native_hits.clear();
        for actor in actors
            .iter()
            .filter(|a| !a.excluded && n.aura.members.contains(&a.identity))
        {
            let key = self.scene.iter().find_map(|c| match c.key {
                Key::Monster(id) | Key::Character(id) if id == actor.identity => Some(c.key),
                _ => None,
            });
            if let Some(target) = key {
                let [x, y, _] = actor.position;
                self.native_hits.push(NativeHit {
                    target,
                    contact: crate::global::attack::GetBoundRect(x, y, 0),
                    flags: [1, 1],
                });
            }
        }
    }

    /// 67D57F 接收端只消费 13h，不再次扫描并自行产生另一份接触。
    pub(super) fn napalm_accepts(&self, target: Key) -> bool {
        let Some(n) = &self.additional.napalm else {
            return true;
        };
        n.landed.is_some()
            && matches!(target,Key::Monster(id)|Key::Character(id) if n.aura.members.contains(&id))
    }

    /// 67DC81 和 67DF4C 两种采样分别发独立火苗和 AreaFireLight PTL，均先过 4A6CE0 圆形距离门。
    pub(super) fn napalm_particles(&mut self, scene: &mut ParticleScene, now: i32) -> Result<()> {
        let Class::CNNapalmBomb(d) = &self.definition.class else {
            return Ok(());
        };
        let point = self.position();
        let Some(n) = &mut self.additional.napalm else {
            return Ok(());
        };
        let Some(start) = n.landed else { return Ok(()) };
        let age = now.wrapping_sub(start);
        let mut random = |bound: i32| {
            crate::random::next_time_random(None, &mut self.random, &mut || now as u32) as i32
                % bound
        };
        let radius = n.aura.aura.radius;
        let mut emit = |scene: &mut ParticleScene, r: i32, initial: bool| -> Result<()> {
            if r <= 0 {
                return Ok(());
            }
            let y = r * 29 / 100;
            let dy = random(y * 2 + 1) - y;
            let dx = random(r * 2 + 1) - r;
            let at = [point[0] + dx, point[1] + dy, 0];
            if !object_in_range(point, at, r) {
                return Ok(());
            }
            if initial {
                let scale = std::array::from_fn(|_| {
                    crate::random::interpolate_range(0.7, 1., random(100), 99) as f32
                });
                // 67D94E…67DB0F 两层火苗的首帧时长相同，由场地中心到采样点的距离决定。
                let delay = crate::global::motion::GetDistanceObject(point, at, false) * 2;
                let mut clip = d.fire.clip.clone();
                crate::global::animation::SetFrameDelayTime(&mut Arc::make_mut(&mut clip).frames[0], delay);
                let particle = scene.animation(d.fire.path, &clip, at, now)?;
                if let Some(flame) = &d.flame {
                    let mut layer = flame.start(now)?;
                    layer.setFrameDelay(0, delay)?;
                    layer.setImageRate(scale);
                    particle.overlay = Some(Box::new((flame.path.into(), layer, String::new())));
                    particle.overlay_order = 1;
                }
                particle.motion.right = random(2) != 0;
                if let crate::particle_scene::Visual::Animation(_, clock) = &mut particle.visual {
                    clock.setImageRate(scale);
                }
            } else {
                scene.emit_at_position(&d.light, at, self.motion.right, now);
            }
            Ok(())
        };
        if !std::mem::replace(&mut n.started, true) {
            // 67DC69 的两张密度表。低档仍进入定时器，初始阶段不发散点。
            let counts = if d.photon { [0, 10, 20] } else { [0, 20, 40] };
            for _ in 0..counts[scene.quality.min(2)] {
                emit(scene, radius - 20, true)?;
            }
        }
        if age < self.level - 1500 {
            while n.flames.isOnEvent(age) {
                emit(scene, radius, false)?;
            }
        }
        Ok(())
    }
}
