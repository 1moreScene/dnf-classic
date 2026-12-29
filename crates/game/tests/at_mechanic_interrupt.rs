//! 机械之心的状态中断、锁定层、视角与新房间。只经公开的职业和物件入口观察。
use anyhow::{Result, ensure};
use dnf_game::{
    character::{StateRequest, movement::MovementDirection, state::CharacterState},
    input::BindingInputContext,
    jobs::player::PlayerCharacter,
};
use dnf_pvf::Archive;

/// 真实输入 79→96。分别在施法和锁定阶段受击、死亡或切房，确认没有待发的 15。
#[test]
fn at_mechanic_interrupt() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for phase in [0, 1] {
        for branch in 0..3 {
            let id = [0x111, 13];
            let mut p = PlayerCharacter::load_job(&a, 5, [500., 300., 0.], 0, 0, 60, 3)?;
            p.runtime.network_identity = Some(id);
            p.runtime.resources.facing = if phase == 0 {
                MovementDirection::Right
            } else {
                MovementDirection::Left
            };
            p.runtime.controlling = true;
            p.runtime.physics.locally_controlled = true;
            p.skill_environment.network_identity = Some(id);
            p.install_skills(&a, &[[79, 7], [80, 7], [81, 7], [95, 1], [96, 1]])?;
            p.skill_environment
                .inventory
                .observe(&dnf_protocol::inventory::Item {
                    slot: 169,
                    id: 3037,
                    additional: 5,
                    ..Default::default()
                });
            p.objects.install_scene(id, false, [].into());
            let mut keys = BindingInputContext::default();
            p.runtime.skill_input.entries[0] = Some(79);
            p.runtime.skill_input.entries[1] = Some(96);
            let mut interrupted = false;
            for now in (0..=12500).step_by(20) {
                let b = &mut p.skill_environment.bindings;
                keys.primary.set_key(b.shortcuts[0], now == 20);
                keys.primary.set_key(b.shortcuts[1], now == 1800);
                let held = b.sample(&mut keys, &mut p.runtime, true);
                p.update(now, &held, None)?;
                p.apply_local_notifications()?;
                if !interrupted
                    && if phase == 0 {
                        now == 2000
                    } else {
                        p.objects
                            .effects
                            .iter()
                            .any(|e| e.path.ends_with("/lockoncursor1.ani"))
                    }
                {
                    ensure!(
                        matches!(p.runtime.action.state, CharacterState::JobSpecific(43)),
                        "{phase} {branch} {:?}",
                        p.runtime.action.state
                    );
                    assert_eq!(p.needs_aim_bounds(), phase != 0);
                    match branch {
                        0 => p.receive_state(&StateRequest {
                            state: CharacterState::Damage,
                            arguments: vec![4, 2, 0, 0, 0],
                            priority: 0,
                            sent: true,
                        })?,
                        1 => {
                            p.runtime.hp.dead = true;
                            p.runtime.hp.value = 0;
                            p.receive_state(&StateRequest {
                                state: CharacterState::Dead,
                                arguments: vec![0],
                                priority: 3,
                                sent: false,
                            })?;
                        }
                        _ => {
                            p.leave_room_objects(now)?;
                            p.place_in_scene(23, now, [280, 220])?;
                            assert!(p.objects.instances.is_empty());
                        }
                    }
                    interrupted = true;
                }
                if interrupted {
                    assert!(!p.needs_aim_bounds());
                    assert!(
                        !p.objects
                            .effects
                            .iter()
                            .any(|e| e.path.contains("/g0/lockon"))
                    );
                    assert!(
                        !p.effects
                            .animations
                            .iter()
                            .any(|e| e.path.contains("/g0/lockon"))
                    );
                    assert!(p.g0_mark_layers().next().is_none());
                    assert!(
                        !p.objects
                            .instances
                            .iter()
                            .any(|o| matches!(o.definition.index, 22269 | 22271 | 22272))
                    );
                }
            }
            assert!(interrupted);
        }
    }
    Ok(())
}
