use super::*;
/// 两端独立建房，运动经真实编解码往返。拒收越权包，验证房主离队、死亡去重和开门。
#[test]
fn ai_map_peer() -> Result<()> {
    use dnf_protocol::{
        dungeon::{MapCreateInfo, StartMap},
        party::Party,
        peer::HpPacket,
    };
    let pvf = crate::test_archive()?;
    let maps = MapCatalog::load(&pvf)?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let (&map_index, entry) = maps
        .maps
        .iter()
        .find(|(_, e)| {
            e.map.dungeon.ai_characters.iter().any(|a| {
                a.monster_type.kind == "[boss]"
                    && a.team == "[monster]"
                    && maps.apc_levels.contains_key(&a.index)
            })
        })
        .unwrap();
    let (i, row) = entry
        .map
        .dungeon
        .ai_characters
        .iter()
        .enumerate()
        .find(|(_, a)| {
            a.monster_type.kind == "[boss]"
                && a.team == "[monster]"
                && maps.apc_levels.contains_key(&a.index)
        })
        .unwrap();
    let boss = MapMonster {
        prefix: 0,
        list_index: i.try_into()?,
        monster_unique_id: 10000,
        monster_index: row.index.try_into()?,
        monster_level: maps.apc_levels[&row.index],
        monster_type: 8,
        is_box_monster: 0,
        box_index: 0,
    };
    let room = Room {
        shadow_type: Default::default(),
        map_index,
        gates: vec![],
        start_area: None,
        collision: CNRDMap::load(&pvf, &entry.path, &entry.map)?,
        monster_difficulty: MonsterDifficulty::new(
            &dnf_pvf::town::dungeon::DungeonScript {
                basis_level: Some(1),
                ..Default::default()
            },
            0,
        )?,
        start: StartMap {
            position: [0; 2],
            map_random_seed: 0,
            dungeon_flags: 0,
            info: MapInfo::Create(MapCreateInfo {
                map_index,
                monsters: vec![boss],
                items: vec![],
                hell_enabled: 0,
            }),
        },
    };
    let party = Party {
        id: 1,
        title: 0,
        capacity: 4,
        members: [Some(11), Some(22), None, None],
        leader: 0,
    };
    let mut host = Battle::load_with_equipment(&pvf, &maps, &room, false, 0, Some(&catalog))?;
    let mut peer = Battle::load_with_equipment(&pvf, &maps, &room, false, 0, Some(&catalog))?;
    host.install_control(11, Some(party.clone()), 0);
    peer.install_control(22, Some(party), 0);
    let id = [0x111, 10000];
    assert!(
        !peer.open()
            && host.apcs[0].player.runtime.controlling
            && !peer.apcs[0].player.runtime.controlling
    );
    let mut out = vec![];
    host.collect_peer([0x111, 11], [0; 2], 0, &mut out)?;
    for message in out {
        if let Some(p) =
            ObjectMessage::decode(&message, [0; 2], [0x111, 11], |id| peer.motion(id))?
        {
            assert!(peer.receive_object(11, p, &room.collision)?);
        }
    }
    assert_eq!(peer.motion(id).unwrap().owner, [0x111, 11]);
    let hp = peer.apcs[0].player.runtime.hp.value;
    let packet = || {
        ObjectMessage::Hp(HpPacket {
            identity: id,
            requested: hp - 1,
            decrease: 1,
        })
    };
    assert!(!peer.receive_object(22, packet(), &room.collision)?);
    assert!(peer.receive_object(11, packet(), &room.collision)?);
    assert_eq!(peer.apcs[0].player.runtime.hp.value, hp - 1);
    // 在同一已登记席位验证两类 KEY 记录，报文参数必须由本地 AIC 再次确认。
    let values = dnf_pvf::monster::ai::OperatingValues::load(&pvf)?;
    let scripts = Arc::new(Scripts::load(
        &pvf,
        &values,
        "aicharacter/_weresist/magician/isilien/body.aic",
        0,
    )?);
    let mut local = PlayerCharacter::load_initial(&pvf, row.position.map(|v| v as f32), 0, 0)?;
    local.runtime.network_identity = Some([0x111, 11]);
    let mut other = PlayerCharacter::load_initial(&pvf, row.position.map(|v| v as f32), 0, 0)?;
    other.runtime.network_identity = Some([0x111, 22]);
    for a in [&mut peer.apcs[0], &mut host.apcs[0]] {
        a.ai = Controller::new(scripts.clone(), 0);
        a.player.objects.install_scene(
            id,
            !a.player.runtime.controlling,
            Arc::from([a.candidate()?]),
        );
    }
    host.apcs[0].ai.creations.extend(
        scripts
            .creations()
            .filter(|s| matches!(s.index, 8070 | 61342))
            .cloned(),
    );
    host.create_apc_objects(&pvf, &room.collision, &mut local, &[&other], 16)?;
    assert!(!host.apcs[0].player.objects.instances.is_empty() && !host.monsters.is_empty());
    let mut messages = vec![];
    host.collect_peer([0x111, 11], [0; 2], 16, &mut messages)?;
    use dnf_protocol::peer::{
        CREATE_PASSIVE_OBJECT, ParticleMovement, PassiveObjectPacket, SUMMON_MONSTER,
        SummonPacket,
    };
    for msg in messages {
        match msg.opcode {
            CREATE_PASSIVE_OBJECT => {
                let packet =
                    PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)?;
                assert!(!peer.receive_apc_object(&pvf, 22, 16, Some(&packet), None)?);
                assert!(peer.receive_apc_object(&pvf, 11, 16, Some(&packet), None)?);
                assert!(!peer.receive_apc_object(&pvf, 11, 16, Some(&packet), None)?);
            }
            SUMMON_MONSTER => {
                let packet = SummonPacket::decode_body(&msg.body)?;
                assert!(peer.receive_summon(
                    &pvf,
                    &room.collision,
                    &local,
                    packet.clone(),
                    16
                )?);
                assert!(!peer.receive_summon(&pvf, &room.collision, &local, packet, 16)?);
            }
            _ => {}
        }
    }
    assert_eq!(peer.monsters.len(), host.monsters.len());
    assert_eq!(
        peer.apcs[0].player.objects.instances.len(),
        host.apcs[0].player.objects.instances.len()
    );
    // 1025 的 18h 只授予一次原地创建许可。角色本体移动时，附层和攻击框跟随。
    {
        use dnf_protocol::peer::StationaryObjectPacket;
        for a in [&mut host.apcs[0], &mut peer.apcs[0]] {
            a.party.items = items::QuickItems::load(&pvf, &catalog, &[[1025, 1]])?;
            assert!(!a.party.items.throws());
        }
        let a = &mut host.apcs[0];
        let position = a.player.runtime.position();
        assert_eq!(a.party.items.input(1, &mut a.player, 17)?, Some(1025));
        let request = UseItemPacket { identity: a.identity(), item: 1025, time: 17 };
        host.create_apc_objects(&pvf, &room.collision, &mut local, &[&other], 17)?;
        let mut sent = vec![];
        host.collect_peer([0x111, 11], [0; 2], 17, &mut sent)?;
        let msg = sent.iter().find(|m| m.opcode == CREATE_PASSIVE_OBJECT).unwrap();
        let blast = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
        assert_eq!((blast.index, blast.parameter), (48001, 2));
        assert_eq!(blast.position.map(i32::from), position);
        assert!(!peer.receive_apc_object(&pvf, 11, 17, None, Some(&blast))?);
        assert!(peer.receive_apc_item(11, request, 17)?);
        assert!(peer.receive_apc_object(&pvf, 11, 17, None, Some(&blast))?);
        assert!(!peer.receive_apc_object(&pvf, 11, 17, None, Some(&blast))?);
        for a in [&mut host.apcs[0], &mut peer.apcs[0]] {
            let world = &mut a.player.objects;
            world.advance(18, [310, 190, 20], true)?;
            let object = world.instances.iter().find(|o| o.peer_id == Some(blast.identity)).unwrap();
            assert_eq!(object.position(), [310, 190, 0]);
            assert_eq!(object.object_layers().len(), 2);
            assert_eq!(object.attack.as_ref().unwrap().damage, 30.);
            assert!(!object.attack_boxes().is_empty());
        }
        let world = &mut host.apcs[0].player.objects;
        let deadline = 17 + 15 * 90;
        world.advance(deadline - 1, position, true)?;
        assert!(world.instances.iter().any(|o| o.peer_id == Some(blast.identity)));
        world.advance(deadline + 1, position, true)?;
        assert!(!world.instances.iter().any(|o| o.peer_id == Some(blast.identity)));
        let destroy = ObjectMessage::Destroy(blast.identity);
        assert!(world.take_messages().contains(&destroy.message()?));
        assert!(peer.receive_object(11, destroy, &room.collision)?);
    }
    // 同一行安装两种同组药剂，原消息不传格号和剩余数量。
    use dnf_protocol::peer::{USE_ITEM, UseItemPacket};
    for a in [&mut host.apcs[0], &mut peer.apcs[0]] {
        a.party.items = items::QuickItems::load(
            &pvf,
            &catalog,
            &[[1059, 2], [1111, 1], [8, 1], [1125, 1]],
        )?;
        a.player.runtime.level = 46;
    }
    {
        let a = &mut host.apcs[0];
        let items = &mut a.party.items;
        assert_eq!(items.edge(3), Some(0));
        assert_eq!(items.edge(3), None);
        assert_eq!(items.edge(0), None);
        assert_eq!(items.edge(1), Some(0));
        a.player.runtime.assign_hp(1, false);
        assert_eq!(items.commit(0, &mut a.player, 10)?, Some(1059));
        assert!(items.cooling(1, 11) && items.cooling(2, 10009));
        assert!(!items.cooling(3, 11) && !items.cooling(2, 10010));
        assert_eq!(items.commit(1, &mut a.player, 11)?, None);
        items.advance(&mut a.player, a.team, &pvf, 1010)?;
        assert!(a.player.runtime.hp.value > 1);
    }
    let msg = UseItemPacket {
        identity: id,
        item: 1059,
        time: 10,
    }
    .message();
    assert_eq!((msg.kind, msg.opcode, msg.body.len()), (2, USE_ITEM, 12));
    assert!(UseItemPacket::decode_body(&msg.body[..11]).is_err());
    let use_item = UseItemPacket::decode_body(&msg.body)?;
    assert!(!peer.receive_apc_item(22, use_item, 10)?);
    assert!(!peer.receive_apc_item(
        11,
        UseItemPacket {
            item: 1025,
            ..use_item
        },
        10
    )?);
    assert!(peer.receive_apc_item(11, use_item, 10)?);
    assert!(!peer.receive_apc_item(11, use_item, 10010)?);
    assert!(peer.apcs[0].party.items.cooling(2, 11));
    // 1125 是本版 AIC 快捷栏唯一的 [monster summons]，双端先登记来源，再接受阵和创建消息。
    use crate::character::equipment_effects::summon::Summons;
    use dnf_protocol::peer::{SummonActorPacket, SummonCircleData};
    let mut master_summons = Summons::default();
    let mut remote_summons = Summons::default();
    let actor = &mut host.apcs[0];
    assert_eq!(
        actor.party.items.commit(3, &mut actor.player, 40)?,
        Some(1125)
    );
    assert!(actor.party.items.cooling(4, 41));
    assert!(peer.receive_apc_item(
        11,
        UseItemPacket {
            item: 1125,
            time: 40,
            ..use_item
        },
        40
    )?);
    actor.install_item_summon(&pvf, &mut master_summons, 0, 40)?;
    peer.apcs[0].install_item_summon(&pvf, &mut remote_summons, 0, 40)?;
    let owner = [0x111, 11];
    let circles = master_summons.publish(&mut local.objects, &[owner], 40)?;
    let (circle, data) = SummonCircleData::decode(&circles[0].body)?;
    assert_eq!(
        (data.index, data.level, data.options.duration),
        (1083, 50, 120000)
    );
    assert!(remote_summons.receive_circle(owner, &circle, data)?);
    assert!(!remote_summons.receive_circle(owner, &circle, data)?);
    master_summons.advance(4000, &[owner])?;
    let created = master_summons.publish(&mut local.objects, &[owner], 4000)?;
    let msg = created.iter().find(|m| m.opcode == SUMMON_MONSTER).unwrap();
    let batch = SummonActorPacket::decode(msg.opcode, &msg.body)?;
    assert!(remote_summons.receive_creation(&pvf, owner, batch, 4000)?);
    assert_eq!(master_summons.0[0].network, remote_summons.0[0].network);
    master_summons.advance(124000, &[owner])?;
    assert!(master_summons.0.is_empty());
    assert!(peer.retain_control(None));
    assert!(!peer.receive_apc_item(11, use_item, 10010)?);
    let a = &mut peer.apcs[0];
    assert_eq!(a.party.items.commit(0, &mut a.player, 10010)?, Some(1059));
    assert_eq!(a.party.items.commit(0, &mut a.player, 20010)?, None);
    assert!(peer.apcs[0].player.runtime.controlling && peer.motion(id).is_none());
    assert!(!peer.receive_object(11, packet(), &room.collision)?);
    let mut target = PlayerCharacter::load_initial(&pvf, row.position.map(|v| v as f32), 0, 0)?;
    target.runtime.network_identity = Some([0x111, 22]);
    assert_eq!((peer.monsters[0].team(), peer.monsters[0].master()), (100, None));
    let rules = DamageRules::load(&pvf)?;
    target.runtime.resources.motions.attack.absolute_damage = 100;
    let mut hit = HitPacket {
        attacker: [0x111, 22],
        target: id,
        contact_x_bits: 10f32.to_bits(),
        contact_remaining: [0, 0, 1, 1, 1],
        stuck: true,
        random_seed: 123,
    };
    let a = &mut peer.apcs[0];
    a.player.runtime.assign_hp(1, false);
    for stuck in [true, false] {
        hit.stuck = stuck;
        let packet = HitPacket::decode_body(&hit.encode_body())?;
        let result = crate::combat::character_hit::receive_initial_character_hit(
            &packet,
            &mut target,
            &mut a.player,
            &rules,
        )?;
        assert!(result.received);
        assert_eq!(a.player.runtime.hp.dead, !stuck);
        if !stuck {
            a.killer = Some(packet.attacker[1]);
            assert_eq!(result.report.unwrap().hp, 0);
        }
    }
    let mut deaths = vec![];
    let mut landed = false;
    for now in (32..5000).step_by(16) {
        peer.advance_apcs(&target, &[], &room.collision, now, &mut deaths)?;
        let a = &peer.apcs[0];
        if a.player.runtime.action.state == crate::character::state::CharacterState::Dead {
            landed = true;
            let delay = a.death_delay.context("missing APC death clock")?;
            let elapsed = now - a.player.runtime.resources.state_started_ms;
            assert_eq!(deaths.len(), usize::from(elapsed >= delay));
            if elapsed >= delay + 16 { break; }
        } else {
            assert!(deaths.is_empty());
        }
    }
    assert!(landed);
    assert_eq!(peer.apcs[0].player.runtime.death_outputs.len(), 3);
    assert_eq!(deaths.len(), 1);
    assert_eq!(deaths[0].1, 22);
    // 再用同一地图 APC 独立推进一次无角色归属的死亡，控制者仍为 22。
    let mut field = Battle::load_with_equipment(&pvf, &maps, &room, false, 0, Some(&catalog))?;
    field.install_control(22, None, 0);
    field.apcs[0].player.runtime.assign_hp(0, true);
    let mut reports = vec![];
    for now in (0..5000).step_by(16) {
        field.advance_apcs(&target, &[], &room.collision, now, &mut reports)?;
    }
    assert_eq!(reports.len(), 1);
    let cmd = field.death_command(&reports[0].0, reports[0].1, 0)?;
    let [x, y, _] = field.apcs[0].player.runtime.position();
    assert_eq!((cmd.uid, cmd.killer), (id[1], u16::MAX));
    assert_eq!(cmd.position, [x as u16, y as u16]);
    assert!(cmd.contributions.is_empty() && !field.open());
    assert!(!peer.open());
    let uid = peer.apcs[0].info.monster_unique_id;
    peer.boss_checked(uid, false)?;
    peer.apcs[0].acknowledged = true;
    assert!(peer.monsters[0].hp > 0 && !peer.open());
    peer.boss_checked(uid, true)?;
    assert!(peer.monsters[0].hp > 0 && !peer.open());
    // 先收到 127，下一拍再分配 61342。控制端清掉召唤物，不追加频道死亡记录。
    assert!(peer.update(&mut target, &room.collision, 5000, &[])?.is_empty());
    assert_eq!(peer.monsters[0].master(), Some(22));
    assert_eq!((peer.monsters[0].hp, peer.monsters[0].killer), (0, None));
    assert!(peer.open());
    assert!(peer.update(&mut target, &room.collision, 10000, &[])?.is_empty());
    assert!(peer.monsters.is_empty() && peer.open());
    Ok(())
}

/// 用同版 STK 推进投掷准备、出手与中断，逐个核对所有有索引的 OBJ、PTL。
#[test]
fn ai_map_throw() -> Result<()> {
    use crate::character::{casting::Casting, state::CharacterState};
    let pvf = crate::test_archive()?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let mut player = PlayerCharacter::load_initial(&pvf, [300., 200., 0.], 0, 0)?;
    player.runtime.network_identity = Some([0x111, 10000]);
    player.runtime.level = 50;
    player.runtime.controlling = true;
    player.skill_environment.modifier.ai = Some(Default::default());
    Casting::load(&pvf, &mut player.runtime)?;
    let mut now = 0;
    for id in [
        6001, 6004, 6005, 6007, 6008, 6012, 6019, 6039, 6040, 6042, 6046, 6049,
    ] {
        let mut items = items::QuickItems::load(&pvf, &catalog, &[[id, 1]])?;
        assert!(items.throws());
        assert!(items.input(1, &mut player, now)?.is_none());
        player.apply_local_notifications()?;
        assert_eq!(player.runtime.action.state, CharacterState::Casting, "{id}");
        assert!(items.input(0, &mut player, now)?.is_none());
        player.runtime.resources.now_ms = now + 70;
        Casting::update(&mut player.runtime);
        player.apply_local_notifications()?;
        player.runtime.resources.motions.advance(now + 400)?;
        assert_eq!(
            items.input(0, &mut player, now + 400)?,
            Some(id as u32),
            "{id}"
        );
        assert!(items.input(0, &mut player, now + 401)?.is_none());
        if id == 6049 {
            assert!(items.take_projectile().is_none());
        } else {
            let t = items.take_projectile().unwrap();
            crate::passive_object::ObjectDefinition::load(&pvf, t.values[0] as u32)?;
            if !t.particle.is_empty() {
                crate::passive_object::load_motion(&pvf, &t.particle)?;
            }
        }
        player.runtime.resources.now_ms = now + 1000;
        Casting::update(&mut player.runtime);
        player.apply_local_notifications()?;
        assert_eq!(player.runtime.action.state, CharacterState::Standing);
        now += 1000;
    }
    let mut items = items::QuickItems::load(&pvf, &catalog, &[[6001, 1]])?;
    items.input(1, &mut player, now)?;
    player.apply_local_notifications()?;
    player
        .runtime
        .queue
        .addSetStatePacket(CharacterState::Standing, vec![], 0, true, false);
    player.apply_local_notifications()?;
    assert!(items.input(0, &mut player, now + 20)?.is_none());
    assert!(items.cooling(1, now + 20) && items.take_projectile().is_none());
    Ok(())
}

/// 对有装备快捷格的五份 AIC 逐格重放，核对资格、控制权和原格的去向。
#[test]
fn ai_map_quick_equipment() -> Result<()> {
    let pvf = crate::test_archive()?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let rules = EquipmentRules::load(&pvf)?;
    let values = dnf_pvf::monster::ai::OperatingValues::load(&pvf)?;
    let list = "aicharacter/aicharacter.lst";
    let paths = dnf_pvf::appearance::numbered_paths(&pvf.read(list)?)?;
    let mut coverage = BTreeSet::new();
    for index in [1301, 421, 203, 10901, 25624] {
        let path = relative(list, &paths[&index])?;
        let scripts = Arc::new(Scripts::load(&pvf, &values, &path, 0)?);
        let profile = &scripts.character.profile;
        let row = AiCharacter {
            index: index.try_into()?,
            position: [300, 200, 0],
            team: "[monster]".into(),
            monster_type: dnf_pvf::town::dungeon_map::MonsterType {
                kind: "[normal]".into(),
                properties: vec![],
            },
            parameters: [0; 2],
        };
        let info = MapMonster {
            prefix: 0,
            list_index: 0,
            monster_unique_id: 10000,
            monster_index: index.try_into()?,
            monster_level: profile.identity.level,
            monster_type: 5,
            is_box_monster: 0,
            box_index: 0,
        };
        let mut a = Apc::load(&pvf, &catalog, &rules, scripts.clone(), info, &row, 0, 3)?;
        for (n, &[id, _]) in profile.quick_items.iter().enumerate() {
            let id = id as u32;
            let Some(equ) = catalog.0.get(&id) else {
                continue;
            };
            coverage.insert(id);
            let before = a.appearance();
            a.setMaster(11, 22);
            a.party.items.input(1 << n, &mut a.player, 0)?;
            assert!(!a.apply_pending_equipment(&pvf, &catalog, &rules, 0)?);
            assert_eq!(a.appearance(), before);
            a.setMaster(22, 22);
            a.party.items.input(1 << n, &mut a.player, 0)?;
            let allowed = crate::inventory::check_worn(
                equ,
                equ.slot.into(),
                profile.identity.job,
                profile.identity.level,
            )
            .is_ok();
            assert_eq!(
                a.apply_pending_equipment(&pvf, &catalog, &rules, 0)?,
                allowed,
                "{index} {id}"
            );
            if allowed {
                assert!(
                    a.appearance()
                        .iter()
                        .any(|v| v.slot == equ.slot && v.item == id)
                );
            } else {
                assert_eq!(a.appearance(), before);
            }
        }
    }
    assert_eq!(coverage.len(), 12);
    Ok(())
}

/// 用原 10901 的角色和操作表，测试中替换初装与快捷格，检查同类手弩和不同枪械的重新装配。
#[test]
fn gunner_ammo_apc_equipment() -> Result<()> {
    let pvf = crate::test_archive()?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let rules = EquipmentRules::load(&pvf)?;
    let values = dnf_pvf::monster::ai::OperatingValues::load(&pvf)?;
    let list = "aicharacter/aicharacter.lst";
    let paths = dnf_pvf::appearance::numbered_paths(&pvf.read(list)?)?;
    let path = relative(list, &paths[&10901])?;
    let mut scripts = Scripts::load(&pvf, &values, &path, 0)?;
    scripts.character.profile.equipment.push([31708, 1, 0]);
    scripts.character.profile.quick_items = vec![[31709, 1], [31337, 1]];
    let info = MapMonster {
        prefix: 0,
        list_index: 0,
        monster_unique_id: 10000,
        monster_index: 10901,
        monster_level: scripts.character.profile.identity.level,
        monster_type: 5,
        is_box_monster: 0,
        box_index: 0,
    };
    let mut apc = Apc::from_scripts(
        &pvf, &catalog, &rules, Arc::new(scripts), info, [300, 200, 0], 100, 0,
    )?;
    apc.setMaster(22, 22);
    assert_eq!(apc.player.getWeaponSubType(), 4);
    assert_eq!(apc.player.gun_parameters().unwrap()[8], 65);
    // 488CB8 在按下沿拒绝，不能消耗部位冷却，也不能等回到站立后补发。
    apc.player.runtime.action.state = crate::character::state::CharacterState::NormalAttack;
    apc.party.items.input(1, &mut apc.player, 0)?;
    assert!(!apc.apply_pending_equipment(&pvf, &catalog, &rules, 0)?);
    assert!(!apc.party.items.cooling(1, 0));
    apc.player.runtime.action.state = crate::character::state::CharacterState::Standing;
    apc.party.items.input(1, &mut apc.player, 0)?;
    assert!(!apc.apply_pending_equipment(&pvf, &catalog, &rules, 0)?);
    apc.party.items.input(0, &mut apc.player, 0)?;
    for (now, key, kind, expected) in [(0, 1, 4, [8, 9, 15]), (10000, 2, 1, [8, 6, 25])] {
        apc.party.items.input(key, &mut apc.player, now)?;
        assert!(apc.apply_pending_equipment(&pvf, &catalog, &rules, now)?);
        assert_eq!(apc.player.getWeaponSubType(), kind);
        let columns = apc.player.gun_parameters().unwrap();
        assert_eq!([columns[0], columns[1], columns[8]], expected);
    }
    Ok(())
}

/// 固定 15608 的退避模式，检验错行目标经落点、寻路到方向键的结果，隔离攻击按键流。
#[test]
fn ai_map_evade_direction() -> Result<()> {
    let pvf = crate::test_archive()?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let rules = EquipmentRules::load(&pvf)?;
    let values = dnf_pvf::monster::ai::OperatingValues::load(&pvf)?;
    let path = "aicharacter/_weresist/magician/firewitch/body.aic";
    let scripts = Arc::new(Scripts::load(&pvf, &values, path, 0)?);
    let interval = scripts.character.pattern.destination_term;
    let info = MapMonster {
        prefix: 0,
        list_index: 0,
        monster_unique_id: 10000,
        monster_index: 15608,
        monster_level: scripts.character.profile.identity.level,
        monster_type: 5,
        is_box_monster: 0,
        box_index: 0,
    };
    let mut apc = Apc::from_scripts(
        &pvf, &catalog, &rules, scripts, info, [500, 240, 0], 100, 0,
    )?;
    apc.setMaster(11, 11);
    apc.party.route.select(2, || unreachable!(), None);
    let mut target = PlayerCharacter::load_initial(&pvf, [901., 315., 0.], 0, 0)?;
    let map = CNRDMap {
        original_gate_cells: Default::default(),
        tiles: vec![vec![[0; 14]; 40]; 5],
        extended_tiles: vec![],
        virtual_movable_area: vec![],
        passive_objects: vec![],
    };
    let mut now = 0;
    for x in [901, 900, 100, 99] {
        target.runtime.physics.axes[0].position = x as f32;
        apc.devices.primary.current_scan_codes.clear();
        apc.party.route.advance(
            &mut apc.player,
            Some(Target::Actor(&target)),
            None,
            &map,
            now,
            &mut apc.ai,
            apc.team.into(),
            &apc.party.scene,
            &mut apc.devices,
        );
        let keys = [0, 1, 2, 3].map(|key| apc.devices.primary.down(key));
        assert_eq!(keys, [x == 900, x == 100, false, false], "x={x}");
        assert_eq!(apc.ai.movement, Some(i32::from(x == 900 || x == 100)));
        now += interval;
    }
    Ok(())
}

/// 以归档内的静态地图行建立实际职业对象，验证装备、技能和动作加载。
#[test]
fn ai_map_actors() -> Result<()> {
    let pvf = crate::test_archive()?;
    let maps = MapCatalog::load(&pvf)?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let rules = EquipmentRules::load(&pvf)?;
    let values = dnf_pvf::monster::ai::OperatingValues::load(&pvf)?;
    let mut seen = BTreeSet::new();
    let mut failures = Vec::new();
    for entry in maps.maps.values() {
        for row in &entry.map.dungeon.ai_characters {
            let Some(name) = maps.apc_paths.get(&(row.index as u32)) else {
                continue;
            };
            if !seen.insert(row.index) {
                continue;
            }
            let path = relative("aicharacter/aicharacter.lst", name)?;
            let scripts = Arc::new(Scripts::load(&pvf, &values, &path, 0)?);
            let info = MapMonster {
                prefix: 0,
                list_index: 0,
                monster_unique_id: 10000,
                monster_index: row.index.try_into()?,
                monster_level: scripts.character.profile.identity.level,
                monster_type: 5,
                is_box_monster: 0,
                box_index: 0,
            };
            let result = (|| -> Result<()> {
                let mut a = Apc::load(&pvf, &catalog, &rules, scripts, info, row, 0, 3)?;
                a.setMaster(11, 11);
                // 沙影的第二快捷格为上衣，原装备换回同一格，冷却按部位共用。
                if row.index == 1301 {
                    let original = a.appearance();
                    let hp = a.player.runtime.hp.value;
                    a.party.items.input(2, &mut a.player, 0)?;
                    assert!(a.apply_pending_equipment(&pvf, &catalog, &rules, 0)?);
                    assert!(a.appearance().iter().any(|e| e.item == 11274));
                    let maximum = a.player.runtime.attributes.integer("[hp max]")?;
                    assert_eq!(a.player.runtime.hp.value, hp.min(maximum));
                    a.player.runtime.assign_hp(hp / 2, false);
                    assert!(a.party.items.cooling(2, 9999));
                    a.party.items.input(0, &mut a.player, 9999)?;
                    a.party.items.input(2, &mut a.player, 9999)?;
                    assert!(!a.apply_pending_equipment(&pvf, &catalog, &rules, 9999)?);
                    a.party.items.input(0, &mut a.player, 10000)?;
                    a.party.items.input(2, &mut a.player, 10000)?;
                    assert!(a.apply_pending_equipment(&pvf, &catalog, &rules, 10000)?);
                    assert_eq!(a.appearance(), original);
                    assert_eq!(a.player.runtime.hp.value, hp / 2);
                }
                let map = CNRDMap::load(&pvf, &entry.path, &entry.map)?;
                let mut target =
                    PlayerCharacter::load_initial(&pvf, row.position.map(|v| v as f32), 0, 0)?;
                target.runtime.network_identity = Some([0x111, 11]);
                for now in (0..1000).step_by(16) {
                    a.advance(Some(Target::Actor(&target)), &map, now, true)?;
                }
                let rate =
                    a.ai.scripts
                        .character
                        .profile
                        .attack_damage_rate
                        .unwrap_or(1.);
                let attacker = crate::combat::damage::AttackerDamageProperties::from_attack_source(
                    &a.player.runtime, None,
                )?;
                assert_eq!(attacker.final_damage_multiplier, rate);
                // 评分按当前敌方计算，−1 关闭权重。气泡由目标跨界以及攻击键的一次性消费触发。
                use dnf_pvf::monster::ai::character::{Selector, Situation, Speech};
                let profile = &mut Arc::get_mut(&mut a.ai.scripts).unwrap().character.profile;
                profile.targeting.weights = [0; 22];
                profile.targeting.weights[15] = 100;
                profile.targeting.weights[16] = 100;
                profile.speech = vec![vec![
                    Speech {
                        situation: Situation::Appear,
                        text: profile.identity.name.clone(),
                        probability: Some(100),
                    },
                    Speech {
                        situation: Situation::Attack(Selector::Number(0)),
                        text: profile.identity.name.clone(),
                        probability: Some(100),
                    },
                ]];
                let t = Target::Actor(&target);
                let [x, y, _] = a.player.runtime.position();
                let [tx, ty, _] = t.position();
                assert_eq!(
                    a.score(t)?,
                    (100. - 100. * f64::from((tx - x).abs()) / 640.).max(0.) as i32
                        + (100. - 100. * f64::from((ty - y).abs()) / 480.).max(0.) as i32
                );
                Arc::get_mut(&mut a.ai.scripts)
                    .unwrap()
                    .character
                    .profile
                    .targeting
                    .weights[0] = -1;
                assert_eq!(a.score(t)?, 0);
                a.speech.target(&a.ai.scripts.character, &a.player, None);
                a.take_speech();
                a.speech.target(&a.ai.scripts.character, &a.player, t.id());
                assert!(a.take_speech().is_some());
                a.speech.target(&a.ai.scripts.character, &a.player, t.id());
                assert!(a.take_speech().is_none());
                a.speech.key(&a.ai.scripts.character, &a.player, 0);
                a.speech.attack(&a.ai.scripts.character, &a.player);
                assert!(a.take_speech().is_some());
                a.speech.attack(&a.ai.scripts.character, &a.player);
                assert!(a.take_speech().is_none());
                Ok(())
            })();
            if let Err(e) = result {
                failures.push(format!("{} {e:#}", row.index));
            }
        }
    }
    println!("APC {} failures {failures:?}", seen.len());
    assert_eq!(seen.len(), 89);
    assert!(failures.is_empty());
    Ok(())
}
