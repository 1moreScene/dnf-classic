use super::*;

/// 原 10607 与 10613 出手。先替换创建者、席位、登记号及附加区，再延迟正确包和重放。
#[test]
fn apc_air_owner_and_payload() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(pvf)?;
    let rules = EquipmentRules::load(pvf)?;
    let values = dnf_pvf::monster::ai::OperatingValues::load(pvf)?;
    for (index, path, skill, level) in [
        (
            10607,
            "aicharacter/gunner/tmh_signalman/tmhsignalman.aic",
            59,
            58,
        ),
        (
            10613,
            "aicharacter/_weresist/gunner/4gen1ghost_meca/meca.aic",
            83,
            60,
        ),
    ] {
        let scripts = Arc::new(Scripts::load(pvf, &values, path, 0)?);
        let (room, mut host, party) = placement_with_maps(pvf, maps, 10002, 4, 62)?;
        let (_, mut peer, _) = placement_with_maps(pvf, maps, 10002, 4, 62)?;
        let [x, y, _] = host.monsters[0].position();
        for b in [&mut host, &mut peer] {
            b.monsters.clear();
            b.apcs.clear();
            b.apcs.push(Apc::from_scripts(
                pvf,
                &catalog,
                &rules,
                scripts.clone(),
                MapMonster {
                    prefix: 0,
                    list_index: 0,
                    monster_unique_id: 10000,
                    monster_index: index,
                    monster_level: level,
                    monster_type: 5,
                    is_box_monster: 0,
                    box_index: 0,
                },
                [x, y, 0],
                100,
                0,
            )?);
            b.apcs[0].ai = Controller::new(scripts.clone(), 0);
            assert_eq!(b.apcs[0].player.runtime.skill_input.entries[0], Some(skill));
        }
        host.install_control(11, Some(party), 0);
        peer.install_control(22, Some(party), 0);
        let mut player = actor(pvf, 11, [x + 100, y, 0])?;
        let mut other = actor(pvf, 22, [x + 120, y, 0])?;
        host.install_native_targets(&mut player, &[&other])?;
        peer.install_native_targets(&mut other, &[&player])?;
        let source = host.apcs[0].identity();
        for b in [&mut host, &mut peer] {
            cast(&mut b.apcs[0].player, skill)?;
        }
        let mut received = false;
        for t in (1..5001).step_by(20) {
            for b in [&mut host, &mut peer] {
                let p = &mut b.apcs[0].player;
                p.objects.advance(t, p.runtime.position(), true)?;
            }
            host.create_apc_objects(pvf, &room.collision, &mut player, &[&other], t)?;
            let mut messages = vec![];
            host.collect_peer([0x111, 11], [0; 2], t, &mut messages)?;
            for msg in transfer(0, messages)? {
                match msg.opcode {
                    CREATE_PASSIVE_OBJECT => {
                        let h = PassiveObjectHeader::decode(&msg.body)?;
                        if !matches!(h.index, 22223 | 22255) {
                            continue;
                        }
                        assert_eq!(h.owner, Some(source));
                        assert_eq!(h.index, if skill == 59 { 22223 } else { 22255 });
                        assert!(!received);
                        let mut wrong = msg.body.clone();
                        wrong[1..5].copy_from_slice(&[0x11, 1, 11, 0]);
                        let mut bad = msg.body.clone();
                        bad.push(0);
                        let mut local_id = msg.body.clone();
                        let offset = local_id
                            .windows(4)
                            .rposition(|w| {
                                w == [h.identity[0].to_le_bytes(), h.identity[1].to_le_bytes()]
                                    .concat()
                            })
                            .unwrap();
                        local_id[offset..offset + 2]
                            .copy_from_slice(&dnf_protocol::peer::passive_network(1).to_le_bytes());
                        assert_ne!(PassiveObjectHeader::decode(&local_id)?.identity, h.identity);
                        for (n, (sender, body, accept)) in [
                            (22, &msg.body, false),
                            (11, &wrong, false),
                            (11, &local_id, false),
                            (11, &bad, false),
                            (11, &msg.body, true),
                            (11, &msg.body, false),
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            let result = peer.receive_apc_air(sender, body, t + 40);
                            println!(
                                "P7 apc {index} {} {} {n} {sender} {:?} {}",
                                h.index,
                                t + 40,
                                result.as_ref().ok(),
                                peer.apcs[0].player.objects.instances.len()
                            );
                            assert_eq!(result.unwrap_or(false), accept);
                        }
                        received = true;
                    }
                    _ => {}
                }
            }
            if received {
                break;
            }
        }
        assert!(received);
    }
    Ok(())
}
