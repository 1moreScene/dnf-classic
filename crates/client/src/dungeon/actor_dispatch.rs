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
enum Actor {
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
    fn dispatch_actors(&self) -> impl Iterator<Item = Actor> {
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
    fn dispatch_source(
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
mod tests {
    use super::*;
    use dnf_game::character::{
        StateRequest, casting::Casting, movement::MovementDirection, state::CharacterState,
    };
    use dnf_protocol::peer::{
        CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket, HIT, HP_DAMAGE, ObjectMessage,
        SET_STATE, SetStatePacket,
    };

    /// 固定原两次 13h 的命中时机。创建、动作切换和子物件编号仍由实际的 05、15、17 建立。
    fn cast(source: &mut PlayerCharacter, remote: &mut PlayerCharacter, now: i32) -> Result<()> {
        for caster in [source, remote] {
            caster.runtime.resources.now_ms = now;
            caster.runtime.resources.facing = MovementDirection::Right;
            for (axis, x) in caster.runtime.physics.axes.iter_mut().zip([180., 60., 0.]) {
                axis.position = x;
                axis.velocity = 0.;
            }
            let skill = &caster.runtime.skills.skills[&98];
            let args = Casting::arguments(
                98,
                skill.casting_time(&mut caster.skill_environment),
                skill.static_data(0, Some(&mut caster.skill_environment)),
                1,
            );
            for arguments in [args.to_vec(), vec![1]] {
                caster.receive_state(&StateRequest {
                    state: CharacterState::Casting,
                    arguments,
                    priority: 1,
                    sent: true,
                })?;
            }
        }
        Ok(())
    }

    /// 两端只交换技能自身的真实创建和状态消息，命中框出现后再走对应角色回调。
    fn advance(source: &mut PlayerCharacter, remote: &mut PlayerCharacter, now: i32) -> Result<()> {
        for p in [&mut *source, &mut *remote] {
            p.runtime.resources.now_ms = now;
            p.objects.advance(now, [0; 3], true)?;
        }
        let mut out = Vec::new();
        source.objects.publish_creations(1, &mut out)?;
        source.objects.publish_removals(&mut out)?;
        for msg in out {
            match msg.opcode {
                CREATE_PASSIVE_OBJECT => assert!(remote.receive_emp_storm(&msg.body, 1, now)?),
                SET_STATE => remote
                    .objects
                    .receive_object_state(&SetStatePacket::decode_body(&msg.body)?, now)?,
                DESTROY_OBJECT => remote
                    .objects
                    .receive_destroy(DestroyObjectPacket::decode_body(&msg.body)?.0)?,
                _ => continue,
            }
        }
        Ok(())
    }

    /// 两份独立的队伍地图或决斗场。第 1 席是施放者，第 0 席控制受体。
    fn replay(duel: bool) -> Result<()> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
        let mut assets = Assets::open(&root)?;
        let maps = MapCatalog::load(&assets.pvf)?;
        let start = 41000;
        let mut room = |id| -> Result<(DungeonScene, ActiveCharacter)> {
            let (mut room, mut local) = if duel {
                use dnf_protocol::pvp::{EMPTY, OPEN};
                let mut roster = [(EMPTY, OPEN); 8];
                roster[0] = (9, 2);
                roster[1] = (10, 1);
                let (mut room, mut local, _) = pvp::team_render::setup_players(
                    &mut assets,
                    roster,
                    &maps,
                    50025,
                    id,
                    Some((10, 5, 0x14, vec![[57, 5], [98, 1], [99, 1]])),
                )?;
                room.pvp.as_mut().unwrap().update_clock(
                    start,
                    &room.combat.finale,
                    &mut Default::default(),
                    &mut local.player,
                )?;
                (room, local)
            } else {
                let (mut room, mut local) = equipment::tests::party_room(&mut assets, id, 0)?;
                room.combat.battle.monsters.clear();
                assets.mount("dungeon-noirpera-apc-resources.json")?;
                room.fixture_apc(&mut assets, &maps, 1301, 0)?;
                let a = &mut room.combat.battle.apcs[0];
                assert_eq!(a.master, Some(9));
                a.team = 100;
                let caster = if id == 10 {
                    &mut local.player
                } else {
                    &mut room.others[0].active.player
                };
                *caster = PlayerCharacter::load_job(&assets.pvf, 5, [180., 60., 0.], 0, 0, 60, 4)?;
                caster.install_skills(&assets.pvf, &[[57, 5], [98, 1], [99, 1]])?;
                caster.runtime.controlling = id == 10;
                caster.runtime.physics.locally_controlled = id == 10;
                caster.runtime.network_identity = Some([0x111, 10]);
                caster
                    .objects
                    .install_scene([0x111, 10], id != 10, [].into());
                (room, local)
            };
            let victim = if !duel {
                &mut room.combat.battle.apcs[0].player
            } else if id == 9 {
                &mut local.player
            } else {
                &mut room.others[0].active.player
            };
            victim.runtime.attributes.set_base("[hp max]", 1000000)?;
            victim.runtime.assign_hp(1000000, true);
            victim.runtime.set_pvp_standing_protection(false);
            victim.runtime.damage.clock = || 0;
            victim.update(start, &Default::default(), None)?;
            room.outgoing.clear();
            Ok((room, local))
        };
        let (mut caster, mut source) = room(10)?;
        let (mut host, mut local) = room(9)?;
        cast(&mut source.player, &mut host.others[0].active.player, start)?;
        let victim = if duel { Actor::Local } else { Actor::Apc(0) };
        let target = host
            .dispatch_actor(&local, victim)
            .runtime
            .network_identity
            .unwrap();
        if !duel {
            host.begin_application_dispatch();
        }
        let mut next = None;
        for now in (start..=start + 5000).step_by(20) {
            local.player.runtime.resources.now_ms = now;
            caster.others[0].active.player.runtime.resources.now_ms = now;
            for room in [&mut host, &mut caster] {
                if !duel {
                    room.combat.battle.apcs[0].player.runtime.resources.now_ms = now;
                }
            }
            advance(&mut source.player, &mut host.others[0].active.player, now)?;
            if next.is_some_and(|t| now < t) {
                continue;
            }
            let kind = if next.is_none() { 22278 } else { 22280 };
            let Some(o) = source
                .player
                .objects
                .instances
                .iter()
                .find(|o| o.definition.index == kind && !o.attack_boxes().is_empty())
            else {
                continue;
            };
            let packet = HitPacket {
                attacker: o.local_identity(),
                target,
                contact_x_bits: 480f32.to_bits(),
                contact_remaining: [60, 20, 1, 1, 1],
                stuck: false,
                random_seed: 128,
            };
            if next.is_none() {
                next = Some(now + i32::from(o.emp_lightning().unwrap().2));
            }
            if duel {
                let i = host.others[0]
                    .active
                    .player
                    .objects
                    .instances
                    .iter()
                    .position(|o| o.local_identity() == packet.attacker)
                    .unwrap();
                assert!(host.receive_pvp_direct(&mut local, 0, i, &packet, &assets.pvf)?);
                assert!(caster.receive(
                    9,
                    ObjectMessage::Hit(packet.clone()).message()?,
                    &mut source,
                    &assets.pvf
                )?);
            } else {
                assert!(caster.exchange_actor_area(
                    &mut source,
                    Actor::Local,
                    Actor::Apc(0),
                    &packet,
                    now
                )?);
                let bolt = host.others[0]
                    .active
                    .player
                    .objects
                    .instances
                    .iter_mut()
                    .find(|o| o.triggered_contact())
                    .unwrap();
                let id = bolt.local_identity();
                bolt.attack.as_mut().unwrap().stuck = -1000.;
                assert!(host.receive(
                    10,
                    ObjectMessage::Hit(packet.clone()).message()?,
                    &mut local,
                    &assets.pvf
                )?);
                host.dispatch_local(&mut local, &assets.pvf)?;
                let mut wire = Vec::new();
                host.submit_frame(&mut local, &mut wire)?;
                let order = wire
                    .iter()
                    .filter(|m| matches!(m.opcode, HIT | HP_DAMAGE))
                    .map(|m| m.opcode)
                    .collect::<Vec<_>>();
                if kind == 22278 {
                    assert_eq!(order, [HP_DAMAGE]);
                } else {
                    assert_eq!(order, [HP_DAMAGE, HIT, HP_DAMAGE]);
                }
                for msg in wire {
                    if msg.opcode == HIT {
                        let hit = HitPacket::decode_body(&msg.body)?;
                        assert_eq!((hit.attacker, hit.target, hit.stuck), (id, target, false));
                        assert_eq!(
                            host.receive_actor_area(&mut local, 10, &hit, now)?,
                            Some(false)
                        );
                        assert!(caster.receive(9, msg.clone(), &mut source, &assets.pvf)?);
                        assert!(!caster.receive(9, msg, &mut source, &assets.pvf)?);
                    } else if msg.opcode == HP_DAMAGE {
                        assert!(caster.receive(9, msg, &mut source, &assets.pvf)?);
                    }
                }
                assert!(host.take_actor_reports(&mut local, target).is_empty());
                assert_eq!(caster.combat.battle.apcs[0].killer, Some(10));
                assert_eq!(
                    caster.combat.battle.apcs[0].player.runtime.hp.value,
                    host.combat.battle.apcs[0].player.runtime.hp.value
                );
                if kind == 22278 {
                    continue;
                }
                return Ok(());
            }
            let requests = local
                .player
                .runtime
                .resources
                .statuses
                .take_direct_requests();
            assert_eq!(host.take_actor_reports(&mut local, target).len(), 1);
            if kind == 22278 {
                assert!(requests.is_empty());
                continue;
            }
            let [request] = requests.as_slice() else {
                panic!("expected one direct request, got {}", requests.len())
            };
            assert_eq!(request.cause(), Some(&packet));
            let hp = local.player.runtime.hp.value;
            let bolt = host.others[0]
                .active
                .player
                .objects
                .instances
                .iter_mut()
                .find(|o| request.matches(o))
                .unwrap();
            bolt.attack.as_mut().unwrap().stuck = -1000.;
            let id = bolt.local_identity();
            let hit = host
                .prepare_actor_direct(&mut local, request)?
                .context("target seat did not dispatch")?;
            assert_eq!((hit.attacker, hit.target, hit.stuck), (id, target, false));
            assert_eq!(
                host.receive_actor_area(&mut local, 10, &hit, now)?,
                Some(false)
            );
            let mut wrong = hit.clone();
            wrong.attacker = packet.attacker;
            assert!(!host.receive_actor_direct(&mut local, request, &wrong, &assets.pvf)?);
            assert!(request.valid());
            host.outgoing.clear();
            assert!(host.receive_actor_direct(&mut local, request, &hit, &assets.pvf)?);
            assert!(!request.valid());
            assert!(!host.receive_actor_direct(&mut local, request, &hit, &assets.pvf)?);
            let after = local.player.runtime.hp.value;
            assert!(after < hp);
            let reports = host.take_actor_reports(&mut local, target);
            assert_eq!(reports.len(), 1);
            let (damage, pos) = reports[0];
            assert_eq!(pos, local.player.runtime.position());
            assert_eq!(
                (damage.attacker, damage.target, damage.hp),
                (id, target, after)
            );
            assert!(host.take_actor_reports(&mut local, target).is_empty());
            let wire = ObjectMessage::Hit(hit).message()?;
            assert!(caster.receive(9, wire.clone(), &mut source, &assets.pvf)?);
            assert!(!caster.receive(9, wire, &mut source, &assets.pvf)?);
            assert!(caster.receive(9, damage.message(), &mut source, &assets.pvf)?);
            assert_eq!(host.pvp.as_ref().unwrap().last_attacker, 10);
            assert_eq!(caster.others[0].active.player.runtime.hp.value, after);
            return Ok(());
        }
        anyhow::bail!("no qualifying follow-up contact")
    }

    /// 仅为同时持有两份完整场景的调试测试预留线程栈。
    fn run(duel: bool) -> Result<()> {
        std::thread::Builder::new()
            .stack_size(16 * 1024 * 1024)
            .spawn(move || replay(duel))?
            .join()
            .unwrap_or_else(|e| std::panic::resume_unwind(e))
    }

    /// 异席玩家施放、房主控制 APC，实际攻击对象与 13h 发送方分开。
    #[test]
    fn at_spitfire_emp_apc_dispatch() -> Result<()> {
        run(false)
    }

    /// 决斗场两端共享受体回调与远端重放，覆盖重复 13h 和冒用来源。
    #[test]
    fn at_spitfire_emp_duel_dispatch() -> Result<()> {
        run(true)
    }
}
