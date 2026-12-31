/// 施法者站在阵外。两端走真实预警、子对象与状态封包，仅首次命中回调由测试注入。
#[test]
fn epidemic_rasa_warning_and_binding() -> Result<()> {
    use crate::action::Candidate;
    use crate::combat::target_kind::TargetKind;
    use crate::jobs::player::PlayerCharacter;
    use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, SET_STATE, SetStatePacket, WarningChild};
    let a = crate::test_archive()?;
    let owner = [0x111, 22];
    let center = [550, 100, 0];
    let field = [passive_network(1), 58];
    let actor = |uid, x, hp, team| Candidate {
        key: Key::Monster([0x211, uid]),
        network: Some([0x211, uid]),
        kind: Kind::Monster(1),
        position: [x, 100, 0],
        hp: Some(hp),
        max: Some(hp),
        alive: true,
        level: 60,
        team: Some(team),
        right: true,
        mp: None,
        confused: false,
        master: None,
        ai_target: None,
        attack: None,
        velocity: None,
    };
    let scene: Arc<[_]> = Arc::from([
        actor(1, 600, 80, 1),
        actor(2, 620, 99, 1),
        actor(3, 630, 99, 1),
        actor(4, 784, 150, 1),
        actor(5, 550, 180, 0),
    ]);
    let make = |remote: bool| -> Result<_> {
        let mut p = PlayerCharacter::load_job(&a, 0, [100., 100., 0.], 0, 0, 60, 2)?;
        p.runtime.network_identity = Some(owner);
        p.install_skills(&a, &[[75, 1]])?;
        p.runtime.controlling = !remote;
        p.objects.install_scene(owner, remote, scene.clone());
        let mut t = Techniques::default();
        t.load_ghost(&a, &mut p.runtime, 75, &mut vec![])?;
        let id = p.objects.create_at_level(
            t.objects[&20040].clone(),
            center.map(|n| n as f32),
            true,
            0,
            1,
        )?;
        p.objects.bind_equipment(id, field)?;
        p.objects.instances[0].install_rasa_field(20000, 250. / 233., 1000)?;
        Ok((p, t))
    };
    let (mut p, mut t) = make(false)?;
    let (mut peer, mut remote) = make(true)?;
    // 预警中的寿命取控制端已写入的值。接收端当帧换装不应使合法预警被拒绝。
    peer.skill_environment.modifier.slots[0]
        .equipment
        .push(crate::skill::SkillModification {
            job: 0,
            mode: 14,
            source: crate::skill::SkillDataSource::LevelInfo,
            skill: 75,
            index: 1,
            operation: 0,
            amount: 123,
        });
    assert!(crate::global::motion::GetDistanceObject(center, p.runtime.position(), false) > 233);
    assert_eq!(
        select(
            &p.objects,
            &p.objects.rasa_occupancy(),
            center,
            owner,
            0,
            false,
            0
        ),
        Some([620, 100, 0])
    );
    let target = [0x211, 2];
    let mut warned = 0;
    let mut children = 0;
    let mut pulses = 0;
    for now in (0..=9000).step_by(20) {
        for (actor, tech) in [(&mut p, &mut t), (&mut peer, &mut remote)] {
            actor.runtime.resources.now_ms = now;
            actor.objects.advance_with_source(
                now,
                actor.runtime.position(),
                true,
                None,
                Some(crate::skill::SkillSource {
                    skills: &actor.runtime.skills,
                    modifier: &mut actor.skill_environment.modifier,
                }),
            )?;
            tech.advance_rasa(
                &mut actor.runtime,
                &mut actor.objects,
                &mut actor.skill_environment.modifier,
            )?;
        }
        assert!(peer.objects.take_messages().is_empty());
        for m in p.objects.take_messages() {
            if m.opcode == CREATE_PASSIVE_OBJECT {
                let h = PassiveObjectHeader::decode(&m.body)?;
                if h.index == 48012 {
                    warned += 1;
                    if warned == 1 {
                        assert_eq!(now, 1000);
                    }
                    assert_eq!(h.owner, Some(field));
                    assert!(!peer.receive_mastery_object(&m.body, 2, now)?);
                    let mut bad = m.body.clone();
                    let i = bad.len() - 4;
                    bad[i] ^= 1;
                    assert!(!peer.receive_mastery_object(&bad, 1, now)?);
                    assert!(peer.receive_mastery_object(&m.body, 1, now)?);
                    assert!(!peer.receive_mastery_object(&m.body, 1, now)?);
                } else {
                    let child = WarningChild::decode(&m.body)?;
                    assert_eq!(h.index, 20042);
                    assert!(peer.objects.receive_warning_child(&child, now)?);
                    assert!(!peer.objects.receive_warning_child(&child, now)?);
                    children += 1;
                }
            } else if m.opcode == SET_STATE {
                let state = SetStatePacket::decode_body(&m.body)?;
                peer.objects.receive_state_with_source(
                    &state,
                    now,
                    Some(crate::skill::SkillSource {
                        skills: &peer.runtime.skills,
                        modifier: &mut peer.skill_environment.modifier,
                    }),
                )?;
                if let [status] = state.arguments.as_slice() {
                    pulses += 1;
                    for w in [&p.objects, &peer.objects] {
                        let o = w
                            .instances
                            .iter()
                            .find(|o| o.peer_id == Some([state.network_id, state.object_id]))
                            .unwrap();
                        let slot = &o.attack.as_ref().unwrap().active_status[0];
                        assert_eq!(
                            (slot.status, slot.level, slot.duration),
                            (*status, 36, 10000)
                        );
                        assert_eq!(slot.probability, 100.);
                        assert_eq!(
                            slot.parameters,
                            if *status == 5 { vec![80, 3] } else { vec![350] }
                        );
                        assert!(o.excludes_target([0x211, 3]));
                    }
                }
            }
        }
        for player in [&mut p, &mut peer] {
            let w = &mut player.objects;
            for o in w
                .instances
                .iter_mut()
                .filter(|o| o.definition.index == 20042)
            {
                if o.rasa_binding().is_none()
                    && !o.attack_boxes().is_empty()
                    && o.position()[0] == 620
                {
                    assert!(o.shows_flying_monster_mark());
                    o.record_monster_hit(target);
                    o.bind_rasa(
                        target,
                        TargetKind::Champion,
                        [1.; 2],
                        88,
                        now,
                        &mut crate::skill::SkillSource {
                            skills: &player.runtime.skills,
                            modifier: &mut player.skill_environment.modifier,
                        },
                    )?;
                    assert_eq!(o.shows_flying_monster_mark(), o.rasa_binding().is_none());
                    o.complete_hit(false, false)?;
                }
            }
        }
    }
    assert!(
        children >= 3 && warned >= children && pulses >= 3,
        "{children} {warned} {pulses}"
    );
    for w in [&mut p.objects, &mut peer.objects] {
        assert_eq!(w.rasa_slots(target), [true; 3]);
        assert_eq!(
            select(w, &w.rasa_occupancy(), center, owner, 0, false, 0),
            Some([630, 100, 0])
        );
        let mut changes = Vec::new();
        let mut fields = crate::character::equipment_effects::AuraChanges::default();
        w.collect_rasa(&mut changes, &mut fields);
        assert!(fields.status_changes(Some(target), 9040).next().is_none());
        assert_eq!(changes.len(), 9);
        for c in changes.chunks_exact(3) {
            assert_eq!(
                c.iter().map(|(_, v)| (v.kind, v.value)).collect::<Vec<_>>(),
                [(10, -32.), (5, -2400.), (34, -20.)]
            );
        }
        w.instances
            .iter_mut()
            .find(|o| o.definition.index == 20040)
            .unwrap()
            .destroy()?;
        w.advance(9040, [100, 100, 0], true)?;
        assert_eq!(w.rasa_slots(target), [true; 3]);
        w.advance(21000, [100, 100, 0], true)?;
        assert_eq!(w.rasa_slots(target), [false; 3]);
    }
    Ok(())
}
