//! 猛毒之血。5CC510 抽签和发射，93B820 发送实际运动块，652580 从归属角色取得攻击参数。
use crate::global::object::{GetDirection, IsMyControlObject};
use crate::global::skill::{GetIntData, GetLevelData, GetSkill};
use crate::global::status::IsValidActiveStatus;
use super::*;
use crate::{
    action::Key,
    attack::AttackInfo,
    numeric::truncate_i32,
    particle::{Emitter, accepts_straight},
    passive_object::{ObjectDefinition, moving},
    skill::CNRDSkill,
};
use dnf_protocol::peer::{ParticleMovement, PassiveObjectPacket};
use dnf_pvf::particle::ParticleDocument;
type Packet = PassiveObjectPacket<ParticleMovement>;

pub(in crate::jobs::fighter) const BLOOD_OBJECT: u16 = 21020;
pub(super) use crate::jobs::constants::fighter::POISON_MASTERY as SKILL;

pub(in crate::jobs) struct Blood {
    definition: Arc<ObjectDefinition>,
    particle: Arc<ParticleDocument>,
}

impl Blood {
    /// 5CC6FD 和 93BF64 由 PTL 对象表解析模板，禁止使用贴图名代替工厂编号。
    pub(in crate::jobs) fn load(a: &Archive) -> Result<Self> {
        let particle = moving::load_motion(
            a,
            "passiveobject/character/fighter/particle/poisonmasteryblood.ptl",
        )?;
        let index = particle
            .objects
            .first()
            .context("missing PoisonMasteryBlood object")?
            .1;
        let definition = Arc::new(ObjectDefinition::load(a, index.try_into()?)?);
        Ok(Self {
            definition,
            particle,
        })
    }

    /// 5CC734 改次数，5CC75B 起改 X、Y 的首末速度，Z 仍来自 PTL。
    fn template(&self, s: &CNRDSkill) -> ParticleDocument {
        let mut d = (*self.particle).clone();
        d.max_count = GetIntData(s, 1, None);
        let speed = GetIntData(s, 2, None);
        crate::global::particle::SetSpeedToMoveParticle(&mut d, 0, speed);
        crate::global::particle::SetSpeedToMoveParticle(&mut d, 1, truncate_i32(f64::from(speed) * f64::from(0.65_f32)));
        d
    }
}

/// 5CC646 让角色高度先按单精度写回，再加当前 Z。
fn point(r: &CharacterRuntime) -> [i32; 3] {
    let [x, y, z] = r.position();
    [
        x,
        y,
        truncate_i32(f64::from(z) + f64::from(r.height as f32 * 0.6)),
    ]
}

impl Blood {
    /// 946D55 控制端只为学会猛毒之血的角色安排受击抽签。
    pub(in crate::jobs) fn active(&self, r: &CharacterRuntime) -> bool {
        IsMyControlObject(r) && crate::global::skill::GetSkillLevel(&r.skills, SKILL) > 0
    }

    /// 5CC545..5CC60F 取实际碰撞源。没有判定 STUCK 的分支，出血加在阈值一侧。
    pub(in crate::jobs) fn on_hit(
        &self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        world: &mut ObjectWorld,
        frame: crate::particle_quality::EffectFrame,
        attack: &AttackInfo,
    ) -> Result<()> {
        if !IsMyControlObject(r) || !attack.can_counter_attack() {
            return Ok(());
        }
        let Some(s) = GetSkill(&r.skills, SKILL).filter(|s| s.level > 0) else {
            return Ok(());
        };
        let threshold = GetLevelData(s, 0, s.level, None)
            + if IsValidActiveStatus(r, ActiveStatus::Bleeding) {
                GetIntData(s, 4, None)
            } else {
                0
            };
        if (r.damage.random_value() % 1000) as i32 > threshold {
            return Ok(());
        }
        let doc = self.template(s);
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        let now = r.resources.now_ms;
        let origin = Emitter::origin(&doc, point(r), right);
        let spawns =
            Emitter::new(now).advance_frame(&doc, now, origin, right, frame, || {
                r.damage.random_value()
            })?;
        let index = self.definition.index;
        if !world
            .permits_creation(r.network_identity.map(Key::Character), index)
        {
            return Ok(());
        }
        let owner = r.network_identity.unwrap_or([u16::MAX, 0]);
        let mut batch = vec![];
        for spawn in spawns {
            let d = spawn.straight_document(&doc)?;
            let motion = moving::movement(&d, spawn.position.map(|x| x as i32), right)?;
            batch.push((
                Packet {
                    index: index.try_into()?,
                    identity: [u16::MAX, 0],
                    owner,
                    secondary: owner,
                    motion,
                    parameter: 0,
                    data: vec![],
                },
                d,
            ));
        }
        self.install(r, m, world, batch, false)
    }

    /// 944CEE..94500B 全批验证完再分配编号，任意一项不合格时不留下半批碰撞体。
    pub(in crate::jobs::fighter) fn receive_blood(
        &self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        world: &mut ObjectWorld,
        packets: Vec<Packet>,
    ) -> Result<bool> {
        let Some(s) = GetSkill(&r.skills, SKILL).filter(|s| s.level > 0) else {
            return Ok(false);
        };
        let Some(owner) = r.network_identity else {
            return Ok(false);
        };
        let doc = self.template(s);
        if IsMyControlObject(r)
            || packets.is_empty()
            || packets.len() > doc.max_count.max(0) as usize
            || !world
                .permits_creation(Some(Key::Character(owner)), self.definition.index)
        {
            return Ok(false);
        }
        let center = point(r);
        let mut batch = vec![];
        for packet in packets {
            if packet.owner != owner
                || packet.secondary != owner
                || packet.index as u32 != self.definition.index
                || packet.parameter != 0
                || !packet.data.is_empty()
            {
                return Ok(false);
            }
            for i in 0..3 {
                let delta = i64::from(packet.motion.position[i]) - i64::from(center[i]);
                let span = doc.area[i];
                let max = (span - span / 2) * crate::particle::SCALE[i] / 100;
                if delta.abs() > i64::from(max) {
                    return Ok(false);
                }
            }
            let Some(d) = accepts_straight(&doc, &packet.motion)? else {
                return Ok(false);
            };
            batch.push((packet, d));
        }
        self.install(r, m, world, batch, true)?;
        Ok(true)
    }

    /// 65260D 修改第三帧的实例时长。65266D..65283F 按真实写入偏移取列，L5 不参与该物件的向量。
    fn install(
        &self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        world: &mut ObjectWorld,
        batch: Vec<(Packet, ParticleDocument)>,
        peer: bool,
    ) -> Result<()> {
        let s = GetSkill(&r.skills, SKILL).context("missing PoisonMasteryBlood skill")?;
        let delay = GetIntData(s, 3, Some(m));
        let [probability, level, duration, damage] =
            [1, 2, 3, 4].map(|i| GetLevelData(s, i, s.level, Some(m)));
        let definition = &self.definition;
        let mut group = None;
        for (packet, doc) in batch {
            world.skill_motion(
                definition.clone(),
                Arc::new(doc),
                packet,
                r.resources.now_ms,
                peer,
            )?;
            let obj = world
                .instances
                .last_mut()
                .context("missing PoisonMasteryBlood")?;
            if obj.particle_creation.is_some() {
                obj.particle_batch = Some(*group.get_or_insert(obj.id));
            }
            let a = obj
                .animation
                .as_mut()
                .context("missing PoisonMasteryBlood animation")?;
            crate::global::animation::SetFrameDelayTime(Arc::make_mut(&mut a.clip)
                .frames
                .get_mut(2)
                .context("missing PoisonMasteryBlood frame")?, delay);
            let atk = obj
                .attack
                .as_mut()
                .context("missing PoisonMasteryBlood ATK")?;
            crate::global::attack::SetChangeStatusIntoAttackInfoWithEtc(
                atk,
                0,
                AttackActiveStatus {
                    status: ActiveStatus::Poison as i32,
                    probability: probability as f32,
                    level: truncate_i32(f64::from(level) * f64::from(0.1f32)),
                    duration,
                    parameters: vec![damage],
                },
            );
        }
        Ok(())
    }
}
