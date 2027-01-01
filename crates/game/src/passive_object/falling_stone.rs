//! 605FE0 的 CNFallingStone 和 606080 的 CNFallingStoneSpark。绊线、怪物 ACT 复用同一派生链。
use super::*;
use crate::global::object::GetZPos;
use dnf_protocol::peer::StationaryObjectPacket;

#[cfg(test)]
#[path = "falling_stone_test.rs"]
mod tests;

pub(super) struct Resources {
    glow: AttachedClip,
    particle: Arc<ParticleDocument>,
    spark: Arc<ObjectDefinition>,
}

impl Resources {
    /// 6CE770、6CE7CF 按原 OBJ 所在目录装配附层与运动；6CE468 创建定点火花。
    pub(super) fn load(pvf: &Archive, owner: &str) -> Result<Box<Self>> {
        Ok(Box::new(Self {
            glow: AttachedClip::load(pvf, owner, "Animation/FallingStoneGlow.ani", 0, 100)?,
            particle: load_motion(pvf, &relative(owner, "Particle/FallingStone.ptl")?)?,
            spark: Arc::new(ObjectDefinition::load(pvf, 30389)?),
        }))
    }
}

impl PassiveObject {
    /// 6CE710 自行装入运动块，因此 15h 仍是不带 PTL 的创建。6CE5F0 按层号安装两个独立附件。
    pub(super) fn start_falling_stone(&mut self) -> Result<()> {
        let now = self.motion.spawn.at;
        match &self.definition.class {
            factory::Class::CNFallingStone(r) => {
                self.vanish_on_collision = false;
                self.bounded = false;
                self.attached.push(r.glow.start(now, 0.)?);
                self.particle = Some(r.particle.clone());
            }
            factory::Class::CNFallingStoneSpark(layers, _) => {
                for layer in layers.iter() {
                    self.attached.push(layer.start(now, 0.)?);
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// 6CE3F0 先走 4AAE90。仍存活且 Z≤30 时才由控制端提交地面火花，15h 排在本体的 17h 前面。
    pub(super) fn falling_stone_impact(&mut self) -> Result<Option<Arc<ObjectDefinition>>> {
        let factory::Class::CNFallingStone(r) = &self.definition.class else {
            return Ok(None);
        };
        if !self.native_controls() || GetZPos(self) > 30 {
            return Ok(None);
        }
        let child = r.spark.clone();
        self.class_sound("BRICK_BREAK");
        self.destroy()?;
        self.outputs.push((
            self.id,
            self.position(),
            self.motion.right,
            Command::Shake([4, 500]),
        ));
        Ok(Some(child))
    }
}

impl ObjectWorld {
    /// 6CE439 的子物件沿用父对象的平面位置和朝向。观察席可以先跨过地面，也可以尚未到达高度门。
    pub(super) fn falling_stone_parent(&self, p: &StationaryObjectPacket<0>) -> Option<usize> {
        let parent = p.owner?;
        if p.index != 30389
            || p.parameter != 0
            || p.position[2] != 0
            || p.identity == parent
            || p.identity[0] != parent[0]
            || p.identity[1] == u16::MAX
        {
            return None;
        }
        self.instances.iter().position(|o| {
            o.remote
                && !o.dead
                && !o.class_emitted
                && o.peer_id == Some(parent)
                && matches!(o.definition.class, factory::Class::CNFallingStone(_))
                && p.direction == o.motion.right.into()
                && p.position.map(i32::from)[..2] == o.position()[..2]
        })
    }

    /// 944CEE 按发射席的标识登记真实子物件。安装成功后消费本次机会，普通 ACT 的 30389 仍按 33h 验收。
    pub(super) fn receive_stone_spark(
        &mut self,
        i: usize,
        p: &StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<()> {
        let source = &self.instances[i];
        let factory::Class::CNFallingStone(r) = &source.definition.class else {
            unreachable!()
        };
        self.stationary(
            ObjectSpawn {
                definition: r.spark.clone(),
                level: p.parameter,
                master: Some(source.candidate().key),
            },
            p.position.map(i32::from),
            p.direction.initial_right(),
            now,
            p.identity[0],
            Some(p.identity[1]),
        )?;
        self.instances[i].class_emitted = true;
        Ok(())
    }
}
