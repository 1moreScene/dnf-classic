//! 5F3E80 → CNDropBomb。降落、尾焰、销毁和爆炸沿用同一物件实例。
use super::*;

pub(super) struct Resources {
    pub(super) tail: Option<Arc<crate::particle_scene::GraphicSource>>,
    destroyed: String,
    explosion: Option<Arc<ObjectDefinition>>,
    pub(super) motion: [i32; 2],
    shake: [i32; 2],
}

impl Resources {
    /// 6634E0 拼接 OBJ 所在目录，缺少 DBF774 指定的 PTL 时不借用其他目录的同名文件。
    pub(super) fn load(
        pvf: &Archive,
        owner: &str,
        index: u32,
        doc: &PassiveObjectDocument,
    ) -> Result<Box<Self>> {
        let tail = relative(owner, "Particle/DropBombTail.ptl")?;
        let &[speed, acceleration, amplitude, duration, ..] = doc.int_data.as_slice() else {
            anyhow::bail!("missing CNDropBomb parameters")
        };
        Ok(Box::new(Self {
            tail: pvf
                .find(&tail)
                .ok()
                .map(|_| crate::global::particle::CreateParticleCreater(pvf, &tail))
                .transpose()?,
            destroyed: relative(
                owner,
                doc.string_data.first().context("missing bomb particles")?,
            )?,
            explosion: match index {
                8172 => Some(Arc::new(ObjectDefinition::load(pvf, 8175)?)),
                30423 => Some(Arc::new(ObjectDefinition::load(pvf, 30424)?)),
                _ => None,
            },
            motion: [speed, acceleration],
            shake: [amplitude, duration],
        }))
    }
}

impl PassiveObject {
    /// 663239…6632E4 经 +2B4 取怪物创建者，传回原方向、当前位置和零等级。
    fn bomb_explosion(&self) -> Option<sunken::Creation> {
        let factory::Class::CNDropBomb(r) = &self.definition.class else {
            return None;
        };
        let [x, y, z] = self.position();
        Some(sunken::Creation {
            source: self.attack_root(),
            definition: r.explosion.clone()?,
            position: [x, y, z + 20],
            right: self.motion.right,
            level: 0,
        })
    }

    /// 66322A 仅控制席创建爆炸。6632EC…6633BF 两端均播放消失粒子和震屏。
    pub(super) fn remove_drop_bomb(&mut self) {
        let factory::Class::CNDropBomb(r) = &self.definition.class else {
            return;
        };
        if (!self.remote || self.peer_id.is_none())
            && let Some(child) = self.bomb_explosion()
        {
            self.native_children.push(child);
        }
        let pos = self.position();
        let right = self.motion.right;
        self.outputs.push((
            self.id,
            pos,
            right,
            Command::Particle(r.destroyed.clone(), [0, 0, 40]),
        ));
        self.outputs
            .push((self.id, pos, right, Command::Shake(r.shake)));
    }
}

impl ObjectWorld {
    /// 4FA3A0 的 15 在原 OBJ 的 17 之前。仅登记本席已看到且尚未爆炸的投弹。
    pub(crate) fn expect_drop_bomb_child(
        &mut self,
        p: &dnf_protocol::peer::StationaryObjectPacket<0>,
    ) {
        if p.identity[1] == u16::MAX {
            return;
        }
        for o in &mut self.instances {
            if !o.remote || o.dead || o.drop_bomb_child_received {
                continue;
            }
            if let Some(net) = o.peer_id.map(|id| id[0])
                && let Some(explosion) = o.bomb_explosion()
            {
                let child = lifecycle::RemovalChild::native(explosion, net);
                if child.accepts(p) {
                    self.expected_removals.push(child);
                    o.drop_bomb_child_received = true;
                    break;
                }
            }
        }
    }
}
