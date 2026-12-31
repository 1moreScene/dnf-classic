/// 模拟场地创建消息到达后由受击角色检查 4FB700、计时器和本轮历史。
#[test]
fn swordman_saya_player_hit() -> Result<()> {
    use dnf_game::character::{StateRequest, state::CharacterState};
    let pvf = dnf_pvf::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let mut caster = PlayerCharacter::load_job(&pvf, 0, [300., 100., 0.], 1, 0, 60, 2)?;
    let mut target = PlayerCharacter::load_job(&pvf, 0, [300., 100., 0.], 1, 0, 60, 4)?;
    caster.runtime.network_identity = Some([0x111, 11]);
    target.runtime.network_identity = Some([0x111, 22]);
    caster.install_skills(&pvf, &[[36, 1]])?;
    for arguments in [vec![0, 0, 36, 500, 600, 0, 4, 0], vec![1]] {
        caster.receive_state(&StateRequest {
            state: CharacterState::Casting,
            arguments,
            priority: 1,
            sent: true,
        })?;
    }
    caster.runtime.controlling = false;
    let mut last_stuck = -1;
    let mut clock: fn() -> u32 = || 0;
    for (now, local, teams, expected) in [
        (37, false, [1, 2], false),
        (37, true, [1, 1], false),
        (37, true, [1, 2], true),
        (37, true, [1, 2], false),
        (1036, true, [1, 2], false),
        (1037, true, [1, 2], true),
        (4200, true, [1, 2], true),
        (4201, true, [1, 2], true),
        (4202, true, [1, 2], true),
        (4203, true, [1, 2], false),
    ] {
        if caster.runtime.resources.now_ms != now {
            caster.objects.advance(now, [0; 3], true)?;
            caster.runtime.resources.now_ms = now;
        }
        target.runtime.controlling = local;
        let mut instances = std::mem::take(&mut caster.objects.instances);
        let packet = attempt_player_hit(
            &mut caster,
            &mut target,
            instances.first_mut(),
            None,
            teams,
            HitTiming {
                last_hit: None,
                last_stuck: &mut last_stuck,
                clock: &mut clock,
            },
        )?;
        assert_eq!(
            packet.is_some(),
            expected,
            "time {now} teams {teams:?} local {local}"
        );
        if let Some(hit) = packet {
            assert_eq!(hit.attacker, instances[0].local_identity());
            assert_eq!(hit.target, [0x111, 22]);
        }
        caster.objects.instances = instances;
    }
    Ok(())
}
