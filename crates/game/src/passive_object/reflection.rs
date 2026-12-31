//! 7ACE90 → 93CD10 → 4FA610。反射的是命中实例的运动块，不重新从模板抽取初速度。
use crate::global::object::GetXPos;
use super::*;
use dnf_protocol::peer::{ParticleMovement, PassiveObjectPacket};
type Packet = PassiveObjectPacket<ParticleMovement>;

#[derive(Clone)]
pub(crate) struct ProjectileSnapshot {
    definition: Arc<ObjectDefinition>,
    doc: Arc<ParticleDocument>,
    parameter: i32,
    movement: ParticleMovement,
    contact_x: i32,
    pub(crate) elapsed: i32,
}

impl PassiveObject {
    /// 824B00 先查 OBJ 编号，再按工厂类型识别 CNThunderBolt。没有运动的近处物件也参与选取。
    pub(crate) fn wisp_light_source(&self) -> bool {
        !self.dead
            && self.object_flags() & 0x21 == 0x21
            && (matches!(self.definition.index, 21002 | 22220 | 23010 | 24005)
                || matches!(self.definition.class, factory::Class::ThunderBolt(_)))
    }

    /// +1C0 通过后、+170 强制注销前保存 PTL 及 +2C 的有效运动时间。
    pub(crate) fn projectile_snapshot(&self, now: i32) -> Result<ProjectileSnapshot> {
        ensure!(self.is_projectile(), "reflection requires moving object");
        let doc = self.particle.clone().context("missing reflection PTL")?;
        let mut movement = moving::movement(
            &doc,
            self.motion.spawn.position.map(round_coordinate),
            self.motion.right,
        )?;
        movement.rotation = self.motion.spawn.rotation.map(|x| x as i16);
        Ok(ProjectileSnapshot {
            definition: self.definition.clone(),
            doc,
            parameter: self.level,
            movement,
            contact_x: GetXPos(self),
            elapsed: self.motion.elapsed_ms(now).max(0),
        })
    }
}

impl ProjectileSnapshot {
    /// 944F0D 的运动块已经过本地声明校验。新发射不继承原物件的已过时间或接触坐标。
    pub(crate) fn from_motion(
        definition: Arc<ObjectDefinition>,
        doc: Arc<ParticleDocument>,
        p: &Packet,
    ) -> Self {
        Self {
            definition,
            doc,
            parameter: p.parameter,
            movement: p.motion.clone(),
            contact_x: p.motion.position[0],
            elapsed: 0,
        }
    }

    /// 接收端在重新构造 15 前先校验原 PTL 的寿命。
    pub(crate) fn life(&self) -> Option<i32> {
        self.doc.life
    }
    /// 828209 从现有粒子导出，4FA99F 随后按实际发射者覆盖 XYZ 和方向，年龄从零起算。
    pub(crate) fn launch(
        &self,
        owner: [u16; 2],
        identity: [u16; 2],
        position: [i32; 3],
        right: bool,
    ) -> Result<Packet> {
        let mut motion = self.movement.clone();
        motion.position = position;
        motion.right = right;
        Ok(Packet {
            owner,
            identity,
            index: self.definition.index.try_into()?,
            parameter: self.parameter,
            secondary: [u16::MAX, 0],
            motion,
            data: vec![],
        })
    }

    /// 93CD10 将初始 X 关于当前 X 对称，保留另外两轴、角度、速度及寿命，翻转 +58。
    pub(crate) fn packet(
        &self,
        owner: [u16; 2],
        identity: [u16; 2],
        elapsed: i32,
    ) -> Result<Packet> {
        let mut packet =
            self.launch(owner, identity, self.movement.position, self.movement.right)?;
        let motion = &mut packet.motion;
        // +A0 取接触时的实际坐标。观察端的模拟时刻与来包不同时才按发送端的年龄重算。
        let x = if self.elapsed == elapsed {
            self.contact_x
        } else {
            let mut state = moving::initial_motion(motion, 0);
            state.step(&self.doc, elapsed)?;
            round_coordinate(state.position[0])
        };
        motion.position[0] = x.wrapping_mul(2).wrapping_sub(motion.position[0]);
        motion.right = !motion.right;
        Ok(packet)
    }

    /// 944F0D 使用新来源与新身份重新构造派生对象，944F61 恢复运动年龄。
    pub(crate) fn install<'a>(
        &self,
        world: &'a mut ObjectWorld,
        owner: Key,
        packet: &Packet,
        elapsed: i32,
        now: i32,
        remote: bool,
    ) -> Result<&'a mut PassiveObject> {
        let previous = std::mem::replace(&mut world.remote, remote);
        let result = crate::global::projectile::AddObject(world,
            ObjectSpawn {
                definition: self.definition.clone(),
                level: self.parameter,
                master: Some(owner),
            },
            Some(self.doc.clone()),
            moving::initial_motion(&packet.motion, now),
            false,
            Some((packet.identity[0], Some(packet.identity[1]))),
        );
        world.remote = previous;
        let uid = result?;
        let o = world
            .instances
            .iter_mut()
            .find(|o| o.id == uid)
            .context("missing reflected object")?;
        o.install_particle_motion(self.doc.clone(), &packet.motion, elapsed, now)?;
        Ok(o)
    }
}

impl ObjectWorld {
    /// 82823C 只覆盖发射点与朝向。相同 OBJ、创建等级和 PTL 在本房仅留一份，用于校验晚到的 15h。
    pub(super) fn register_light_motion(&mut self, source: &PassiveObject, now: i32) -> Result<()> {
        let shot = source.projectile_snapshot(now)?;
        if !self
            .light_motions
            .iter()
            .any(|old| old.matches_light(shot.definition.index, shot.parameter, &shot.movement))
        {
            self.light_motions.push(shot);
        }
        Ok(())
    }

    /// 不读取原光球的当前位置、方向、活动标志或当前年龄。按 944F0D 的包内全部轨迹字段复核。
    pub(crate) fn light_motion(&self, packet: &Packet) -> Option<ProjectileSnapshot> {
        self.light_motions
            .iter()
            .find(|s| s.matches_light(packet.index.into(), packet.parameter, &packet.motion))
            .cloned()
    }
}

impl ProjectileSnapshot {
    /// 4FA99F 写入的发射位置和方向由控制席提供，观察席可能已推进至下一帧。
    fn matches_light(&self, index: u32, level: i32, movement: &ParticleMovement) -> bool {
        self.definition.index == index
            && self.parameter == level
            && &ParticleMovement {
                position: movement.position,
                right: movement.right,
                ..self.movement.clone()
            } == movement
    }
}
