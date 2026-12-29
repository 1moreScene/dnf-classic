//! 实际技能环、独立键与普通攻击触点的受击窗口和两次续投。
use super::{Result, spitfire::Fingers};
use dnf_game::{
    character::{StateRequest, state::CharacterState},
    jobs::{gunner::GunnerState, player::PlayerCharacter},
};
use dnf_pvf::Archive;

/// 从战斗触点采样进入角色，接枪前不能通过技能键续按，接枪后两种键均只交付输入。
#[test]
fn gunner_ranger_hawk_touch() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for direct in [true, false] {
        for (id, state) in [
            (10, GunnerState::BulletGuard),
            (26, GunnerState::CounterShoot),
            (51, GunnerState::DoubleGunhawk),
        ] {
            let mut p = PlayerCharacter::load_job(&a, 2, [430., 300., 0.], 0, 0, 60, 1)?;
            p.install_skills(&a, &[[id, 3], [4, 5]])?;
            p.skill_environment
                .inventory
                .observe(&dnf_protocol::inventory::Item {
                    slot: 169,
                    id: 3037,
                    additional: 5,
                    ..Default::default()
                });
            p.runtime.network_identity = Some([0x111, 10000]);
            p.objects.install_scene([0x111, 10000], false, [].into());
            p.update(0, &Default::default(), None)?;
            let mut f = Fingers::new(direct);
            let mut events = vec![];
            let mut attack = false;
            let mut cubes = 0;
            if id == 26 {
                assert!(!p.runtime.skills.skills[&26].enabled_for_state);
                p.receive_state(&StateRequest {
                    state: CharacterState::Knockback,
                    arguments: vec![4, 100, 0, 2, 0],
                    priority: 3,
                    sent: true,
                })?;
            }
            for now in (1..=8001).step_by(16) {
                f.sync(&mut p, id.into());
                let open = id == 51
                    && p.runtime.action.state.job::<GunnerState>() == Some(state)
                    && p.runtime.skills.skills[&51].enabled_for_state;
                let next_attack = open && events.len() == 4;
                if now == 1 || open && events.len() == 2 {
                    f.skill(true, false);
                    f.skill(false, false);
                }
                let input = f.sample(&p, None, (next_attack != attack).then_some(next_attack));
                attack = next_attack;
                let held = p
                    .skill_environment
                    .bindings
                    .sample(input, &mut p.runtime, true);
                p.update(now, &held, None)?;
                if let Some(q) = p
                    .runtime
                    .pending_request()
                    .filter(|q| q.state.job::<GunnerState>() == Some(state))
                {
                    events.push(q.arguments.first().copied());
                }
                p.apply_local_notifications()?;
                if p.skill_environment.inventory.take_request().is_some() {
                    cubes += 1;
                    p.skill_environment.inventory.refresh(false);
                }
                if !events.is_empty()
                    && p.runtime.action.state == CharacterState::Standing
                    && p.objects.instances.is_empty()
                {
                    break;
                }
            }
            let expected = match id {
                10 => vec![None],
                26 => vec![Some(0), Some(1)],
                _ => vec![Some(0), Some(1), Some(0), Some(1), Some(0)],
            };
            assert_eq!(events, expected, "{id} {direct}");
            assert_eq!(p.usage.counted_skill_uses, 1);
            assert_eq!(cubes, i32::from(id == 51));
        }
    }
    Ok(())
}
