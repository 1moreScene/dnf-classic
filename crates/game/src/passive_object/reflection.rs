//! 7ACE90 → 93CD10 → 4FA610。反射的是命中实例的运动块，不重新从模板抽取初速度。
use super::*;
use dnf_protocol::peer::{ParticleMovement, PassiveObjectPacket};
type Packet = PassiveObjectPacket<ParticleMovement>;

pub(crate) struct ReflectedProjectile {
    definition: Arc<ObjectDefinition>,
    doc: Arc<ParticleDocument>,
    parameter: i32,
    movement: ParticleMovement,
    contact_x: i32,
    pub(crate) elapsed: i32,
}

impl PassiveObject {
    /// +1C0 通过后、+170 强制注销前保存 PTL 及 +2C 的有效运动时间。
    pub(crate) fn reflection(&self, now: i32) -> Result<ReflectedProjectile> {
        ensure!(self.is_projectile(), "reflection requires moving object");
        let doc = self.particle.clone().context("missing reflection PTL")?;
        let mut movement = moving::movement(
            &doc,
            self.motion.spawn.position.map(round_coordinate),
            self.motion.right,
        )?;
        movement.rotation = self.motion.spawn.rotation.map(|x| x as i16);
        Ok(ReflectedProjectile {
            definition: self.definition.clone(),
            doc,
            parameter: self.level,
            movement,
            contact_x: self.position()[0],
            elapsed: self.motion.elapsed_ms(now).max(0),
        })
    }
}

impl ReflectedProjectile {
    /// 接收端在重新构造 15 前先校验原 PTL 的寿命。
    pub(crate) fn life(&self) -> Option<i32> {
        self.doc.life
    }
    /// 93CD10 将初始 X 关于当前 X 对称，保留另外两轴、角度、速度及寿命，翻转 +58。
    pub(crate) fn packet(
        &self,
        owner: [u16; 2],
        identity: [u16; 2],
        elapsed: i32,
    ) -> Result<Packet> {
        let mut motion = self.movement.clone();
        // +A0 取接触时的实际坐标。观察端的模拟时刻与来包不同时才按发送端的年龄重算。
        let x = if self.elapsed == elapsed {
            self.contact_x
        } else {
            let mut state = moving::initial_motion(&motion, 0);
            state.step(&self.doc, elapsed)?;
            round_coordinate(state.position[0])
        };
        motion.position[0] = x.wrapping_mul(2).wrapping_sub(motion.position[0]);
        motion.right = !motion.right;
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
        let result = world.spawn_registered(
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
