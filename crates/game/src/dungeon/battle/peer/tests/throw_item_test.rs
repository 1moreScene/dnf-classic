//! 物品投掷沿原 PTL 飞行。引燃只由动画真实判交产生，左右两向均核对 13h、15h、17h。
use super::*;
use crate::{
    ai_character::{Controller, Scripts},
    character::equipment::EquipmentRules,
    passive_object::ObjectDefinition,
};
use dnf_protocol::peer::{StationaryObjectPacket, passive_network};
use dnf_pvf::equipment::Catalog;

/// 固定施放点和朝向，攻击力、飞行路径及爆炸等级均从 STK 和 OBJ 读取。
#[test]
fn throw_item_oil_peer() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    let catalog = Catalog::load_runtime(pvf)?;
    for (i, (flask, bomb)) in [
        (6005, 6012),
        (6037, 6013),
        (6038, 6041),
        (6039, 6042),
        (6040, 6043),
    ]
    .into_iter()
    .enumerate()
    {
        let (_, mut host, group) = placement_with_maps(pvf, maps, 3, 0, 1)?;
        let (_, mut peer, _) = placement_with_maps(pvf, maps, 3, 0, 1)?;
        host.install_control(11, Some(group), 0);
        peer.install_control(22, Some(group), 0);
        let owner = [0x111, 11];
        let mut a = actor(pvf, 11, [500, 240, 0])?;
        let mut b = actor(pvf, 11, [500, 240, 0])?;
        let right = i % 2 == 0;
        for (player, remote) in [(&mut a, false), (&mut b, true)] {
            player.objects.install_scene(owner, remote, Arc::from([]));
            player.runtime.controlling = !remote;
            player.runtime.resources.facing = facing(right);
        }
        let mut oil = None;
        let mut explosion = None;
        let mut fires = vec![];
        let mut hits = 0;
        let mut removed = std::collections::BTreeSet::new();
        let mut land = None;
        let step = if i < 3 { 20 } else { 17 };
        let mut next = 0;
        for now in (0..=6500).step_by(20) {
            // 后两档让接收端以 17 毫秒独立推进。17h、15h 均可先于对端的下一次落地采样。
            while next < now {
                b.objects.advance(next, b.runtime.position(), true)?;
                next += step;
            }
            for (time, item) in [(0, flask), (1000, bomb)] {
                if now != time {
                    continue;
                }
                let stk = catalog.1.stackables[&item].projectile.as_deref().unwrap();
                a.use_throw(pvf, stk, 0, now, false)?;
                b.use_throw(pvf, stk, 0, now, true)?;
                let messages = a.objects.take_messages();
                let [create] = messages.as_slice() else {
                    anyhow::bail!("投掷创建 {messages:?}")
                };
                assert!(b.receive_throw(pvf, &create.body, 0, now)?);
                assert!(!b.receive_throw(pvf, &create.body, 0, now)?);
            }
            a.objects.advance(now, a.runtime.position(), true)?;
            if next == now {
                b.objects.advance(now, b.runtime.position(), true)?;
                next += step;
            }
            if let Some(o) = a
                .objects
                .instances
                .iter()
                .find(|o| o.is_kagel_bomb() && !o.attack_enabled)
            {
                assert!(o.animation_path().ends_with("/bombland.ani"));
                land.get_or_insert(now);
            }
            let mut messages = a.objects.take_messages();
            a.objects.publish_removals(&mut messages)?;
            for msg in messages {
                match msg.opcode {
                    DESTROY_OBJECT => {
                        let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
                        assert!(removed.insert(id), "重复 17h {id:?}，时间 {now}");
                        b.objects.receive_destroy(id)?;
                    }
                    CREATE_PASSIVE_OBJECT => {
                        let packet = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                        assert_eq!(packet.direction, right.into());
                        assert_eq!(packet.position[2], 0);
                        if packet.index == 50750 + i as u16 {
                            assert_eq!(packet.owner, Some(owner));
                            assert_eq!(removed.len(), 1);
                            assert!(oil.replace(packet.identity).is_none());
                        } else if packet.index == 50200 + i as u16 {
                            assert_eq!(packet.owner, Some(owner));
                            assert_eq!(removed.len(), 1);
                            assert_eq!(now - land.context("未落地")?, 1000);
                            assert!(explosion.replace(packet.identity).is_none());
                        } else {
                            assert_eq!(packet.owner, oil);
                            assert!(!removed.contains(&oil.unwrap()));
                            let values = [50, 418, 607, 825, 1072];
                            let levels = [5, 7, 9, 12, 14];
                            assert_eq!(
                                packet.parameter,
                                match packet.index {
                                    40002 => values[i],
                                    40003 | 40006 => levels[i],
                                    _ => anyhow::bail!("不符的油迹后继 {packet:?}"),
                                }
                            );
                            fires.push(packet.identity);
                        }
                        let mut wrong = packet.clone();
                        wrong.direction = (!right).into();
                        assert!(!b.objects.awaits_child(&wrong));
                        if packet.owner == Some(owner) {
                            let mut off_axis = packet.clone();
                            off_axis.position[1] += 1;
                            assert!(!b.objects.awaits_child(&off_axis));
                            assert!(
                                b.objects.awaits_child(&packet),
                                "投掷后继不匹配 {packet:?}，时刻 {now}"
                            );
                        } else {
                            assert!(!b.objects.receive_child(pvf, &wrong, now)?);
                        }
                        assert!(b.objects.receive_child(pvf, &packet, now)?, "{packet:?}");
                        assert!(!b.objects.receive_child(pvf, &packet, now)?);
                    }
                    _ => anyhow::bail!("意外的物件消息 {msg:?}"),
                }
            }
            assert!(b.objects.take_messages().is_empty());
            for p in [&mut a, &mut b] {
                p.objects
                    .install_scene(owner, !p.runtime.controlling, Arc::from([]));
                for o in p.objects.instances.iter().filter(|o| !o.dead) {
                    if o.is_explosive_oil() {
                        assert_eq!(o.getParent(), None);
                        assert_eq!(o.candidate().team, Some(201));
                        assert!(!o.damage_boxes().is_empty());
                        assert_eq!(o.definition.map_layer, dnf_pvf::town::Layer::Normal);
                        assert!(matches!(o.object_layers(), [layer] if layer.ground));
                        assert!(std::ptr::eq(
                            o.ground_overlay().unwrap(),
                            &o.object_layers()[0]
                        ));
                    } else if fires.contains(&o.local_identity()) {
                        assert_eq!(o.candidate().team, Some(201));
                        assert!(o.target_controlled_field() && o.device_attack());
                    }
                }
            }
            host.attack_explosive_oils(&mut a, &[], true)?;
            for hit in std::mem::take(&mut host.hits) {
                assert_eq!((Some(hit.attacker), Some(hit.target)), (explosion, oil));
                assert!(peer.receive_hit(&mut b, hit.clone())?);
                assert!(!peer.receive_hit(&mut b, hit)?);
                hits += 1;
            }
        }
        assert_eq!(hits, 1);
        assert!((2..=4).contains(&fires.len()));
        assert_eq!(removed.len(), fires.len() + 4);
        assert!(a.objects.instances.is_empty() && b.objects.instances.is_empty());
    }
    Ok(())
}

/// 实际 AIC 的第四、第三格依次出手。仅控制按键选择，保留 KEY、投掷准备、投掷精通和怪物表之外的对象更新。
#[test]
fn throw_item_kuran() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    let (room, mut battle, _) = placement_with_maps(pvf, maps, 3, 0, 1)?;
    let point = battle.monsters[0].position();
    battle.monsters.clear();
    let catalog = Catalog::load_runtime(pvf)?;
    let rules = EquipmentRules::load(pvf)?;
    let values = dnf_pvf::monster::ai::OperatingValues::load(pvf)?;
    let scripts = Arc::new(Scripts::load(
        pvf,
        &values,
        "aicharacter/swordman/15kuran/15kuran.aic",
        0,
    )?);
    let info = MapMonster {
        prefix: 0,
        list_index: 1,
        monster_unique_id: 30000,
        monster_index: 606,
        monster_level: scripts.character.profile.identity.level,
        monster_type: 5,
        is_box_monster: 0,
        box_index: 0,
    };
    let mut kuran = Apc::from_scripts(pvf, &catalog, &rules, scripts.clone(), info, point, 100, 0)?;
    kuran.ai = Controller::new(scripts, i32::MAX);
    kuran.player.runtime.resources.facing = MovementDirection::Left;
    battle.apcs.push(kuran);
    battle.install_control(11, None, 0);
    let mut hero = actor(pvf, 11, [point[0] - 100, point[1], 0])?;
    let mut ammunition = std::collections::BTreeMap::new();
    let mut lit = false;
    let mut fire = std::collections::BTreeSet::new();
    for now in (0..=5500).step_by(20) {
        let a = &mut battle.apcs[0];
        if now == 0 || now == 1200 {
            a.ai.select(if now == 0 { 11 } else { 10 }, now)
                .context("库兰的投掷键")?;
        }
        hero.runtime.resources.now_ms = now;
        battle.update(&mut hero, &room.collision, now, &[])?;
        battle.create_apc_objects(pvf, &room.collision, &mut hero, &[], now)?;
        for o in &battle.apcs[0].player.objects.instances {
            ammunition
                .entry(o.definition.index)
                .or_insert((now, o.position()));
            if o.is_explosive_oil() && o.oil_ignited() {
                lit = true;
            }
            if o.target_controlled_field() {
                fire.insert(o.local_identity());
            }
        }
    }
    for id in [50700, 50750, 50100, 50200] {
        assert!(ammunition.contains_key(&id), "{id}，{ammunition:?}");
    }
    assert!(lit && (2..=4).contains(&fire.len()), "{ammunition:?}");
    Ok(())
}

/// 两席分别持有爆弹与燃烧瓶。测试同坐标无属性、远处火属性、队友点火以及重复收发。
#[test]
fn throw_item_party_oil() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    let (_, mut host, group) = placement_with_maps(pvf, maps, 3, 0, 1)?;
    let (_, mut peer, _) = placement_with_maps(pvf, maps, 3, 0, 1)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let pos = [500, 240, 0];
    let mut source = actor(pvf, 11, pos)?;
    let mut copy = actor(pvf, 11, pos)?;
    let mut owner = actor(pvf, 22, pos)?;
    let mut target = actor(pvf, 22, pos)?;
    let net = passive_network(0);
    let oil = [passive_network(1), 1];
    for (p, remote) in [(&mut owner, false), (&mut target, true)] {
        p.objects.install_scene([0x111, 22], remote, Arc::from([]));
        p.objects.create_stationary(
            ObjectDefinition::load(pvf, 50750)?.into(),
            pos,
            true,
            0,
            0,
            (oil[0], Some(oil[1])),
        )?;
    }
    for (p, remote) in [(&mut source, false), (&mut copy, true)] {
        p.objects.install_scene([0x111, 11], remote, Arc::from([]));
        p.objects.create_stationary(
            ObjectDefinition::load(pvf, 50100)?.into(),
            pos,
            true,
            0,
            0,
            (net, Some(1)),
        )?;
        p.objects.create_stationary(
            ObjectDefinition::load(pvf, 50200)?.into(),
            [900, 240, 0],
            true,
            0,
            0,
            (net, Some(2)),
        )?;
    }
    host.attack_explosive_oils(&mut source, &[&target], true)?;
    assert!(host.hits.is_empty());
    for p in [&mut source, &mut copy] {
        p.objects.create_stationary(
            ObjectDefinition::load(pvf, 50200)?.into(),
            pos,
            true,
            0,
            0,
            (net, Some(3)),
        )?;
    }
    for _ in 0..2 {
        host.attack_explosive_oils(&mut source, &[&target], true)?;
    }
    let [hit] = host.hits.as_slice() else {
        anyhow::bail!("跨席点火次数不符 {:?}", host.hits)
    };
    assert_eq!((hit.attacker, hit.target), ([net, 3], oil));
    let mut bad = hit.clone();
    bad.attacker = [net, 1];
    assert_eq!(
        peer.receive_oil_hit(11, &bad, &mut copy, Some(&mut owner)),
        Some(false)
    );
    assert_eq!(
        peer.receive_oil_hit(22, hit, &mut copy, Some(&mut owner)),
        Some(false)
    );
    assert_eq!(
        peer.receive_oil_hit(11, hit, &mut copy, Some(&mut owner)),
        Some(true)
    );
    assert_eq!(
        peer.receive_oil_hit(11, hit, &mut copy, Some(&mut owner)),
        Some(false)
    );
    assert!(!target.objects.instances[0].oil_ignited());
    owner.objects.advance(20, pos, true)?;
    let messages = owner.objects.take_messages();
    assert_eq!(messages.last().unwrap().opcode, DESTROY_OBJECT);
    assert!((2..=4).contains(&(messages.len() - 1)));
    for m in &messages[..messages.len() - 1] {
        let p = StationaryObjectPacket::<0>::decode_body(&m.body)?;
        assert_eq!(p.owner, Some(oil));
        assert_eq!(p.identity[0], oil[0]);
        assert!(target.objects.receive_child(pvf, &p, 20)?);
    }
    Ok(())
}
