//! 受击者控制席提交的 13h。角色、决斗场和 APC 用同一个受体身份，攻击归属仍取实际物件。
use dnf_game::global::attack::AddHitObject;
use dnf_game::global::object::IsMyControlObject;
use super::*;
use dnf_game::{
    combat::{direct::DirectRequest, hit_dispatch::quantize_hit_contact, hit_history::HitHistory},
    dungeon::battle::Battle,
    jobs::player::PlayerCharacter,
    passive_object::PassiveObject,
};
use dnf_protocol::peer::{HitPacket, HpDamagePacket};

/// 只在单次分派内使用下标。发包和回送之间可能换房、换主和销毁对象，必须重新解析。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Actor {
    Local,
    Peer(usize),
    Apc(usize),
}

/// 4FAF50 的受体回调由接收入口核销一次。场地的周期攻击另用普通命中历史。
pub(super) fn accept_area_hit(
    o: &mut PassiveObject,
    target: &PlayerCharacter,
    p: &HitPacket,
) -> bool {
    let t = &target.runtime;
    if o.dead
        || !o.attack_enabled
        || o.attack.is_none()
        || o.excludes_target(p.target)
        || p.stuck && !o.area_contact_flags(p.target)[1]
        || o.area_contact_for(p.target, t.position(), t.height, true)
            .is_none()
    {
        return false;
    }
    o.triggered_contact()
        || o.with_collision_history_mut(|h| AddHitObject(h, HitHistory::party_target(p.target)))
}

impl DungeonScene {
    /// 角色和 APC 都有角色组合身份，不能直接用发包者编号代替受体或施放者。
    pub(super) fn dispatch_actors(&self) -> impl Iterator<Item = Actor> + use<> {
        std::iter::once(Actor::Local)
            .chain((0..self.others.len()).map(Actor::Peer))
            .chain((0..self.combat.battle.apcs.len()).map(Actor::Apc))
    }

    /// 取实际角色的状态、物件和控制性。
    fn dispatch_actor<'a>(
        &'a self,
        local: &'a ActiveCharacter,
        which: Actor,
    ) -> &'a PlayerCharacter {
        match which {
            Actor::Local => &local.player,
            Actor::Peer(i) => &self.others[i].active.player,
            Actor::Apc(i) => &self.combat.battle.apcs[i].player,
        }
    }

    /// 本机派发按实际实例引用查找，收到网络包后按该房间内已创建的组合身份查找。
    pub(super) fn dispatch_source(
        &self,
        local: &ActiveCharacter,
        matches: impl Fn(&PassiveObject) -> bool,
    ) -> Option<(Actor, usize)> {
        self.dispatch_actors().find_map(|actor| {
            self.dispatch_actor(local, actor)
                .objects
                .instances
                .iter()
                .position(&matches)
                .map(|index| (actor, index))
        })
    }

    /// 直击以原先选中的受体为准。换主后旧控制席不能继续交付请求。
    fn dispatch_target(
        &self,
        local: &ActiveCharacter,
        target: [u16; 2],
        sender: u16,
    ) -> Option<Actor> {
        let actor = self
            .dispatch_actors()
            .find(|&a| self.dispatch_actor(local, a).runtime.network_identity == Some(target))?;
        let t = &self.dispatch_actor(local, actor).runtime;
        if t.hp.dead || IsMyControlObject(t) != (sender == local.actor_id) {
            return None;
        }
        let master = match actor {
            Actor::Local => local.actor_id,
            Actor::Peer(i) => self.others[i].active.actor_id,
            Actor::Apc(i) => self.combat.battle.apcs[i]
                .master
                .or_else(|| self.others.is_empty().then_some(local.actor_id))?,
        };
        (master == sender).then_some(actor)
    }

    /// 用与普通攻击相同的队伍和在场资格。控制同一只 APC 不代表和它同队。
    fn dispatch_enemies(&self, local: &ActiveCharacter, source: Actor, target: Actor) -> bool {
        let apcs = &self.combat.battle.apcs;
        for actor in [source, target] {
            if let Actor::Apc(i) = actor
                && (apcs[i].acknowledged || apcs[i].unsummoning() || apcs[i].player.runtime.hp.dead)
            {
                return false;
            }
        }
        match (source, target) {
            (Actor::Apc(i), Actor::Apc(j)) => apcs[i].team != apcs[j].team,
            (Actor::Apc(i), other) | (other, Actor::Apc(i)) => {
                apc::enemies(&apcs[i], self.dispatch_actor(local, other))
            }
            (Actor::Peer(i), Actor::Local) => self.pvp.as_ref().is_some_and(|p| {
                let id = self.others[i].active.actor_id;
                p.live(id)
                    && p.hittable(local.actor_id, local.player.runtime.resources.now_ms)
                    && p.info.enemies(id, local.actor_id)
            }),
            _ => false,
        }
    }

    /// 回调来源必须仍为原对象。已经移除或复用相同网络号的另一个实例不能继承直击资格。
    fn direct_pair(
        &self,
        local: &ActiveCharacter,
        r: &DirectRequest,
    ) -> Option<(Actor, usize, Actor)> {
        let target = self.dispatch_target(local, r.target(), local.actor_id)?;
        let (source, index) = self.dispatch_source(local, |o| r.matches(o))?;
        let actor = self.dispatch_actor(local, source);
        let o = &actor.objects.instances[index];
        (!actor.runtime.hp.dead
            && (self.others.is_empty() || o.network_identity().is_some())
            && o.attack.is_some()
            && !o.excludes_target(r.target())
            && self.dispatch_enemies(local, source, target))
        .then_some((source, index, target))
    }

    /// 原 4FAF50 不重复做动画判交。受体的命中与 STUCK 时钟各自独立。
    pub(super) fn prepare_actor_direct(
        &mut self,
        local: &mut ActiveCharacter,
        request: &DirectRequest,
    ) -> Result<Option<HitPacket>> {
        let Some((source, index, target)) = self.direct_pair(local, request) else {
            return Ok(None);
        };
        let prepare =
            |s: &PlayerCharacter, t: &mut PlayerCharacter, last: Option<i32>, stuck: &mut i32| {
                crate::actor_hit::dispatch_object_hit(
                    Some(s),
                    t,
                    &s.objects.instances[index],
                    request.contact(),
                    last,
                    stuck,
                    request.flags(),
                )
            };
        let apcs = &mut self.combat.battle.apcs;
        match target {
            Actor::Local => {
                let s = match source {
                    Actor::Peer(i) => &self.others[i].active.player,
                    Actor::Apc(i) => &apcs[i].player,
                    _ => return Ok(None),
                };
                prepare(
                    s,
                    &mut local.player,
                    self.last_object_hit,
                    &mut self.last_object_stuck,
                )
            }
            Actor::Apc(i) => {
                let (s, t) = match source {
                    Actor::Local => (&local.player, &mut apcs[i]),
                    Actor::Peer(j) => (&self.others[j].active.player, &mut apcs[i]),
                    Actor::Apc(j) => {
                        let [s, t] = apcs.get_disjoint_mut([j, i])?;
                        (&s.player, t)
                    }
                };
                prepare(s, &mut t.player, t.last_hit, &mut t.last_stuck)
            }
            Actor::Peer(_) => Ok(None),
        }
    }

    /// 已验明受体控制席，沿用对应角色组合的六次回调、计分、APC 事件及击杀归属。
    fn exchange_actor_area(
        &mut self,
        local: &mut ActiveCharacter,
        source: Actor,
        target: Actor,
        packet: &HitPacket,
        now: i32,
    ) -> Result<bool> {
        let Battle {
            apcs,
            score,
            effects,
            target_hit,
            ..
        } = &mut self.combat.battle;
        let exchange = apc::Exchange::Target(packet);
        let hits = match (source, target) {
            (Actor::Local, Actor::Apc(i)) | (Actor::Apc(i), Actor::Local) => {
                let a = &mut apcs[i];
                let previous = a.player.runtime.hp.value;
                let hits = apc::exchange(
                    (source == Actor::Local).then_some(score),
                    a,
                    &mut local.player,
                    &local.rules,
                    &mut self.last_object_hit,
                    &mut self.last_object_stuck,
                    exchange,
                    now,
                    effects,
                )?;
                if source == Actor::Local && hits.iter().any(|p| !p.stuck) {
                    *target_hit = Some((a.identity(), previous));
                }
                hits
            }
            (Actor::Peer(i), Actor::Apc(j)) | (Actor::Apc(j), Actor::Peer(i)) => {
                let m = &mut self.others[i];
                apc::exchange(
                    None,
                    &mut apcs[j],
                    &mut m.active.player,
                    &local.rules,
                    &mut m.last_hit,
                    &mut m.last_stuck,
                    exchange,
                    now,
                    effects,
                )?
            }
            (Actor::Apc(i), Actor::Apc(j)) => {
                let [s, t] = apcs.get_disjoint_mut([i, j])?;
                apc::apc_contacts(s, t, &local.rules, exchange, now, effects)?
            }
            _ => return Ok(false),
        };
        Ok(!hits.is_empty())
    }

    /// 由 13h 回送执行实际受击，完成后外层按消息的原顺序提取 14h 与后继直击。
    pub(super) fn receive_actor_direct(
        &mut self,
        local: &mut ActiveCharacter,
        request: &DirectRequest,
        packet: &HitPacket,
        pvf: &dnf_pvf::Archive,
    ) -> Result<bool> {
        let Some((source, index, target)) = self.direct_pair(local, request) else {
            return Ok(false);
        };
        if !request.is_next()
            || packet.target != request.target()
            || self.dispatch_actor(local, source).objects.instances[index].local_identity()
                != packet.attacker
            || quantize_hit_contact(request.contact())
                != (packet.contact_x_bits, packet.contact_remaining)
        {
            return Ok(false);
        }
        let now = local.player.runtime.resources.now_ms;
        if let (Actor::Peer(i), Actor::Local) = (source, target) {
            self.receive_pvp_direct(local, i, index, packet, pvf)
        } else {
            self.exchange_actor_area(local, source, target, packet, now)
        }
    }

    /// 已收 13h 的角色与 APC 由当前受体控制者取出 14h。致死一击也要发包并保留飘字位置。
    pub(super) fn take_actor_reports(
        &mut self,
        local: &mut ActiveCharacter,
        target: [u16; 2],
    ) -> Vec<(HpDamagePacket, [i32; 3])> {
        let victim = if local.player.runtime.network_identity == Some(target) {
            &mut local.player.runtime
        } else if let Some(a) = self
            .combat
            .battle
            .apcs
            .iter_mut()
            .find(|a| a.identity() == target)
        {
            &mut a.player.runtime
        } else {
            return Vec::new();
        };
        if !IsMyControlObject(victim) {
            return Vec::new();
        }
        let pos = victim.position();
        victim.damage.reports.drain(..).map(|p| (p, pos)).collect()
    }

    /// 远端的受体控制者可能与施放者不同。普通角色对继续交给决斗场的 9446F9。
    pub(super) fn receive_actor_area(
        &mut self,
        local: &mut ActiveCharacter,
        sender: u16,
        p: &HitPacket,
        now: i32,
    ) -> Result<Option<bool>> {
        if p.target[0] != 0x111 || (self.combat.battle.apcs.is_empty() && self.pvp.is_none()) {
            return Ok(None);
        }
        let Some((source, index)) = self.dispatch_source(local, |o| {
            o.local_identity() == p.attacker && o.target_controls_contact(p.target)
        }) else {
            return Ok(None);
        };
        let owner = self.dispatch_actor(local, source);
        if owner.objects.instances[index].network_identity() != Some(p.attacker) {
            return Ok(Some(false));
        }
        let Some(target) = self.dispatch_target(local, p.target, sender) else {
            return Ok(Some(false));
        };
        if !matches!(source, Actor::Apc(_)) && !matches!(target, Actor::Apc(_)) {
            // 受体发包者由 9446F9 继续复核，攻击者冒发的直击不转入本体主动命中。
            return Ok(self.pvp.is_none().then_some(false));
        }
        if !self.others.iter().any(|m| m.active.actor_id == sender)
            || !f32::from_bits(p.contact_x_bits).is_finite()
            || p.contact_remaining[2..].iter().any(|&n| n < 0)
            || !self.dispatch_enemies(local, source, target)
        {
            return Ok(Some(false));
        }
        let apcs = &mut self.combat.battle.apcs;
        let (s, t) = match (source, target) {
            (Actor::Local, Actor::Apc(i)) => (&mut local.player, &apcs[i].player),
            (Actor::Peer(i), Actor::Apc(j)) => (&mut self.others[i].active.player, &apcs[j].player),
            (Actor::Apc(i), Actor::Peer(j)) => (&mut apcs[i].player, &self.others[j].active.player),
            (Actor::Apc(i), Actor::Apc(j)) => {
                let [s, t] = apcs.get_disjoint_mut([i, j])?;
                (&mut s.player, &t.player)
            }
            _ => return Ok(Some(false)),
        };
        if !accept_area_hit(&mut s.objects.instances[index], t, p) {
            return Ok(Some(false));
        }
        self.exchange_actor_area(local, source, target, p, now)
            .map(Some)
    }
}

#[cfg(test)]
#[path = "actor_dispatch_test.rs"]
mod tests;
