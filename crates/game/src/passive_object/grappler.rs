//! 655E90 按 CNSuplexSub 构造种类选择独立图形。主体只有一份攻击框和命中历史。
use crate::global::animation::{GetAnimationFrameIndex, GetFrameStartTime};
use crate::global::attack::{AddHitObject, GetCustomAttackInfo, SetCurrentAttackPower};
use crate::global::object::GetZPos;
use super::*;
mod spike;
pub(crate) use spike::{SpikeClips, SpikeTrail};

/// 655BB0 的两个强化图形由四种落地波共用。
pub(super) fn clips(a: &Archive, index: u32) -> Result<Box<[EffectClip]>> {
    let mut names = vec![
        "passiveobject/character/fighter/animation/suplexsubpowerup1.ani",
        "passiveobject/character/fighter/animation/suplexsubpowerup2.ani",
    ];
    match index {
        21001 => names.push("character/fighter/effect/animation/suplexdust.ani"),
        21008 => names.extend([
            "character/fighter/effect/animation/jumpsuplex/crashunder.ani",
            "character/fighter/effect/animation/jumpsuplex/crashover.ani",
        ]),
        21016 => names.extend([
            "passiveobject/character/fighter/animation/legsuplexsubeffect1.ani",
            "passiveobject/character/fighter/animation/legsuplexsubeffect2.ani",
        ]),
        21003 => names.extend([
            "passiveobject/character/fighter/animation/throwenemysub1.ani",
            "passiveobject/character/fighter/animation/throwenemysub2.ani",
        ]),
        _ => anyhow::bail!("invalid CNSuplexSub"),
    }
    names.into_iter().map(|p| EffectClip::load(a, p)).collect()
}

/// 655FDF、6561BA 和 65641B 的比例从实例攻击框宽度计算，空绞锤按当前 Z 决定翻转和数量。
pub(super) fn emit(
    o: &PassiveObject,
    clips: &[EffectClip],
    width: i32,
    now: i32,
    effects: &mut Vec<WorldAnimation>,
) -> Result<()> {
    let pos = o.position();
    let size = width as f32
        * match o.definition.index {
            21008 => 1. / 120.,
            21016 => 0.004,
            21003 => 0.005,
            _ => 0.01,
        };
    for (i, c) in clips.iter().enumerate() {
        let mut effect = c.CreateDrawOnlyObject(now, pos, o.motion.right)?;
        effect.scale = size;
        match o.definition.index {
            21016 => {
                if i != 0 && pos[2] <= 0 {
                    break;
                }
                effect
                    .animation
                    .set_flip_type(if pos[2] > 0 { 1 } else { 3 });
            }
            21003 => effect.depth_offset = (size * if i == 0 { -2.5 } else { 2.5 }) as i32,
            21008 if i == 0 => effect.depth_offset = (-10. * size) as i32,
            _ => (),
        }
        effects.push(effect);
    }
    Ok(())
}

use crate::character::{grab::Suspension, movement::MovementDirection};
use factory::Class;

/// 5CF67A…5CF7B5 的静态表只解析一次，不在碰撞回调中读档。
pub(super) struct Typhoon {
    distance: [i32; 2],
    period: [i32; 2],
    height: i32,
    inward: i32,
    rise: i32,
    finish: EffectClip,
    floor: EffectClip,
    attack: AttackInfo,
    streams: Vec<Arc<crate::particle_scene::GraphicSource>>,
    core: EffectClip,
    spin: Vec<EffectClip>,
}

impl Typhoon {
    /// 658B20 与 5CF560 分别取得创建数据、旋转速度和半径。
    pub(super) fn load(a: &Archive) -> Result<Box<Self>> {
        let d = dnf_pvf::sd::Document::parse(&a.read("data/skill/fighter.sd")?)?;
        let mut streams = Vec::new();
        for name in [
            "typhoon1",
            "typhoon2",
            "typhoon3",
            "typhoonpaper1",
            "typhoonpaper2",
        ] {
            let path = format!("passiveobject/character/fighter/particle/{name}.ptl");
            streams.push(crate::global::particle::CreateParticleCreater(a, &path)?);
        }
        let mut spin = vec![];
        for path in [
            "character/fighter/effect/animation/typhoon/spin1-1.ani",
            "character/fighter/effect/animation/typhoon/spin2-1.ani",
            "character/fighter/effect/animation/typhoon/spin3.ani",
            "character/fighter/effect/animation/typhoon/spin4.ani",
            "character/fighter/effect/animation/typhoon/spin1-2.ani",
            "character/fighter/effect/animation/typhoon/spin2-2.ani",
        ] {
            spin.push(EffectClip::load(a, path)?);
        }
        Ok(Box::new(Self {
            spin,
            distance: [d.int("tp min distance")?, d.int("tp max distance")?],
            streams,
            core: EffectClip::load(
                a,
                "passiveobject/character/fighter/animation/typhoon/spincore.ani",
            )?,
            period: [d.int("tp min round time")?, d.int("tp max round time")?],
            height: d.int("tp max height")?,
            inward: d.int("tp distance velocity")?,
            rise: d.int("tp height velocity")?,
            finish: EffectClip::load(
                a,
                "passiveobject/character/fighter/animation/typhoon/finish.ani",
            )?,
            floor: EffectClip::load(
                a,
                "passiveobject/character/fighter/animation/typhoon/finishfloor.ani",
            )?,
            attack: crate::attack::AttackInfo::from_script(
                &a.read("passiveobject/character/fighter/attackinfo/typhoonsubfinish.atk")?,
            )?,
        }))
    }
}

struct Orbit {
    origin: [i32; 3],
    kind: u8,
    angle: f32,
    radius: f32,
    z: i32,
    height: i32,
}

pub(super) struct Storm {
    last: i32,
    next: i32,
    interval: i32,
    damage: [i32; 2],
    finish: bool,
    targets: BTreeMap<Identity, Orbit>,
    width: i32,
    started: i32,
    rendered: bool,
}

impl PassiveObject {
    pub(crate) const TYPHOON_SUB: u32 = 21017;
    pub(crate) const TYPHOON_TARGET: u8 = 2;
    /// 末日风暴目标通知的附加区字节数，包括两个身份字段和一个目标类别。
    pub(crate) const TYPHOON_TARGET_SIZE: usize = size_of::<[u16; 2]>() + size_of::<u8>();
    /// 末日风暴子物件进入终结阶段的状态号。
    const TYPHOON_FINISH: u8 = 4;

    /// 6F17DE…6F1921 先登记首个目标。固定物与不可抓取受体只承受攻击。
    pub(crate) fn bind_typhoon(
        &mut self,
        now: i32,
        interval: i32,
        width: i32,
        damage: [i32; 2],
        first: Identity,
        kind: u8,
        origin: [i32; 3],
        height: i32,
    ) -> Result<()> {
        ensure!(interval > 0 && kind <= 2, "invalid typhoon interval");
        self.additional.typhoon = Some(Box::new(Storm {
            last: now,
            next: now,
            interval,
            damage,
            finish: false,
            targets: BTreeMap::new(),
            width,
            started: now,
            rendered: false,
        }));
        self.add_typhoon_target(first, kind + 4, origin, height);
        // 6580EE、65815C、6581CF 和 658249。画质降采样来自每份 PTL 的 display effect rate。
        if let Class::CNTyphoonSub(src) = &self.definition.class {
            for source in &src.streams {
                crate::global::particle::AddParticleObject(crate::particle_scene::MotionEmitter::new(
                        source,
                        self.position(),
                        1.,
                        now,
                    ), &mut self.motion_emitters);
            }
            self.attached.push(AttachedAnimation {
                offset: [0; 2],
                scale: 1.,
                ground: false,
                path: src.core.path.to_owned(),
                clock: src.core.start(now)?,
                layer: 1,
            });
        }
        // 657ACE 的状态 2 用物件自己的 10000 组，离场走 658A46 的同组停止。
        self.play_motion_sound(10000, "GIGANTIC_TYPHOON_LOOP");
        Ok(())
    }

    /// 6F19F8 → 657A1D。角色进入收尾时立即停止风声，状态 4 的伤害仍等待物件确认。
    pub(crate) fn typhoon_rise(&mut self, outputs: &mut Vec<ObjectOutput>) {
        if self.motion_sound_group.is_some() && !self.typhoon_finished() {
            self.stop_motion_sound();
            self.class_sound("GIGANTIC_TYPHOON_UP");
            outputs.append(&mut self.outputs);
        }
    }

    /// 65A7CB 第四附层只在画质大于一时附加，保留实际三个前置层和主体的攻击记录。
    pub(crate) fn render_grappler_layers(&mut self, quality: usize) -> Result<()> {
        match self.definition.class {
            Class::CNTyphoonSub(_) => self.render_typhoon(quality),
            Class::CNWildCannonSpikeExp(_) if quality <= 1 => {
                self.attached.truncate(3);
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// 658E98 的两组显示对象复用物件的附层时钟。6597F2 单独改写第四幅动作的双轴展开。
    pub(crate) fn render_typhoon(&mut self, quality: usize) -> Result<()> {
        let Some(s) = self
            .additional
            .typhoon
            .as_mut()
            .filter(|s| !s.finish && !s.rendered)
        else {
            return Ok(());
        };
        let Class::CNTyphoonSub(src) = &self.definition.class else {
            return Ok(());
        };
        for (i, clip) in src.spin.iter().enumerate() {
            if matches!(i, 1 | 5) && quality <= 1 {
                continue;
            }
            let mut clock = clip.start(s.started)?;
            let scale = if i == 3 {
                clock.set_flip_type(3);
                s.width as f32 * f32::from_bits(0x3bb40b41)
            } else {
                1.
            };
            self.attached.push(AttachedAnimation {
                offset: [0; 2],
                scale,
                ground: i == 3,
                path: clip.path.to_owned(),
                clock,
                layer: match i {
                    1 => 1,
                    2 => 2,
                    4 | 5 => -1,
                    _ => 0,
                },
            });
        }
        s.rendered = true;
        Ok(())
    }

    /// 657BC0…657C28 控制端只为新加入的活目标查一次 +310，接收端不根据 13 另行增员。
    pub(crate) fn collecting_typhoon(&self, id: Identity, stuck: bool) -> bool {
        !stuck
            && !self.remote
            && self
                .additional
                .typhoon
                .as_ref()
                .is_some_and(|s| !s.finish && !s.targets.contains_key(&id))
    }

    /// 657C6C 对非固定物再查 +30C(0)，类别 3、4 的受体跟随风暴。
    pub(crate) fn typhoon_hit(&mut self, id: Identity, fixture: bool, special: bool) {
        let Some(c) = self
            .scene
            .iter()
            .find(|c| c.network == Some(id) && c.alive && c.hp != Some(0))
        else {
            return;
        };
        let Some(b) = self
            .hold_targets
            .iter()
            .find(|b| b.key == c.key && b.hittable)
        else {
            return;
        };
        let kind = if fixture {
            6
        } else if !b.grabbable_without_flag {
            5
        } else if special {
            3
        } else {
            4
        };
        self.add_typhoon_target(id, kind, c.position, b.height);
        if let Some(identity) = self.network_identity() {
            let [a, b] = id[0].to_le_bytes();
            let [c, d] = id[1].to_le_bytes();
            self.messages.push(
                dnf_protocol::peer::SkillEffectPacket {
                    identity,
                    skill: Self::TYPHOON_TARGET,
                    data: [a, b, c, d, kind],
                }
                .message(),
            );
        }
    }

    /// 6588A0 登记首个目标之后才开放追加，同一网络身份的重复包不重置轨迹。
    pub fn receive_typhoon(&mut self, p: dnf_protocol::peer::SkillEffectPacket<{ Self::TYPHOON_TARGET_SIZE }>) -> bool {
        if !self.remote || self.dead || self.network_identity() != Some(p.identity) || p.skill != Self::TYPHOON_TARGET
        {
            return false;
        }
        let [a, b, c, d, kind] = p.data;
        let id = [u16::from_le_bytes([a, b]), u16::from_le_bytes([c, d])];
        if !(3..=6).contains(&kind)
            || self
                .additional
                .typhoon
                .as_ref()
                .is_none_or(|s| s.finish || s.targets.contains_key(&id))
        {
            return false;
        }
        let Some(c) = self
            .scene
            .iter()
            .find(|c| c.network == Some(id) && c.alive && c.hp != Some(0))
        else {
            return false;
        };
        let Some(b) = self
            .hold_targets
            .iter()
            .find(|b| b.key == c.key && b.hittable && (kind >= 5 || b.grabbable_without_flag))
        else {
            return false;
        };
        if let Some(Key::Character(owner)) = self.master
            && self.scene.iter().any(|v| {
                v.network == Some(owner) && !v.confused && v.team.is_some() && v.team == c.team
            })
        {
            return false;
        }
        self.add_typhoon_target(id, kind, c.position, b.height);
        true
    }

    /// 5CF821 保留初始半径和相位，重复接触不回拨绕转。
    fn add_typhoon_target(&mut self, id: Identity, kind: u8, origin: [i32; 3], height: i32) {
        let [x, y, _] = self.position();
        let Class::CNTyphoonSub(src) = &self.definition.class else {
            return;
        };
        let Some(s) = self.additional.typhoon.as_mut().filter(|s| !s.finish) else {
            return;
        };
        s.targets.entry(id).or_insert_with(|| {
            let dx = (origin[0] - x) as f32;
            let dy = (y - origin[1]) as f32 / 0.29;
            Orbit {
                origin,
                kind,
                height,
                z: origin[2],
                radius: dx
                    .hypot(dy)
                    .clamp(src.distance[0] as f32, src.distance[1] as f32),
                angle: crate::global::math::Atan2(dy, dx),
            }
        });
    }

    /// 6584CB 为已登记的受体提供直接接触，公共判交器仍只核销一条记录。
    pub(super) fn typhoon_direct(&self, id: Identity) -> bool {
        !self.dead
            && self
                .additional
                .typhoon
                .as_ref()
                .is_some_and(|s| s.targets.contains_key(&id))
    }

    /// 6F1857、6F1888 的直接伤害和周围伤害在命中时按实际目标选择。
    pub(super) fn typhoon_attack(&self, id: Identity) -> Option<AttackInfo> {
        let mut atk = self.attack.clone()?;
        let s = self.additional.typhoon.as_ref()?;
        SetCurrentAttackPower(
            &mut atk,
            s.damage[usize::from(!s.targets.contains_key(&id))] as f32,
        );
        Some(atk)
    }

    /// 5CF991…5CFA06 的横向圆周和 29% 纵深，只有可抓取目标进入状态九。
    pub(crate) fn typhoon_hold(&self, id: Identity) -> Option<Suspension> {
        let s = self.additional.typhoon.as_ref()?;
        let t = s.targets.get(&id)?;
        if self.dead || s.finish || !matches!(t.kind, 3 | 4) {
            return None;
        }
        let [x, y, _] = self.position();
        let (sin, cos) = t.angle.sin_cos();
        Some(Suspension {
            origin: t.origin,
            position: [
                (x as f32 + t.radius * cos) as i32,
                (y as f32 - t.radius * sin * 0.29) as i32,
                t.z,
            ],
            facing: if self.motion.right {
                MovementDirection::Left
            } else {
                MovementDirection::Right
            },
            impulse: None,
            shakeable: false,
            protect_target: false,
            attached_at: None,
        })
    }

    /// 6E7590 的控制权判断后仅有物件状态四可以提交终结攻击，拒绝重复和缺失字段。
    pub(crate) fn accepts_typhoon_finish(&self, state: u8, args: &[i32]) -> Option<bool> {
        (self.definition.index == Self::TYPHOON_SUB && state == Self::TYPHOON_FINISH).then(|| {
            self.remote && !self.dead
                && matches!(args,&[a,b,r] if a>=0 && b>=0 && r>0)
                && self.additional.typhoon.as_ref().is_some_and(|s| !s.finish)
        })
    }

    /// 结束动作有独立寿命，此时角色离开状态 39 不再回收它。
    pub(crate) fn typhoon_finished(&self) -> bool {
        self.additional.typhoon.as_ref().is_some_and(|s| s.finish)
    }

    /// 6E7573 的最后一击复用现有物件及其命中表，独立地面层不参与伤害判交。
    pub(crate) fn end_typhoon(
        &mut self,
        now: i32,
        damage: [i32; 2],
        size: i32,
    ) -> Result<Option<WorldAnimation>> {
        let def = self.definition.clone();
        let Class::CNTyphoonSub(src) = &def.class else {
            return Ok(None);
        };
        if self.typhoon_finished() {
            return Ok(None);
        }
        let Some(mut s) = self.additional.typhoon.take() else {
            return Ok(None);
        };
        if self.native_controls()
            && let Some([network_id, object_id]) = self.peer_id
        {
            let p = dnf_protocol::peer::SetStatePacket {
                network_id,
                object_id,
                state: Self::TYPHOON_FINISH,
                arguments: vec![damage[0], damage[1], size],
            };
            self.messages
                .push(dnf_protocol::peer::ObjectMessage::State(p).message()?);
        }
        s.finish = true;
        s.damage = damage;
        self.attack = Some(src.attack.clone());
        self.motion_emitters.clear();
        self.attached.clear();
        self.play_effect_motion(&src.finish, now)?;
        self.history.reset_for_attack();
        self.attack_enabled = true;
        let mut floor = src
            .floor
            .CreateDrawOnlyObject(now, self.position(), self.motion.right)?;
        let width = self
            .animation
            .as_ref()
            .and_then(|a| {
                a.clip
                    .frames
                    .iter()
                    .flat_map(|f| &f.attack_boxes)
                    .map(|b| b[3])
                    .max()
            })
            .unwrap_or_default();
        if width > 0 && size > 0 {
            floor.scale = size as f32 / width as f32;
            self.scale_motion(floor.scale)?;
        }
        self.additional.typhoon = Some(s);
        Ok(Some(floor))
    }

    /// 658314 重置周期命中记录。5CF7BA 按实际时间推进，离场、死亡的受体立即注销。
    pub(super) fn advance_typhoon(&mut self, now: i32, finished: bool) -> Result<()> {
        let Class::CNTyphoonSub(src) = &self.definition.class else {
            return Ok(());
        };
        let point = self.position();
        for emitter in &mut self.motion_emitters {
            crate::global::particle::SetCNRDObjectParticlePos(emitter, point);
        }
        let Some(s) = self.additional.typhoon.as_mut() else {
            return Ok(());
        };
        if s.finish {
            if finished {
                self.destroy()?;
            }
            return Ok(());
        }
        if now.wrapping_sub(s.next) >= 0 {
            self.history.reset_for_attack();
            s.next = now.wrapping_add(s.interval);
        }
        let dt = now.wrapping_sub(s.last).max(0);
        s.last = now;
        s.targets.retain(|id, t| {
            if !self.scene.is_empty()
                && !self
                    .scene
                    .iter()
                    .any(|c| c.network == Some(*id) && c.alive && c.hp != Some(0))
            {
                return false;
            }
            t.radius = (t.radius - (src.inward * dt / 1000) as f32).max(src.distance[0] as f32);
            let period = crate::random::interpolate_range(
                src.period[1] as f32,
                src.period[0] as f32,
                t.radius as i32 - src.distance[0],
                src.distance[1] - src.distance[0],
            );
            if period > 0. {
                t.angle += std::f32::consts::TAU * dt as f32 / period as f32
                    * if self.motion.right { 1. } else { -1. };
            }
            if t.kind == 4 {
                t.z = (t.z + src.rise * dt / 1000).min((src.height - t.height / 2).max(0));
            }
            if t.kind == 3 {
                t.z = (t.z - src.rise * dt / 1000).max(0);
            }
            true
        });
        Ok(())
    }
}

/// 6DC200 的受体集合由施放者持有，21034 和 21038 只在实际命中时读取。
pub(crate) type SpikeTargets = std::sync::Mutex<std::collections::BTreeSet<Identity>>;

/// 65A330 的四个浮点伤害依次对应首击、周围、末击和末击周围。
pub(super) struct Blast {
    damage: [f32; 4],
    targets: std::sync::Weak<SpikeTargets>,
    final_hit: bool,
    particle: bool,
    trail: SpikeTrail,
}

pub(super) struct Spike {
    final_attack: AttackInfo,
    source: Arc<crate::particle_scene::GraphicSource>,
}
impl Spike {
    /// 65B126 取 OBJ 的第零个额外 ATK，65B254 使用相对 PTL。
    pub(super) fn load(a: &Archive, owner: &str, d: &PassiveObjectDocument) -> Result<Box<Self>> {
        let path = relative(
            owner,
            d.attacks.first().context("missing spike final attack")?,
        )?;
        Ok(Box::new(Self {
            final_attack: AttackInfo::from_script(&a.read(&path)?)?,
            source: crate::global::particle::CreateParticleCreater(
                a,
                "passiveobject/character/fighter/particle/wildcannonspikeexp.ptl",
            )?,
        }))
    }
}

impl PassiveObject {
    /// 配置本次爆炸，不修改归档中的 ATK 共用模板。
    pub(crate) fn install_spike(
        &mut self,
        damage: [f32; 4],
        targets: std::sync::Weak<SpikeTargets>,
        trail: SpikeTrail,
    ) {
        self.additional.spike = Some(Box::new(Blast {
            damage,
            targets,
            final_hit: false,
            particle: false,
            trail,
        }));
    }

    /// 65B3D8 物件提前注销时也要让仍由它持有的地面和岩石进入消失动作。
    pub(super) fn release_spike_trail(&mut self) {
        if let Some(b) = self.additional.spike.as_mut() {
            b.trail.release(self.last, 0);
        }
    }

    /// 依据同一技能的目标表选择直接或周围伤害。
    pub(super) fn spike_attack(&self, id: Identity) -> Option<AttackInfo> {
        let b = self.additional.spike.as_ref()?;
        let mut atk = self.attack.clone()?;
        let direct = b
            .targets
            .upgrade()
            .is_some_and(|t| t.lock().unwrap().contains(&id));
        SetCurrentAttackPower(
            &mut atk,
            b.damage[usize::from(b.final_hit) * 2 + usize::from(!direct)],
        );
        Some(atk)
    }

    /// 65B0F2 换攻击并重置记录，65B212 仅在第十四帧创建一次发射器。
    pub(super) fn advance_spike(&mut self, now: i32, finished: bool) -> Result<()> {
        if finished {
            return self.destroy();
        }
        let Some(frame) = self
            .animation
            .as_ref()
            .and_then(|a| GetAnimationFrameIndex(a))
        else {
            return Ok(());
        };
        let Class::CNWildCannonSpikeExp(src) = &self.definition.class else {
            return Ok(());
        };
        let Some(b) = self.additional.spike.as_mut() else {
            return Ok(());
        };
        if frame >= 10 && !b.final_hit {
            b.final_hit = true;
            let mut atk = src.final_attack.clone();
            SetCurrentAttackPower(&mut atk, b.damage[3]);
            self.attack = Some(atk);
            self.history.reset_for_attack();
        }
        // 65B17F…65B1F6 在第十三帧按主体剩余帧时间安排破碎，跨帧时负余时立即生效。
        if frame >= 13 && !b.trail.is_empty() {
            let clock = self.animation.as_ref().context("WildCannonSpikeExp")?;
            let remaining =
                GetFrameStartTime(clock, 14) - clock.frame_start_ms - clock.frame_elapsed_ms();
            b.trail.release(now, remaining.max(0));
        }
        if frame >= 14 && !b.particle {
            b.particle = true;
            crate::global::particle::AddParticleObject(crate::particle_scene::MotionEmitter::new(
                    &src.source,
                    self.position(),
                    self.body_scale(),
                    now,
                ), &mut self.motion_emitters);
        }
        Ok(())
    }
}

/// 6B6169 用 Wall 或 Floor 与序号 0..2 取三个图形，额外 ATK 也按相同的分支选择。
pub(crate) struct ThrowClips {
    attacks: [AttackInfo; 2],
    layers: Vec<EffectClip>,
}

impl ThrowClips {
    /// 和物件定义一同预载，所有被投掷者共享片段，每次撞击使用独立的播放时钟。
    pub(crate) fn load(a: &Archive, body: &ObjectDefinition) -> Result<Self> {
        let attacks = [
            GetCustomAttackInfo(body, a, 0)?.context("BodyHitWall")?,
            GetCustomAttackInfo(body, a, 1)?.context("BodyHitFloor")?,
        ];
        let layers = [
            "character/fighter/effect/animation/throwenemy/wall0.ani",
            "character/fighter/effect/animation/throwenemy/wall1.ani",
            "character/fighter/effect/animation/throwenemy/wall2.ani",
            "character/fighter/effect/animation/throwenemy/floor0.ani",
            "character/fighter/effect/animation/throwenemy/floor1.ani",
            "character/fighter/effect/animation/throwenemy/floor2.ani",
        ]
        .into_iter()
        .map(|path| EffectClip::load(a, path))
        .collect::<Result<_>>()?;
        Ok(Self { attacks, layers })
    }
}

/// 6B5C80 的 CNBodyHit 可变长附加区。受体恢复前持续替换动态框，撞墙或落地只允许一次直击。
pub(super) struct ThrowBody {
    clips: Arc<ThrowClips>,
    display: bool,
    damage: [i32; 3],
    rebound: [i32; 2],
    weight: [i32; 2],
    bound: bool,
    origin: i32,
}

impl PassiveObject {
    /// 6B5CF0…6B5FEA 同一字段布局也允许野蛮冲撞仅提供首项。
    pub(crate) fn bind_throw_body(
        &mut self,
        key: u32,
        data: &[u8],
        clips: Arc<ThrowClips>,
    ) -> Result<()> {
        ensure!(matches!(data.len(), 4 | 31 | 32), "invalid CNBodyHit");
        let word = |i| i16::from_le_bytes([data[i], data[i + 1]]) as i32;
        let int = |i: usize| i32::from_le_bytes(data[i..i + 4].try_into().unwrap());
        self.body_target = Some(key);
        let full = data.len() >= 31;
        // 6B5C5D 默认开启，6B5FEA 有末字节才改写 +8C4。
        self.additional.throw_body = Some(Box::new(ThrowBody {
            clips,
            display: data.get(31) != Some(&0),
            damage: if full {
                [int(0), int(10), int(14)]
            } else {
                [int(0), 0, 0]
            },
            rebound: if full { [word(6), word(4)] } else { [0; 2] },
            weight: if full {
                [int(18), data[22] as i8 as i32]
            } else {
                [100000, 5]
            },
            bound: false,
            origin: GetZPos(self),
        }));
        Ok(())
    }

    /// 与怪物主动投掷区分归属，避免两套回收逻辑同时认领同一物件。
    pub(crate) fn thrown_by_skill(&self) -> bool {
        self.additional.throw_body.is_some()
    }

    /// 6B635F 在飞行第一次取得主体时读取初高，6B6755 按高度与上升方向决定反弹。
    pub(crate) fn throw_rebound(&self) -> Option<(i32, [i32; 2])> {
        let b = self.additional.throw_body.as_ref()?;
        (b.rebound[1] != 0 && !self.is_single_contact()).then_some((b.origin, b.rebound))
    }

    /// 6B63BC、6B65C6、6B680A。更换 ATK 后清空的是本实例历史，并且只指定被抛出的目标。
    pub(crate) fn follow_throw(
        &mut self,
        id: Identity,
        key: u32,
        pos: [i32; 3],
        right: bool,
        height: i32,
        weight: i32,
        wall: bool,
        now: i32,
        fx: &mut Vec<WorldAnimation>,
    ) -> Result<()> {
        if self.is_single_contact() || self.dead {
            return Ok(());
        }
        let Some(b) = self.additional.throw_body.as_mut() else {
            return Ok(());
        };
        if !b.bound {
            b.bound = true;
            b.origin = pos[2];
            AddHitObject(&mut self.history, key);
            let scale = 1. + (weight - b.weight[0]).max(0) as f32 * b.weight[1] as f32 * 0.000001;
            self.attack.as_mut().context("missing BodyHit.atk")?.damage =
                b.damage[0] as f32 * scale;
        }
        let i = if wall {
            1
        } else if pos[2] <= 0 {
            2
        } else {
            return Ok(());
        };
        if b.damage[i] == 0 {
            return Ok(());
        }
        if b.display {
            let mut point = pos;
            if wall {
                point[2] += height / 2;
            }
            for clip in &b.clips.layers[(i - 1) * 3..i * 3] {
                let mut effect = clip.CreateDrawOnlyObject(now, point, right)?;
                effect.scale = height as f32 * 0.00625;
                fx.push(effect);
            }
        }
        let mut attack = b.clips.attacks[i - 1].clone();
        SetCurrentAttackPower(&mut attack, b.damage[i] as f32);
        self.attack = Some(attack);
        self.motion.right = right;
        self.history.reset_for_attack();
        self.bind_single_contact(
            id,
            crate::collision::CollisionBox::from_bounds([
                pos[0],
                pos[1],
                pos[2] + height / 2,
                0,
                0,
                0,
            ]),
            [0; 2],
        );
        Ok(())
    }
}
