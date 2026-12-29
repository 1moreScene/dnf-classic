//! 两个真实战斗表回放原 PTL、普通 13、光属性定点 15 和后继 13。
use super::*;
use crate::character::{StateRequest, state::CharacterState};
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket, HIT, HitPacket,
    PassiveObjectPacket, StationaryObjectPacket, passive_network,
};

/// 同一发向下射击，控制端生成轨迹，另一席只接收轨迹和指定目标的接触。
fn shooter(a: &Archive, point: [i32; 3], local: bool) -> Result<PlayerCharacter> {
    elemental_shooter(a, point, local, 30, 2, 0)
}

/// 同一动作的冰冻弹和银弹按各自的 SKL 读施放时间及出手时间。
fn elemental_shooter(a: &Archive, point: [i32; 3], local: bool, id: u8, job: u8, growth: u8) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, job, point.map(|v| v as f32), 0, 0, 60, growth)?;
    p.runtime.network_identity = Some([0x111, 11]);
    p.runtime.controlling = local;
    p.objects.install_scene([0x111, 11], !local, Arc::from([]));
    p.install_skills(a, &[[id, 1]])?;
    if (job, growth, id) == (5, 1, 2) {
        // 只改本轮两席的测试实例，强制触发 2 的冻结，第三列的单位是千分比。
        let rows = &mut p.runtime.skills.skills.get_mut(&2).unwrap().data.level_info;
        rows[1][0] = 53;
        rows[2][0] = 1000;
        rows[4][0] = 1349;
    }
    p.update(0, &Default::default(), None)?;
    p.runtime.damage.clock = || 0;
    let skill = &p.runtime.skills.skills[&i32::from(id)];
    let cast = skill.casting_time(&mut p.skill_environment);
    let release = skill.static_data(0, Some(&mut p.skill_environment));
    for (state, arguments) in [
        (
            CharacterState::Casting,
            vec![0, 0, i32::from(id), cast, release, 1, 4, 4, 1000, 1000],
        ),
        (CharacterState::Casting, vec![1]),
        (CharacterState::Standing, vec![]),
        (CharacterState::NormalAttack, vec![0, 1]),
        (CharacterState::NormalAttack, vec![0, 1]),
    ] {
        p.receive_state(&StateRequest {
            state,
            arguments,
            priority: 1,
            sent: true,
        })?;
    }
    Ok(p)
}

/// 验证首个命中消耗与贯穿销毁不影响后继结算，控制端和副本都不遗留临时物件。
#[test]
fn gunner_ammo_room_contact() -> Result<()> {
    room_contact(30, 42006, 2, 0)
}

/// 冰冻弹沿同一临时物件链执行，普通伤害和附加伤害各有一个 13，观察者不写受体 HP。
#[test]
fn gunner_spitfire_room_contact() -> Result<()> {
    room_contact(2, 42003, 2, 4)
}

/// 女漫游偷学 2 的普通命中与冰冻弹追加伤害，独立核对两端子物件的身份和回收。
#[test]
fn at_ranger_ice_room_contact() -> Result<()> {
    room_contact(2, 42003, 5, 1)
}

/// 以有位移差的两个真实战斗表验证 15、13、15、13、17 的控制权和顺序。
fn room_contact(loaded: u8, expected: u16, job: u8, growth: u8) -> Result<()> {
    let (pvf, maps) = antberr_archive();
    let (room, mut host, group) = placement_with_maps(pvf, maps, 3, 0, 1)?;
    let mut guest = Battle::load(pvf, maps, &room, false, 0)?;
    host.install_control(11, Some(group.clone()), 0);
    guest.install_control(22, Some(group), 0);
    for b in [&mut host, &mut guest] {
        let m = &mut b.monsters[0];
        m.next_think = 10000;
        m.hp = 100000;
        m.set_master(Some(11), 0);
    }
    let [x, y, _] = host.monsters[0].position();
    // 另一席在收到父弹 13 时受体已经前进，子弹 15 的 Y 仍取控制席的原位置。
    guest.monsters[0].position[1] += 7.;
    let mut p = elemental_shooter(pvf, [x - 130, y, 0], true, loaded, job, growth)?;
    let mut mirror = elemental_shooter(pvf, [x - 130, y, 0], false, loaded, job, growth)?;
    let mut observer =
        PlayerCharacter::load_job(pvf, 2, [(x - 200) as f32, y as f32, 0.], 0, 0, 60, 0)?;
    observer.runtime.network_identity = Some([0x111, 22]);
    let mut sequence = vec![];
    let mut child = None;
    for now in (1..=1201).step_by(10) {
        p.update(now, &Default::default(), Some(&room.collision))?;
        p.apply_local_notifications()?;
        let mut out = Vec::new();
        p.objects.publish_creations(0, &mut out)?;
        for msg in out.drain(..).filter(|m| m.opcode == CREATE_PASSIVE_OBJECT) {
            mirror.receive_passive(PassiveObjectPacket::decode_body(&msg.body)?)?;
            sequence.push(1);
        }
        // 只固定本次回放的命中率，保留两份物件从原 ATK 安装的全部属性。
        p.runtime.attributes.stuck_on_attack = -1000.;
        p.objects
            .advance_on_map(now, p.runtime.position(), true, Some(&room.collision))?;
        host.update(&mut p, &room.collision, now, &[&observer])?;
        host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        p.objects.publish_removals(&mut out)?;
        for msg in out {
            match msg.opcode {
                HIT => {
                    let hit = HitPacket::decode_body(&msg.body)?;
                    sequence.push(if Some(hit.attacker) == child { 4 } else { 2 });
                    if Some(hit.attacker) == child {
                        let mut wrong = hit.clone();
                        wrong.contact_remaining[0] += 7;
                        assert!(!guest.receive_hit(&mut mirror, wrong)?);
                    }
                    assert!(guest.receive_hit(&mut mirror, hit)?);
                }
                CREATE_PASSIVE_OBJECT => {
                    let packet = StationaryObjectPacket::<21>::decode_body(&msg.body)?;
                    assert_eq!(packet.index, expected);
                    assert_eq!(packet.owner,p.runtime.network_identity);
                    assert_eq!(packet.identity[0],passive_network(0));
                    assert_ne!(
                        i32::from(packet.position[1]),
                        guest.monsters[0].position()[1] + 1
                    );
                    assert_eq!(
                        mirror
                            .objects
                            .receive_bullet_contact(&packet, passive_network(0), now)?,
                        Some(true)
                    );
                    child = Some(packet.identity);
                    sequence.push(3);
                }
                DESTROY_OBJECT => {
                    let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
                    if Some(id) == child {
                        sequence.push(5);
                    }
                    mirror.objects.receive_destroy(id)?;
                }
                _ => {}
            }
        }
        if sequence.contains(&5) {
            break;
        }
    }
    assert_eq!(sequence, [1, 2, 3, 4, 5]);
    if (job, growth, loaded) == (5, 1, 2) {
        use crate::character::active_status::{ActiveStatus, ActiveStatusSource};
        use dnf_protocol::peer::ActiveStatusPacket;
        // 对照 dungeon/combat.rs 的怪物异常发送队列。错席不能装入冰层，观察席不再抽样。
        assert_eq!(host.monsters[0].status_kinds(), [ActiveStatus::Freeze]);
        assert!(guest.monsters[0].status_kinds().is_empty());
        let states = host.monsters[0].statuses.as_mut().unwrap();
        assert_eq!(states.outgoing.len(), 1);
        let wire = states.outgoing.pop().unwrap().message()?;
        let packet = ActiveStatusPacket::decode_body(&wire.body)?;
        assert_eq!(packet.status, ActiveStatus::Freeze as u8);
        assert_eq!(packet.parent, p.runtime.network_identity);
        let mut source = ActiveStatusSource::character(&mirror.runtime)?;
        source.parent = source.identity;
        source.identity = packet.source;
        assert!(!guest.receive_monster_status(pvf, 22, &packet, source, 1201)?);
        assert!(guest.receive_monster_status(pvf, 11, &packet, source, 1201)?);
        assert_eq!(guest.monsters[0].status_kinds(), [ActiveStatus::Freeze]);
        assert!(guest.monsters[0].statuses.as_ref().unwrap().outgoing.is_empty());
    }
    let reports = host.monsters[0].take_damage_reports();
    assert_eq!(reports.len(), 2);
    assert_eq!(Some(reports[1].attacker), child);
    assert!(reports.iter().all(|v| v.damage > 0 && v.applied > 0));
    assert!(guest.monsters[0].take_damage_reports().is_empty());
    assert!(host.monsters[0].hp < 100000);
    assert_eq!(guest.monsters[0].hp, 100000);
    for a in [&mut p, &mut mirror] {
        a.objects.advance(2000, a.runtime.position(), true)?;
        assert!(
            !a.objects
                .instances
                .iter()
                .any(|o| o.definition.index == u32::from(expected))
        );
    }
    Ok(())
}

/// 推进到第一枚 PTL 发射，观察席仅凭 15 安装弹道。
fn published_shot(p: &mut PlayerCharacter, mirror: &mut PlayerCharacter) -> Result<[u16; 2]> {
    let mut wire = vec![];
    for now in (1..=501).step_by(10) {
        p.update(now, &Default::default(), None)?;
        p.apply_local_notifications()?;
        p.objects.publish_creations(0, &mut wire)?;
        if !wire.is_empty() {
            break;
        }
    }
    let shot = PassiveObjectPacket::decode_body(&wire[0].body)?;
    let id = shot.identity;
    mirror.receive_passive(shot)?;
    Ok(id)
}

/// 6BEA6E 查找 IRDCollisionObject。银弹命中耐久物件也要创建光属性定点物件，且只允许一次。
#[test]
fn gunner_ammo_durable_contact() -> Result<()> {
    use crate::passive_object::ObjectDefinition;
    use dnf_protocol::peer::MAP_OBJECT_NETWORK;
    let (pvf, _, mut battle, party) = fixture()?;
    battle.install_control(11, Some(party), 0);
    let mut p = shooter(&pvf, [180, 300, 0], true)?;
    let mut mirror = shooter(&pvf, [180, 300, 0], false)?;
    let hit = HitPacket {
        attacker: published_shot(&mut p, &mut mirror)?,
        target: [MAP_OBJECT_NETWORK, 9],
        contact_x_bits: 300f32.to_bits(),
        contact_remaining: [300, 60, 12, 8, 10],
        stuck: false,
        random_seed: 9,
    };
    let mut def = ObjectDefinition::load(&pvf, 5000)?;
    def.document.hp_max = Some(100000);
    def.document.hp_destroy = false;
    def.document.piercing_tolerance = Some(100);
    def.document.allow_friend_hit = true;
    let def = Arc::new(def);
    let mut map = ObjectWorld::default();
    let mut other = ObjectWorld::default();
    for (player, world) in [(&mut p, &mut map), (&mut mirror, &mut other)] {
        world.create_stationary(
            def.clone(),
            [300, 300, 0],
            true,
            0,
            0,
            (MAP_OBJECT_NETWORK, Some(9)),
        )?;
        let mut wrong = hit.clone();
        wrong.stuck = true;
        assert!(!battle.receive_map_hit(player, world, &wrong)?);
        assert!(battle.receive_map_hit(player, world, &hit)?);
    }
    let hp = other.instances[0].hp.unwrap();
    assert!(hp < 100000);
    assert!(mirror.objects.take_messages().is_empty());
    let children = p.objects.take_messages();
    assert_eq!(
        children.iter().map(|m| m.opcode).collect::<Vec<_>>(),
        [CREATE_PASSIVE_OBJECT, HIT]
    );
    let child = StationaryObjectPacket::<21>::decode_body(&children[0].body)?;
    let light = HitPacket::decode_body(&children[1].body)?;
    assert_eq!(child.index, 42006);
    assert_eq!((light.attacker, light.target), (child.identity, hit.target));
    assert!(!light.stuck);
    assert_eq!(
        mirror
            .objects
            .receive_bullet_contact(&child, passive_network(0), 500)?,
        Some(true)
    );
    let mut wrong = light.clone();
    wrong.contact_remaining[2] += 1;
    assert!(!battle.receive_map_hit(&mut mirror, &mut other, &wrong)?);
    assert!(battle.receive_map_hit(&mut mirror, &mut other, &light)?);
    assert!(!battle.receive_map_hit(&mut mirror, &mut other, &light)?);
    assert!(other.instances[0].hp.unwrap() < hp);
    assert_eq!(other.instances[0].hp, map.instances[0].hp);
    let mut removals = vec![];
    p.objects.publish_removals(&mut removals)?;
    assert_eq!(removals.len(), 2);
    for msg in removals {
        mirror
            .objects
            .receive_destroy(DestroyObjectPacket::decode_body(&msg.body)?.0)?;
    }
    for player in [&mut p, &mut mirror] {
        player
            .objects
            .advance(500, player.runtime.position(), true)?;
        assert!(player.objects.instances.is_empty());
    }
    Ok(())
}

/// 决斗场由念气罩拥有者先发父 13，子 15、13 由枪手席签发。受体控制席独自扣减耐久。
#[test]
fn gunner_ammo_duel_guard() -> Result<()> {
    let (pvf, _, battle, _) = fixture()?;
    let mut p = shooter(&pvf, [300, 230, 0], true)?;
    let mut mirror = shooter(&pvf, [300, 230, 0], false)?;
    for actor in [&mut p, &mut mirror] {
        actor.runtime.pvp_group = Some(1);
    }
    let id = published_shot(&mut p, &mut mirror)?;
    let guard = |remote: bool| -> Result<PlayerCharacter> {
        let mut owner = PlayerCharacter::load_job(&pvf, 1, [400., 230., 0.], 0, 0, 60, 1)?;
        owner.runtime.network_identity = Some([0x111, 22]);
        owner.runtime.pvp_group = Some(2);
        owner.runtime.controlling = !remote;
        owner.runtime.physics.locally_controlled = !remote;
        owner.objects.install_scene([0x111, 22], remote, [].into());
        owner.install_skills(&pvf, &[[42, 1]])?;
        for arguments in [vec![0, 0, 42, 700, 700, 2, 4, 4], vec![1]] {
            owner.receive_state(&StateRequest {
                state: CharacterState::Casting,
                arguments,
                priority: 1,
                sent: false,
            })?;
        }
        Ok(owner)
    };
    let mut owner = guard(false)?;
    let mut observer = guard(true)?;
    let mut wire = vec![];
    owner.objects.publish_creations(1, &mut wire)?;
    let packet = StationaryObjectPacket::<0>::decode_body(&wire[0].body)?;
    assert!(observer.receive_fighter_stationary(packet, 1)?);
    for t in (0..=800).step_by(10) {
        for actor in [&mut owner, &mut observer] {
            actor.objects.advance(t, [400, 230, 0], true)?;
        }
    }
    let mut hits = vec![];
    battle.attack_duel_guards(&mut mirror, &mut owner, &mut hits)?;
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].attacker, id);
    let hp = owner.objects.instances[0].hp.unwrap();
    assert!(hp < 700);
    assert!(mirror.objects.take_messages().is_empty());
    assert!(battle.receive_duel_guard_hit(&mut p, &mut observer, &hits[0])?);
    let children = p.objects.take_messages();
    assert_eq!(children.len(), 2);
    let child = StationaryObjectPacket::<21>::decode_body(&children[0].body)?;
    let light = HitPacket::decode_body(&children[1].body)?;
    assert_eq!(
        mirror
            .objects
            .receive_bullet_contact(&child, passive_network(0), 800)?,
        Some(true)
    );
    assert!(
        mirror
            .objects
            .instances
            .iter()
            .any(|o| o.matches_temporary_contact(&light))
    );
    assert!(battle.receive_map_hit(&mut mirror, &mut owner.objects, &light)?);
    assert!(
        !mirror
            .objects
            .instances
            .iter()
            .any(|o| o.matches_temporary_contact(&light))
    );
    assert!(owner.objects.instances[0].hp.unwrap() < hp);
    assert_eq!(observer.objects.instances[0].hp, Some(700));
    Ok(())
}
