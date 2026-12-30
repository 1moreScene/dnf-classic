//! 从快捷键到抓取、首击、挥击和对手的 HP 回报。两席各自扫碰撞，反向提交直击必须被拒。
use super::*;
use dnf_game::{character::state::CharacterState, input::BindingInputContext};
use dnf_protocol::peer::{HIT, HP_DAMAGE, HitPacket, HpDamagePacket, SET_STATE, SetStatePacket};

/// 51D914 的试探由受击方控制。后续两次 4FAF50 改由施放方直接确认，绝不能重复结算。
#[test]
fn exorcist_home_run_duel() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut a = Assets::open(&root)?;
    for name in ["priest_common", "priest_monk", "priest_area", "exorcist"] {
        a.mount(&format!("{name}-resources.json"))?;
    }
    let maps = MapCatalog::load(&a.pvf)?;
    let mut roster = [(EMPTY, OPEN); 8];
    roster[0] = (21, 2);
    roster[1] = (11, 1);
    let priest = Some((11, 4, 3, vec![[41, 1]]));
    let (mut host, mut actor, _) = setup_players(&mut a, roster, &maps, 50025, 11, priest.clone())?;
    let (mut peer, mut victim, _) = setup_players(&mut a, roster, &maps, 50025, 21, priest)?;
    prepare_duel([(&mut host, &mut actor), (&mut peer, &mut victim)])?;
    actor.player.runtime.skill_input.entries[0] = Some(41);
    let caster = actor.player.runtime.network_identity.unwrap();
    let target = victim.player.runtime.network_identity.unwrap();
    let hp = victim.player.runtime.hp.value;
    let mut input = BindingInputContext::default();
    let mut senders = vec![];
    let mut states = vec![];
    let mut reports = vec![];
    let mut held = false;
    for now in (41010..=46200).step_by(10) {
        let b = &mut actor.player.skill_environment.bindings;
        input.primary.set_key(b.shortcuts[0], now == 41010);
        let keys = b.sample(&mut input, &mut actor.player.runtime, true);
        actor.player.update(now, &keys, None)?;
        for person in [
            &mut victim,
            &mut host.others[0].active,
            &mut peer.others[0].active,
        ] {
            person.player.update(now, &Default::default(), None)?;
        }
        for (room, local) in [(&mut host, &mut actor), (&mut peer, &mut victim)] {
            room.combat.battle.install_player_native_targets(&mut [
                &mut local.player,
                &mut room.others[0].active.player,
            ])?;
            for p in [&mut local.player, &mut room.others[0].active.player] {
                // 试探固定命中，捕获成功后反转 STUCK 以检验两次指定直击跳过抽签。
                p.runtime.attributes.stuck_on_attack = if p.home_run_confirmation(target) {
                    1000.
                } else {
                    -1000.
                };
                p.objects.advance(now, p.runtime.position(), true)?;
            }
        }
        for sending in [true, false] {
            let (from, local, to, other) = if sending {
                (&mut host, &mut actor, &mut peer, &mut victim)
            } else {
                (&mut peer, &mut victim, &mut host, &mut actor)
            };
            let mut wire = vec![];
            local.player.apply_notifications(Some(&mut wire))?;
            from.pvp_collisions(local, &a.pvf)?;
            wire.append(&mut from.outgoing);
            for msg in wire {
                match msg.opcode {
                    SET_STATE => {
                        let state = SetStatePacket::decode_body(&msg.body)?;
                        if sending && state.state == 35 {
                            states.push(state.arguments[0]);
                        }
                    }
                    HIT => {
                        let hit = HitPacket::decode_body(&msg.body)?;
                        assert_eq!(hit.attacker, caster);
                        assert_eq!(hit.target, target);
                        assert!(!hit.stuck);
                        senders.push(local.actor_id);
                    }
                    HP_DAMAGE => {
                        let report = HpDamagePacket::decode_body(&msg.body)?;
                        assert!(!sending);
                        assert_eq!(report.target, target);
                        reports.push(report.hp);
                    }
                    _ => continue,
                }
                let op = msg.opcode;
                let first = to.receive(local.actor_id, msg.clone(), other, &a.pvf)?;
                assert!(
                    first,
                    "拒收 {op:X} t={now} sender={} {states:?} {senders:?} {reports:?}",
                    local.actor_id
                );
                if op == HIT && sending {
                    assert!(!to.receive(local.actor_id, msg.clone(), other, &a.pvf)?);
                    assert!(!from.receive(other.actor_id, msg, local, &a.pvf)?);
                }
            }
        }
        held |= victim.player.runtime.action.state == CharacterState::Down;
    }
    assert_eq!(states, [0, 1, 2]);
    assert!(held);
    assert_eq!(senders, [21, 11, 11]);
    assert!(victim.player.runtime.hp.value < hp);
    assert_eq!(
        reports.last().copied(),
        Some(victim.player.runtime.hp.value)
    );
    assert_eq!(
        host.others[0].active.player.runtime.hp.value,
        victim.player.runtime.hp.value
    );
    assert!(actor.player.runtime.hit_enabled && actor.player.runtime.attack_enabled);
    assert!(actor.player.grab_target().is_none());
    Ok(())
}

/// 开场结束后两套决斗场在同一地图轴上准备双方的敌我关系、职业时钟与受击状态。
fn prepare_duel(seats: [(&mut DungeonScene, &mut ActiveCharacter); 2]) -> Result<()> {
    for (room, local) in seats {
        let duel = room.pvp.as_mut().unwrap();
        duel.opening.age = START_MS;
        for person in [local, &mut room.others[0].active] {
            let r = &mut person.player.runtime;
            r.pvp_group = Some(duel.team(person.actor_id)?);
            r.regeneration_scene.pvp_elapsed_ms = Some(41000);
            r.set_pvp_standing_protection(false);
            r.damage.clock = || 0;
            let owner = person.actor_id == 11;
            r.resources.facing = if owner {
                MovementDirection::Right
            } else {
                MovementDirection::Left
            };
            for (axis, v) in
                r.physics
                    .axes
                    .iter_mut()
                    .zip([if owner { 330. } else { 410. }, 300., 0.])
            {
                axis.position = v;
                axis.velocity = 0.;
            }
            person.player.update(41000, &Default::default(), None)?;
        }
        room.outgoing.clear();
    }
    Ok(())
}

/// 决斗场 67 首段由受击方提交通知。83 从 13 取得目标，82 还应等到实际暴击 14。
#[test]
fn exorcist_mastery_duel() -> Result<()> {
    use dnf_game::character::StateRequest;
    use dnf_game::skill::{SkillDataSource, SkillModification};
    use dnf_protocol::peer::CREATE_PASSIVE_OBJECT;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut a = Assets::open(&root)?;
    for name in [
        "equipment-apc",
        "priest_common",
        "priest_monk",
        "priest_area",
        "exorcist",
    ] {
        a.mount(&format!("{name}-resources.json"))?;
    }
    let maps = MapCatalog::load(&a.pvf)?;
    let mut roster = [(EMPTY, OPEN); 8];
    roster[0] = (21, 2);
    roster[1] = (11, 1);
    for (skill, item, index) in [(82, 35900, 24027), (83, 36200, 24028)] {
        let owner = Some((11, 4, 3, vec![[67, 1], [skill, 1]]));
        let weapon = Some(dnf_protocol::player::EquippedItem {
            slot: 9,
            id: item,
            additional: 0,
            attribute: 0,
            durability: 10,
            look: 0,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        });
        let (mut host, mut actor, _) = equipped_players(
            &mut a,
            roster,
            &maps,
            50025,
            11,
            owner.clone(),
            weapon.clone(),
        )?;
        let (mut peer, mut victim, _) =
            equipped_players(&mut a, roster, &maps, 50025, 21, owner, weapon)?;
        prepare_duel([(&mut host, &mut actor), (&mut peer, &mut victim)])?;
        for p in [&mut actor.player, &mut peer.others[0].active.player] {
            p.receive_state(&StateRequest {
                state: CharacterState::NormalAttack,
                arguments: vec![0],
                priority: 1,
                sent: true,
            })?;
            assert_eq!(p.runtime.resources.motions.attack.hit_attack_type, 1);
            // 两席都按测试槽固定 L2 和暴击，原 SKL 的其余列与伤害由决斗场各自求值。
            let mode = p.skill_environment.modifier.mode;
            assert_eq!(mode, 4);
            p.skill_environment.modifier.slots[9]
                .appendage
                .push(SkillModification {
                    job: 4,
                    skill: skill.into(),
                    index: 2,
                    operation: 0,
                    amount: 1000,
                    source: SkillDataSource::LevelInfo,
                    mode,
                });
            let s = &p.runtime.skills.skills[&i32::from(skill)];
            assert!(s.level_data(2, s.level, Some(&mut p.skill_environment.modifier)) >= 1000);
            p.runtime.resources.motions.attack.critical_hit = 1000.;
            p.runtime.attributes.stuck_on_attack = -1000.;
        }
        let target = victim.player.runtime.network_identity.unwrap();
        let mut receipts = vec![];
        for now in (41010..=42500).step_by(10) {
            for p in [&mut actor.player, &mut peer.others[0].active.player] {
                p.update(now, &Default::default(), None)?;
            }
            peer.pvp_collisions(&mut victim, &a.pvf)?;
            for m in std::mem::take(&mut peer.outgoing) {
                if matches!(m.opcode, HIT | HP_DAMAGE) {
                    if m.opcode == HP_DAMAGE {
                        let report = HpDamagePacket::decode_body(&m.body)?;
                        assert_eq!(report.target, target);
                        assert!(report.critical);
                    }
                    receipts.push(m.opcode);
                    assert!(host.receive(21, m, &mut actor, &a.pvf)?);
                    assert_eq!(
                        actor.player.objects.instances.len(),
                        usize::from(skill == 83 || receipts.len() == 2)
                    );
                }
            }
            if !receipts.is_empty() {
                break;
            }
        }
        assert_eq!(receipts, [HIT, HP_DAMAGE], "精通 {skill}");
        let mut wire = vec![];
        actor.player.objects.publish_creations(1, &mut wire)?;
        let born = wire
            .into_iter()
            .find(|m| m.opcode == CREATE_PASSIVE_OBJECT)
            .context("精通没有创建物件")?;
        let object = &actor.player.objects.instances[0];
        assert_eq!(object.definition.index, index);
        let object_id = object.local_identity();
        assert!(object.pending_character_contact(target));
        assert!(peer.receive(11, born.clone(), &mut victim, &a.pvf)?);
        assert!(!peer.receive(11, born, &mut victim, &a.pvf)?);
        assert_eq!(peer.others[0].active.player.objects.instances.len(), 1);
        host.pvp_collisions(&mut actor, &a.pvf)?;
        host.pvp_collisions(&mut actor, &a.pvf)?;
        let mut hits = host.outgoing.drain(..).filter(|m| m.opcode == HIT);
        let first = hits.next().context("精通物件没有指定命中")?;
        assert!(hits.next().is_none());
        let packet = HitPacket::decode_body(&first.body)?;
        assert_eq!(packet.attacker, object_id);
        assert_eq!(packet.target, target);
        assert!(peer.receive(11, first.clone(), &mut victim, &a.pvf)?);
        assert!(!peer.receive(11, first, &mut victim, &a.pvf)?);
        assert!(!actor.player.objects.instances[0].dead);
        assert!(!peer.others[0].active.player.objects.instances[0].dead);
    }
    Ok(())
}
