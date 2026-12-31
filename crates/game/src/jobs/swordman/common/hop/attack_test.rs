/// 798135 依实际主体时钟起算。跳到第 5 帧后每帧只补一次，最后一次才装末击，收包端同样推进。
#[test]
fn swordman_hop_attack_timer() -> Result<()> {
    use crate::jobs::player::PlayerCharacter;
    let a = crate::test_archive()?;
    for remote in [false, true] {
        let mut p = PlayerCharacter::load_job(&a, 0, [350., 225., 0.], 3, 0, 60, 3)?;
        p.install_skills(&a, &[[65, 1]])?;
        p.runtime.controlling = !remote;
        for args in [vec![0], vec![1, 100]] {
            p.receive_state(&StateRequest {
                state: Action::for_job(State::HopSmash),
                arguments: args,
                priority: 1,
                sent: true,
            })?;
        }
        let m = p
            .runtime
            .resources
            .current_motion()
            .context("崩山击未装入主体动作")?
            .1;
        let start = GetFrameStartTime(m, 3);
        let interval = (GetFrameStartTime(m, 5) - start) / 3;
        assert!(interval > 0);
        let timer = p.swordman_mut()?.techniques.hop.attacks.as_ref().unwrap();
        assert_eq!(timer.getLastEventTime(), Some(start));
        assert_eq!(timer.getEventMaxCount(), 2);
        p.runtime.resources.motions.seek_frame(5, 10)?;
        for (now, expected) in [(10, 1), (20, 2), (30, 2)] {
            p.update(now, &BTreeSet::new(), None)?;
            let timer = p.swordman_mut()?.techniques.hop.attacks.as_ref().unwrap();
            assert_eq!(timer.count(), expected);
            assert_eq!(timer.isEnd(), expected == 2);
            assert_eq!(timer.getLastEventTime(), Some(start + expected * interval));
            let motions = &mut p.runtime.resources.motions;
            let selection = AttackSelection::Extra(if expected == 2 { 26 } else { 25 });
            let lift = motions.attack_resource(&a, selection)?.unwrap().lift_up;
            assert_eq!(motions.attack.lift_up, lift);
        }
    }
    Ok(())
}
