//! CNAIMonster 的受击事件先于 7ACDE1。按原槽反射已命中的独立 PTL 物件。
use crate::global::attack::GetAttackType;
use super::*;
use crate::{
    action::Key,
    passive_object::{PassiveObject, reflection::ProjectileSnapshot},
};
use dnf_protocol::{
    nudp::PeerMessage,
    peer::{
        CREATE_PASSIVE_OBJECT, DestroyObjectPacket, ParticleMovement, PassiveObjectPacket,
        passive_network,
    },
};
use dnf_pvf::monster::additional::Field;
type Packet = PassiveObjectPacket<ParticleMovement>;

/// 906E64、511A04 分别收集攻击下标与概率，重复下标沿用首个匹配。
pub(super) fn load(mob: &Doc) -> Result<Vec<[i32; 2]>> {
    let mut rows = vec![];
    if mob.last("[reflection object]").is_some() {
        for item in mob.additional() {
            if let (row, Field::Pairs(pairs)) = item?
                && row.tag == "[reflection object]"
            {
                rows.extend(pairs);
            }
        }
    }
    Ok(rows)
}

pub(super) struct Pending {
    incoming: Option<[u16; 2]>,
    shot: ProjectileSnapshot,
    controller: bool,
    removed: bool,
    unowned: bool,
}
impl Pending {
    /// 944F0D、944F61 从原运动年龄恢复，派生对象、首帧和队伍均交给正常创建流程。
    fn install(&self, m: &mut Monster, packet: &Packet, elapsed: i32, now: i32) -> Result<()> {
        m.install_projectile_snapshot(&self.shot, packet, elapsed, now, !self.controller)?;
        Ok(())
    }
}

impl Monster {
    /// 944E75 为反射物和精灵复制的物件重新指定来源，保留对象等级和实际 PTL，不继承旧角色的攻击属性。
    pub(super) fn install_projectile_snapshot(
        &mut self,
        shot: &ProjectileSnapshot,
        packet: &Packet,
        elapsed: i32,
        now: i32,
        remote: bool,
    ) -> Result<&mut PassiveObject> {
        let attack = self.attack_values();
        let team = i32::from(self.team());
        let o = shot.install(
            &mut self.objects,
            Key::Monster(packet.owner),
            packet,
            elapsed,
            now,
            remote,
        )?;
        o.inherit_monster(&attack);
        o.team = Some(team);
        Ok(o)
    }
}

impl Monster {
    /// 50A581 的原生 +6E8 与 7ACE0E 的脚本反射共用 PTL 销毁及重建。
    pub(super) fn can_reflect_projectile(&self) -> bool {
        !self.data.reflection.is_empty() || self.starfish_reflects() || self.nugol_spinning()
    }

    /// 7ACE0E 先核对原槽和状态八。7ACE38 先抽概率再检查 +1C0，观察端按命中留存校验材料。
    pub(super) fn reflect_contact(
        &mut self,
        object: Option<&mut PassiveObject>,
        controller: bool,
        now: i32,
        mut random: impl FnMut() -> u32,
    ) -> Result<bool> {
        // 7EAEF0…7EAFAF 的两种旋转直接检查 +1C0，不抽概率。
        if !self.nugol_spinning() {
            let State::Attack(i) = self.state else {
                return Ok(false);
            };
            let probability = if self.starfish_actor() {
                // 82D330 只反射物理攻击。50A585 在抽取前先排除了非 PTL 来源。
                if !self.can_reflect_projectile()
                    || !object.as_ref().is_some_and(|o| {
                        o.is_projectile()
                            && o.attack.as_ref().is_some_and(|a| GetAttackType(a) == 0)
                    })
                {
                    return Ok(false);
                }
                30
            } else if let Some(&[_, p]) = self
                .data
                .reflection
                .iter()
                .find(|r| r[0] == self.data.skills[i].index as i32)
            {
                p
            } else {
                return Ok(false);
            };
            if controller && random() % 100 >= probability.max(0) as u32 || probability <= 0 {
                return Ok(false);
            }
        }
        let Some(o) = object.filter(|o| o.is_projectile()) else {
            return Ok(false);
        };
        let incoming = o.network_identity();
        if !controller && incoming.is_none() {
            return Ok(false);
        }
        let shot = o.projectile_snapshot(now)?;
        let entry = Pending {
            incoming,
            shot,
            controller,
            removed: false,
            // 4F8DF0 命中特殊队伍时 7ACEB6 清空第一归属。
            unowned: matches!(o.team, Some(200..=204)),
        };
        if let Some(id) = incoming {
            self.sync.reflections.retain(|p| p.incoming != Some(id));
        }
        if controller {
            o.destroy()?;
        } else {
            o.allow_interception(Some(self.identity()));
        }
        self.sync.reflections.push(entry);
        Ok(true)
    }

    /// 4A5DD0(1) 在 4FA610 之前注销旧身份；新对象号取实际控制席，保留首次命中时刻。
    pub(super) fn create_reflections(
        &mut self,
        player: &mut PlayerCharacter,
        seat: u8,
        now: i32,
        networked: bool,
        registry: &mut summon::Registry,
    ) -> Result<()> {
        if self.sync.reflections.is_empty() {
            return Ok(());
        }
        let pending = std::mem::take(&mut self.sync.reflections);
        for p in pending {
            if !p.controller {
                self.sync.reflections.push(p);
                continue;
            }
            if p.unowned {
                if networked && let Some(old) = p.incoming {
                    self.sync.reflected.push(DestroyObjectPacket(old).message());
                }
                continue;
            }
            let mut used = self
                .objects
                .instances
                .iter()
                .filter_map(|o| o.network_identity().map(|v| v[1]))
                .collect::<std::collections::BTreeSet<_>>();
            if let Some(id) = p.incoming {
                used.insert(id[1]);
            }
            let id = [passive_network(seat), summon::allocate(player, &used)?];
            let packet = p.shot.packet(self.identity(), id, p.shot.elapsed)?;
            p.install(self, &packet, p.shot.elapsed, now)?;
            player.objects.summon_ids.insert(id[1]);
            registry.shots.insert(id);
            if networked && let Some(old) = p.incoming {
                self.sync.reflected.push(DestroyObjectPacket(old).message());
                self.sync.reflected.push(PeerMessage {
                    kind: 2,
                    opcode: CREATE_PASSIVE_OBJECT,
                    body: packet.encode_particle_at(p.shot.elapsed)?,
                });
                self.objects.published.insert(id);
            }
        }
        Ok(())
    }
}

impl Battle {
    /// 强制 17 已通过物件实例的命中身份检查后，才允许一次对应的 15。空归属没有后续创建。
    pub fn confirm_interception(&mut self, incoming: [u16; 2], target: [u16; 2]) {
        if let Some(m) = self.monsters.iter_mut().find(|m| m.identity() == target) {
            m.sync.reflections.retain_mut(|p| {
                if !p.controller && !p.removed && p.incoming == Some(incoming) {
                    p.removed = true;
                    return !p.unowned;
                }
                true
            });
        }
    }

    /// 不开放任意怪物发射角色技能的权限，必须先收到对应命中。
    pub fn expects_reflection(&self, owner: [u16; 2]) -> bool {
        self.monsters
            .iter()
            .any(|m| m.identity() == owner && m.sync.reflections.iter().any(|p| p.removed))
    }
    /// 以本机看到的 PTL 和原参数重算 15h；每次命中只能承接一枚反射物。
    pub fn receive_reflection(&mut self, sender: u16, body: &[u8], now: i32) -> Result<bool> {
        let Some(seat) = self.roster.members.iter().position(|v| *v == Some(sender)) else {
            return Ok(false);
        };
        let (packet, elapsed) = Packet::decode_particle_at(body)?;
        if sender == self.roster.local
            || packet.identity[0] != passive_network(seat as u8)
            || packet.identity[1] == u16::MAX
            || self.has_object(packet.identity)
        {
            return Ok(false);
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            m.identity() == packet.owner && m.master() == Some(sender) && !m.acknowledged
        }) else {
            return Ok(false);
        };
        for (i, p) in m.sync.reflections.iter().enumerate() {
            if !p.removed
                || p.controller
                || p.incoming == Some(packet.identity)
                || p.shot.life().is_some_and(|n| n > 0 && elapsed > n)
            {
                continue;
            }
            if p.shot.packet(m.identity(), packet.identity, elapsed)? == packet {
                let p = m.sync.reflections.remove(i);
                p.install(m, &packet, elapsed, now)?;
                return Ok(true);
            }
        }
        Ok(false)
    }
}
