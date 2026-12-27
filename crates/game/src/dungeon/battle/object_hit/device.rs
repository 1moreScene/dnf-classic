//! 51D8C0 在受体控制端遍历机关和地图物件。不同登记表只决定查找位置，不改变攻击归属。
use super::*;
use dnf_protocol::peer::{MAP_OBJECT_NETWORK, passive_network};

/// 51EF52 登记 MAP 攻击体、席位表中的机关子对象及怪物创建的场地攻击。
pub(super) fn is_device(o: &PassiveObject) -> bool {
    o.peer_id.is_some_and(|id| id[0] == MAP_OBJECT_NETWORK)
        || o.map_source_level.is_some()
        || o.device_attack()
        || o.erases_objects()
        || o.monster_field_attack()
}

/// 51F058 只登记有当前受击框的物件。局部草丛另走 61C278。
fn target_active(o: &PassiveObject) -> bool {
    !o.dead
        && o.locally_controlled()
        && !o.local_grass()
        && o.map_target()
        && !o.damage_boxes().is_empty()
}

/// 51EF52 过滤没有当前攻击框的对象，避免为待机植物创建本帧的碰撞列表。
fn attacking(o: &PassiveObject) -> bool {
    !o.dead
        && o.attack_enabled
        // 629270、632950 的 +2C(11h) 不接受被动对象，重叠的整排地刺也不必再两两判交。
        && o.field_timer().is_none()
        && o.peer_id.is_some()
        && o.attack.is_some()
        && !o.attack_box_slice().is_empty()
        && is_device(o)
}

/// MAP 行由房主控制。动态植物与 05、15 一样按登记席位校验，创建怪物的控制者可以另行交接。
fn controls_target(o: &PassiveObject, host: bool, network: u16) -> bool {
    match o.peer_id {
        Some([MAP_OBJECT_NETWORK, _]) => host,
        Some([net, _]) => net == network && o.plant_device(),
        None => false,
    }
}

impl Battle {
    /// 51D914、4A9980 由受体控制端判交，提供随机源的角色死亡不会中断已登记的机关。
    pub fn attack_map_devices<'a>(
        &'a mut self,
        player: &'a mut PlayerCharacter,
        others: impl Iterator<Item = &'a mut ObjectWorld>,
        world: &mut ObjectWorld,
        packets: &mut Vec<HitPacket>,
    ) -> Result<()> {
        let host = self.is_host();
        let Some(seat) = self
            .roster
            .members
            .iter()
            .position(|id| *id == Some(self.local_actor()))
        else {
            return Ok(());
        };
        let net = passive_network(seat as u8);
        let target = |o: &PassiveObject| controls_target(o, host, net) && target_active(o);
        if (!host || world.instances.is_empty())
            && !self
                .monsters
                .iter()
                .any(|m| m.objects.instances.iter().any(target))
        {
            return Ok(());
        }
        let mut sources = std::iter::once(&mut player.objects)
            .chain(others)
            .flat_map(|w| &mut w.instances)
            .filter(|o| attacking(o))
            .peekable();
        if sources.peek().is_none()
            && !world.instances.iter().any(attacking)
            && !self
                .monsters
                .iter()
                .any(|m| m.objects.instances.iter().any(attacking))
        {
            return Ok(());
        }
        // 只持有本次遍历的引用，回调产生的后继要等下一次场景登记。一个对象可以同时进入两张表。
        let mut objects = Vec::new();
        let mut targets = Vec::new();
        let mut attackers = Vec::new();
        for object in world
            .instances
            .iter_mut()
            .chain(
                self.monsters
                    .iter_mut()
                    .flat_map(|m| &mut m.objects.instances),
            )
            .chain(sources)
        {
            let i = objects.len();
            let damage = target(object);
            let attack = attacking(object);
            if damage {
                targets.push(i);
            }
            if attack {
                attackers.push(i);
            }
            if damage || attack {
                objects.push(object);
            }
        }
        if targets.is_empty() {
            return Ok(());
        }
        let start = packets.len();
        let mut histories = CollisionHitHistories::from_owners(BTreeMap::from([(1, 1), (2, 2)]))?;
        for i in attackers {
            for &j in &targets {
                if i == j {
                    continue;
                }
                let [source, target] = objects.get_disjoint_mut([i, j])?;
                if !target_active(target) {
                    continue;
                }
                Pair {
                    origin: Origin::Device(source, &mut player.runtime),
                    target,
                    rules: &self.rules,
                    seed: 0,
                    stop: false,
                }
                .strike(&mut histories, packets)?;
                if !attacking(source) {
                    break;
                }
            }
        }
        if packets.len() != start {
            world.collect_outputs();
        }
        Ok(())
    }

    /// 944433 以登记的两个标识回放 13。接触框由控制端提交，不因观察端动画快慢再次判交。
    /// 找不到机关来源时留给原角色攻击入口；已识别的机关禁止回退到角色路径。
    pub fn receive_map_device_hit<'a>(
        &'a mut self,
        sender: u16,
        player: &'a mut PlayerCharacter,
        others: impl Iterator<Item = &'a mut ObjectWorld>,
        world: &'a mut ObjectWorld,
        p: &HitPacket,
    ) -> Result<Option<bool>> {
        let Some(seat) = self
            .roster
            .members
            .iter()
            .position(|id| *id == Some(sender))
        else {
            return Ok(Some(false));
        };
        let net = passive_network(seat as u8);
        let map = p.target[0] == MAP_OBJECT_NETWORK;
        if !map && p.target[0] != net {
            return Ok(None);
        }
        let host = sender == self.host_actor();
        if map && !host {
            return Ok(None);
        }
        if p.attacker == p.target {
            return Ok(Some(false));
        }
        let mut source = None;
        let mut target = None;
        for o in std::iter::once(world)
            .chain(std::iter::once(&mut player.objects))
            .chain(others)
            .chain(self.monsters.iter_mut().map(|m| &mut m.objects))
            .flat_map(|w| &mut w.instances)
        {
            if o.peer_id == Some(p.attacker) && is_device(o) {
                source = Some(o);
            } else if o.peer_id == Some(p.target) && controls_target(o, host, net) {
                target = Some(o);
            }
            if source.is_some() && target.is_some() {
                break;
            }
        }
        let (Some(source), Some(target)) = (source, target) else {
            return Ok(None);
        };
        if target.locally_controlled() || sender == self.roster.local {
            return Ok(Some(false));
        }
        let accepted = Pair {
            origin: Origin::Device(source, &mut player.runtime),
            target,
            rules: &self.rules,
            seed: 0,
            stop: false,
        }
        .accept(p)?;
        Ok(Some(accepted))
    }
}
