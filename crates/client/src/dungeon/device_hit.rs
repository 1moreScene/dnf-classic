//! 机关与其子物件由房主判交。目标控制端仍通过公共受击入口交付 HP 和状态。
use dnf_game::global::attack::AddHitObject;
use super::*;
use dnf_game::{
    combat::{character_hit::receive_status_hit, damage::DamageRules, hit_history::HitHistory},
    jobs::player::PlayerCharacter,
    passive_object::PassiveObject,
};
use dnf_protocol::peer::{HitPacket, MAP_OBJECT_NETWORK, ObjectMessage};

impl DungeonScene {
    /// 火焰主体与有独立身份的投射物复用 13，避免把房主自身从受击候选中排除。
    pub(super) fn attack_devices_objects(
        &mut self,
        player: &mut PlayerCharacter,
        objects: &mut [PassiveObject],
        rules: &DamageRules,
    ) -> Result<()> {
        let remote = !self.others.is_empty();
        let host=self.combat.battle.is_host();
        let traps = self
            .world
            .traps
            .iter_mut()
            .flat_map(|t| t.world.instances.iter_mut());
        for o in traps.chain(objects).filter(|o| {
            o.device_attack() && !o.target_controlled_field() && (host || o.controls_independent_attack())
        }) {
            let targets = std::iter::once((
                &mut *player,
                &mut self.last_object_hit,
                &mut self.last_object_stuck,
            ))
            .chain(
                self.others
                    .iter_mut()
                    .map(|m| (&mut m.active.player, &mut m.last_hit, &mut m.last_stuck)),
            );
            for (target, last_hit, last_stuck) in targets {
                let Some(id) = target.runtime.network_identity else {
                    continue;
                };
                let key = HitHistory::party_target(id);
                if o.history.objects.contains(&key)
                    || !o.attack.as_ref().is_some_and(|a| a.attack_enemy)
                {
                    continue;
                }
                let Some(contact) = o.character_contact(&target.runtime) else {
                    continue;
                };
                o.prepare_native_contact(target.runtime.hp.value, target.runtime.queue.object_flags);
                let Some(p) = crate::actor_hit::checked_object_hit(
                    None, target, o, contact, *last_hit, last_stuck,
                )?
                else {
                    continue;
                };
                AddHitObject(&mut o.history, key);
                let hit = receive_status_hit(&p, None, target, rules, o)?;
                if hit.received {
                    self.impacts.pending.extend(hit.effect);
                    *last_hit = Some(target.runtime.resources.now_ms);
                    if remote {
                        self.outgoing.push(ObjectMessage::Hit(p).message()?);
                        if let Some(report) = hit.report {
                            self.outgoing.push(report.message());
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// 先校验当前房主和实际对象身份，再由目标所在客户端结算。移出实例表以允许房主自己受击。
    pub(super) fn receive_device_hit(
        &mut self,
        local: &mut ActiveCharacter,
        index: usize,
        p: &HitPacket,
    ) -> Result<Option<bool>> {
        let map = p.attacker[0] == MAP_OBJECT_NETWORK;
        let instances = if map {
            let Some(traps) = self.world.traps.as_mut() else {
                return Ok(Some(false));
            };
            &mut traps.world.instances
        } else {
            &mut self.others[index].active.player.objects.instances
        };
        let Some(i) = instances
            .iter()
            .position(|o| o.local_identity() == p.attacker && o.device_attack())
        else {
            return Ok(None);
        };
        let hit_source = &mut instances[i];
        if !AddHitObject(&mut hit_source.history, HitHistory::party_target(p.target)) {
            return Ok(Some(false));
        }
        let mut objects = std::mem::take(instances);
        let result = std::iter::once(&mut local.player)
            .chain(self.others.iter_mut().map(|m| &mut m.active.player))
            .find(|t| t.runtime.network_identity == Some(p.target))
            .map(|t| receive_status_hit(p, None, t, &local.rules, &mut objects[i]));
        if map {
            self.world.traps.as_mut().unwrap().world.instances = objects;
        } else {
            self.others[index].active.player.objects.instances = objects;
        }
        let Some(hit) = result.transpose()? else {
            return Ok(Some(false));
        };
        self.impacts.pending.extend(hit.effect);
        if let Some(report) = hit.report {
            self.outgoing.push(report.message());
        }
        Ok(Some(hit.received))
    }
}
