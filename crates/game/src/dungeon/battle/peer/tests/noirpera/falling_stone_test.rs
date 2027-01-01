//! 诺伊佩拉第三房的融合僵尸。选用原攻击槽，其后仅推进正常战斗帧。
use super::*;

/// 固定受体职业、等级、坐标和闪避率，保留原职业的站立 ANI 与真实受击框。
fn stone_receiver(pvf: &Archive, room: &Room, now: i32) -> Result<PlayerCharacter> {
    let mut p = actor(pvf, 11, [400, 300, 0])?;
    p.update(now, &Default::default(), Some(&room.collision))?;
    prepare_receiver(&mut p)?;
    p.runtime
        .attributes
        .set_base("[stuck resistance]", -100000)?;
    Ok(p)
}

/// 直接选择 56409 的原攻击槽二，预警、发射、命中与收尾都交给通常的战斗更新。
fn start_falling_attack(
    pvf: &Archive,
    maps: &MapCatalog,
    online: bool,
) -> Result<(Room, Battle, PlayerCharacter)> {
    let (room, mut battle, group) = placement_with_maps(pvf, maps, 7103, 1, 58)?;
    let info = MapMonster {
        monster_index: 56409,
        ..battle.monsters[0].info.clone()
    };
    let data = Arc::new(Template::load(
        pvf,
        &Doc::paths(pvf)?,
        &info,
        &maps.monster_tables,
        &maps.monster_resources,
        Origin::Map(room.monster_difficulty, 0),
    )?);
    battle.monsters = vec![Monster::spawn(data, info, [700, 300, 0], true, 0)?];
    battle.install_control(11, online.then_some(group), 0);
    let mut p = stone_receiver(pvf, &room, 0)?;
    let c = super::super::candidate_test::character(11, 0, p.runtime.position());
    p.objects.install_scene([0x111, 11], false, Arc::from([c]));
    let m = &mut battle.monsters[0];
    m.set_master(Some(11), 0);
    m.control.target = Some(c.key);
    m.switch(State::Attack(m.data.attack_slot(2).unwrap()), 0)?;
    Ok((room, battle, p))
}

/// 56409 的 attack2.act 经 48012 投下 8854，命中后原 ACT 连发五个预警。
/// 分两轮核对真实受击和无人接触时的五个派生火花，避免贯穿销毁掩盖落地检查。
#[test]
fn noirpera_falling_stone_attack() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    for stay in [true, false] {
        let (room, mut battle, mut p) = start_falling_attack(pvf, maps, false)?;
        let mut seen = BTreeMap::new();
        let mut first_hit = false;
        let mut contact = false;
        let target = crate::global::network::GetObjectId([0x111, 11]);
        let mut scene = crate::particle_scene::ParticleScene::default();
        for now in (0..=6000).step_by(10) {
            p.runtime.resources.now_ms = now;
            let before = p.runtime.hp.value;
            battle.monsters[0].next_attack = i32::MAX;
            battle.update(&mut p, &room.collision, now, &[])?;
            battle.resolve_monster_summons(pvf, &room.collision, &mut p, &mut scene, now)?;
            let m = &mut battle.monsters[0];
            p.particles.advance_monster_particles(
                pvf,
                &mut m.objects,
                &mut m.object_particles,
                now,
            )?;
            for o in &m.objects.instances {
                if !matches!(o.definition.index, 48012 | 8854 | 8856 | 30389) {
                    continue;
                }
                let index = o.definition.index;
                seen.entry(o.id).or_insert((index, now, o.position()));
                if index == 8856 {
                    assert!(o.particle.is_some() && o.inherited_attack.is_some());
                    assert!(!o.device_attack());
                    if o.history.objects.contains(&target) && p.runtime.hp.value < before {
                        contact = true;
                    }
                }
                if index == 30389 {
                    assert!(o.inherited_attack.is_some() && !o.device_attack());
                }
                if index == 8854 && o.history.objects.contains(&target) && !first_hit {
                    first_hit = true;
                    assert!(p.runtime.hp.value < before);
                    // 8854 还有五秒眩晕。隔离第二轮时只换受体，保留同一角色的物件表、编号与场景。
                    if stay {
                        let mut receiver = stone_receiver(pvf, &room, now)?;
                        std::mem::swap(&mut p.objects, &mut receiver.objects);
                        std::mem::swap(&mut p.particles, &mut receiver.particles);
                        p = receiver;
                    } else {
                        p.runtime.hit_enabled = false;
                    }
                }
            }
            battle.finish_solo_frame()?;
        }
        let count = |index| seen.values().filter(|v| v.0 == index).count();
        assert_eq!(
            (count(8854), count(48012), count(8856)),
            (1, 6, 5),
            "{seen:?}"
        );
        assert!(first_hit, "{seen:?}");
        assert_eq!(contact, stay, "{seen:?}");
        if !stay {
            assert!(count(30389) >= 5, "{seen:?}");
        }
        assert!(
            battle.monsters[0]
                .objects
                .instances
                .iter()
                .all(|o| !seen.contains_key(&o.id))
        );
    }
    Ok(())
}

/// 受体席发来的 13h 仅交付攻击者回调。STUCK 同样分派事件九，五个预警都在原物件的 17h 前。
#[test]
fn noirpera_falling_stone_report() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    for stuck in [true, false] {
        let (room, mut battle, mut p) = start_falling_attack(pvf, maps, true)?;
        let mut scene = crate::particle_scene::ParticleScene::default();
        let mut victim = actor(pvf, 22, p.runtime.position())?;
        victim.runtime.controlling = false;
        p.runtime.hit_enabled = false;
        let mut found = false;
        for now in (0..=2400).step_by(10) {
            p.runtime.resources.now_ms = now;
            battle.update(&mut p, &room.collision, now, &[&victim])?;
            battle.resolve_monster_summons(pvf, &room.collision, &mut p, &mut scene, now)?;
            battle.collect_peer([0x111, 11], [0; 2], now, &mut vec![])?;
            let Some(o) = battle.monsters[0]
                .objects
                .instances
                .iter()
                .find(|o| o.definition.index == 8854 && !o.dead && o.position()[2] <= 80)
            else {
                continue;
            };
            let source = o.peer_id.unwrap();
            let hit = crate::global::network::SendHitObjectPacket(
                &mut victim,
                source,
                [0x111, 22],
                CollisionBox {
                    origin: o.position().map(|v| v as f32),
                    size: [1.; 3],
                },
                stuck,
            );
            let before = victim.runtime.hp.value;
            let mut bad = hit.clone();
            bad.contact_remaining[3] = -1;
            for (sender, packet, expected) in [
                (11, &hit, false),
                (22, &bad, false),
                (22, &hit, true),
                (22, &hit, false),
            ] {
                assert_eq!(
                    battle.receive_native_contact(
                        sender,
                        packet,
                        &mut victim,
                        &room.collision,
                        now
                    )?,
                    Some(expected)
                );
            }
            assert_eq!(victim.runtime.hp.value, before);
            battle.resolve_monster_summons(pvf, &room.collision, &mut p, &mut scene, now)?;
            let mut out = vec![];
            battle.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
            let mut trace = vec![];
            for msg in transfer(0, out)? {
                match msg.opcode {
                    DO_BEHAVIOR if BehaviorPacket::decode_body(&msg.body)?.source == source => {
                        trace.push(DO_BEHAVIOR)
                    }
                    CREATE_PASSIVE_OBJECT
                        if PassiveObjectHeader::decode(&msg.body)?.owner == Some(source) =>
                    {
                        assert_eq!(PassiveObjectHeader::decode(&msg.body)?.index, 48012);
                        trace.push(CREATE_PASSIVE_OBJECT);
                    }
                    DESTROY_OBJECT if DestroyObjectPacket::decode_body(&msg.body)?.0 == source => {
                        trace.push(DESTROY_OBJECT)
                    }
                    HIT => panic!("不应向受体重发 13h"),
                    _ => {}
                }
            }
            let mut expected = vec![DO_BEHAVIOR];
            expected.extend([CREATE_PASSIVE_OBJECT; 5]);
            expected.push(DESTROY_OBJECT);
            assert_eq!(trace, expected);
            found = true;
            break;
        }
        assert!(found);
    }
    Ok(())
}
