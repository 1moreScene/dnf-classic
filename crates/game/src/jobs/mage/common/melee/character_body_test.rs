/// 受击席注册，施放席核验归属，落地后双方回收。未满蓄不会因碰墙而改变攻击或请求反弹。
#[test]
fn mage_melee_palm_character_peer() -> Result<()> {
    use crate::character::StateRequest;
    use dnf_protocol::peer::passive_network;
    let a = crate::test_archive()?;
    let hand = CharacterState::for_job(MageState::HandStrike);
    let actor = [0x111, 11];
    let victim = [0x111, 22];
    let req = |state, arguments| StateRequest {
        state,
        arguments,
        priority: 1,
        sent: true,
    };
    for held in [100, 500] {
        let setup = |controls: bool| -> Result<(PlayerCharacter, PlayerCharacter)> {
            let mut p = PlayerCharacter::load_job(&a, 3, [300., 230., 0.], 4, 0, 60, 0)?;
            let mut t = PlayerCharacter::load_job(&a, 0, [360., 230., 0.], 1, 0, 60, 0)?;
            p.runtime.network_identity = Some(actor);
            p.runtime.controlling = !controls;
            p.objects.remote = controls;
            t.runtime.network_identity = Some(victim);
            t.runtime.controlling = controls;
            p.install_skills(&a, &[[14, 1]])?;
            p.receive_state(&req(hand, vec![0, 14]))?;
            p.receive_state(&req(hand, vec![1, held]))?;
            p.record_palm_body(&mut t)?;
            Ok((p, t))
        };
        let (mut p, mut t) = setup(true)?;
        let (mut q, mut u) = setup(false)?;
        let mut out = Vec::new();
        let net = passive_network(1);
        p.publish_palm_body(&mut t, net, 10, &mut out)?;
        p.publish_palm_body(&mut t, net, 10, &mut out)?;
        assert_eq!(out.len(), 1);
        assert!(!q.receive_palm_body(&u, passive_network(0), &out[0].body, 10)?);
        assert!(q.receive_palm_body(&u, net, &out[0].body, 10)?);
        assert!(!q.receive_palm_body(&u, net, &out[0].body, 10)?);
        for (owner, target) in [(&mut p, &mut t), (&mut q, &mut u)] {
            target.receive_state(&req(CharacterState::Damage, vec![1, 0, 1, 400, 200]))?;
            owner.sync_palm_body(target)?;
            let o = owner.objects.instances.last().unwrap();
            assert!(
                o.history
                    .objects
                    .contains(&HitHistory::party_target(victim))
            );
            assert_eq!(o.network_identity().unwrap()[0], net);
            target.runtime.horizontal_motion = AxisMotionState::Blocked;
            let wall = owner.sync_palm_body(target)?;
            assert_eq!(wall.is_some(), held == 500 && target.runtime.controlling);
            assert!(owner.sync_palm_body(target)?.is_none());
            if wall.is_some() {
                assert_eq!(
                    target.runtime.pending_request().unwrap().arguments[3..],
                    [200, 500]
                );
                assert_eq!(
                    owner
                        .objects
                        .instances
                        .last()
                        .unwrap()
                        .attack
                        .as_ref()
                        .unwrap()
                        .damage_bonus,
                    -10
                );
            }
            target.receive_state(&req(CharacterState::Standing, vec![]))?;
            owner.sync_palm_body(target)?;
            assert!(owner.objects.instances.iter().all(|o| o.dead));
        }
    }
    Ok(())
}
