//! 只用一个牵引来源，进入实际职业状态后走客户端房间更新，隔离怪物自主移动和攻击受击。
use super::*;
use dnf_game::character::StateRequest;
use dnf_game::jobs::priest::{CNPriest, PriestState};

/// 复用洛兰、队伍与蓝拳装备夹具。采样期间队员保持待机，只改变蓝拳状态及朝向。
#[test]
fn monk_room_pull() -> Result<()> {
    let mut assets = monk_apparition::assets()?;
    for (skill, mastery) in [(4, 0), (78, 10), (78, 0)] {
        let mut skills = vec![[skill, 1]];
        if mastery > 0 {
            skills.push([14, mastery]);
        }
        let worlds = monk_apparition::pair(&mut assets, 35300, &skills)?;
        for ((mut room, mut local), right) in worlds.into_iter().zip([true, false]) {
            let ready = |room: &DungeonScene, local: &ActiveCharacter| {
                room.combat
                    .battle
                    .needs_pull_targets([&local.player, &room.others[0].active.player].into_iter())
            };
            assert!(!ready(&room, &local));
            let before = room.combat.battle.monsters[0].position();
            let [x, y, _] = before;
            let owner = if local.actor_id == 9 {
                &mut local.player
            } else {
                &mut room.others[0].active.player
            };
            assert!(room.combat.battle.apcs.is_empty());
            assert!(
                owner
                    .runtime
                    .teleport(room.world.collision_map(), [x, y, 0])
            );
            owner.runtime.resources.facing = if right {
                MovementDirection::Right
            } else {
                MovementDirection::Left
            };
            owner.runtime.resources.motions.setCarryWeapon(false);
            owner.runtime.refresh_availability(&CNPriest)?;
            let state = CharacterState::for_job(if skill == 4 {
                PriestState::HurricaneRoll
            } else {
                PriestState::MachineGunJab
            });
            owner.receive_state(&StateRequest {
                state,
                arguments: vec![0],
                priority: 1,
                sent: true,
            })?;
            assert_eq!(GetState(&owner.runtime.action), state);
            let enabled = skill == 4 || mastery > 0;
            assert_eq!(ready(&room, &local), enabled);
            let ally = if right {
                room.others[0].active.player.runtime.position()
            } else {
                local.player.runtime.position()
            };
            let mut trace = vec![before];
            for now in [120, 160, 220] {
                local.player.runtime.resources.now_ms = now;
                room.others[0].active.player.runtime.resources.now_ms = now;
                room.update_auras(&mut local, &assets.pvf, now)?;
                trace.push(room.combat.battle.monsters[0].position());
            }
            assert_eq!(trace[1], before);
            for pair in trace.windows(2).skip(1) {
                let dx = pair[1][0] - pair[0][0];
                assert_eq!(
                    dx.signum(),
                    if !enabled {
                        0
                    } else if right {
                        1
                    } else {
                        -1
                    }
                );
                assert_eq!(pair[1][1..], before[1..]);
            }
            let peer = &room.others[0].active.player;
            assert_eq!(
                if right { peer } else { &local.player }.runtime.position(),
                ally
            );
            assert!(!local.player.objects.hold_targets.is_empty());
            assert!(std::sync::Arc::ptr_eq(
                &local.player.objects.hold_targets,
                &peer.objects.hold_targets,
            ));
            let caster = if right {
                &mut local.player
            } else {
                &mut room.others[0].active.player
            };
            // 本机走自然动作结束的站立通知，对端走清理旧房间目标的入口。
            if right {
                caster.receive_state(&StateRequest {
                    state: CharacterState::Standing,
                    arguments: vec![],
                    priority: 0,
                    sent: true,
                })?;
            } else {
                caster.leave_room_objects(220)?;
            }
            assert!(!ready(&room, &local));
            room.update_auras(&mut local, &assets.pvf, 240)?;
            assert_eq!(room.combat.battle.monsters[0].position(), trace[3]);
        }
    }
    Ok(())
}
