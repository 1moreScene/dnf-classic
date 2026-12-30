//! 763622 和 763917 的两个直击开关。洛兰地图双角色，复用决斗场和 APC 的交点分派。
use super::*;
use crate::actor_hit::{HitTiming, accept_direct_hit, attempt_player_hit};
use dnf_game::{
    character::{StateRequest, state::CharacterState},
    collision::CollisionBox,
    combat::character_hit::HitCharacter,
    jobs::{player::PlayerCharacter, priest::PriestState},
};
use dnf_protocol::peer::HitPacket;

/// 和收到的 05 一样从角色状态入口进星落打。
fn phase(player: &mut PlayerCharacter, arguments: Vec<i32>) -> Result<()> {
    player.receive_state(&StateRequest {
        state: CharacterState::for_job(PriestState::HomeRun),
        arguments,
        priority: 4,
        sent: true,
    })
}

/// 13 的发包资格与一般攻击框走同一入口，传入 None 时验证受击席普通反查。
fn dispatch(
    source: &mut PlayerCharacter,
    target: &mut PlayerCharacter,
    point: Option<CollisionBox>,
) -> Result<Option<HitPacket>> {
    let mut clock = source.runtime.damage.clock;
    attempt_player_hit(
        source,
        target,
        None,
        point,
        [0, 1],
        HitTiming {
            last_hit: None,
            last_stuck: &mut -1,
            clock: &mut clock,
        },
    )
}

/// 角色关闭自动攻击与受击后，只有唯一受体的 +308 能决定直击发送。检查两段之间重新开启及重放。
#[test]
fn exorcist_home_run_player_contact() -> Result<()> {
    let mut a = exorcist_assets()?;
    let load = |a: &Assets, seat| -> Result<(Character, CharacterDetails)> {
        let (c, mut d) = exorcist(a, seat, 35001)?;
        if seat == 9 {
            d.skills = vec![[41, 1]];
        }
        Ok((c, d))
    };
    let (mut room, mut owner) = party_with_loadout(&mut a, 9, 1, load)?;
    let (mut peer, mut other) = party_with_loadout(&mut a, 10, 1, load)?;
    let target = other.player.runtime.network_identity.unwrap();
    let key = u32::from(target[0]) << 16 | u32::from(target[1]);
    let neighbor = [target[0], target[1] + 1];
    let (actor, copy) = (&mut owner.player, &mut peer.others[0].active.player);
    let (victim, remote) = (&mut room.others[0].active.player, &mut other.player);
    let map = room.world.collision_map();
    for p in [&mut *actor, &mut *copy, &mut *victim, &mut *remote] {
        p.update(100, &Default::default(), None)?;
        p.apply_local_notifications()?;
        p.runtime.regeneration_scene.pvp_elapsed_ms = Some(0);
    }
    for (p, t) in [(&mut *actor, &mut *victim), (&mut *copy, &mut *remote)] {
        phase(p, vec![0])?;
        p.contact(t, CollisionBox::from_bounds([320, 100, 60, 1, 1, 1]))?;
        if p.runtime.controlling {
            p.apply_local_notifications()?;
        } else {
            phase(p, vec![1, key as i32, 0])?;
        }
        assert_eq!(p.grab_target(), Some(key));
        assert!(!p.runtime.attack_enabled && !p.runtime.hit_enabled);
        assert!(p.home_run_confirmation(neighbor));
        assert_eq!(p.direct_hit_flags(), [true, false]);
    }
    for finish in [false, true] {
        if finish {
            for p in [&mut *actor, &mut *copy] {
                phase(p, vec![2, 0])?;
                assert!(p.runtime.attack_enabled && p.runtime.hit_enabled);
                assert!(!p.home_run_confirmation(neighbor));
            }
        }
        let mut point = None;
        let start = actor.runtime.resources.now_ms;
        for now in (start + 10..=start + 1500).step_by(10) {
            actor.update(now, &Default::default(), None)?;
            copy.update(now, &Default::default(), None)?;
            point = actor.sync_target_with(victim, key, map, None)?;
            assert!(
                copy.sync_target_with(remote, key, peer.world.collision_map(), None)?
                    .is_none()
            );
            if point.is_some() {
                break;
            }
        }
        assert!(point.is_some());
        assert!(actor.home_run_confirmation(target));
        assert!(copy.home_run_confirmation(target));
        assert!(dispatch(copy, remote, None)?.is_none());
        let now = actor.runtime.resources.now_ms;
        for (enabled, kind) in [(false, 1), (true, 2)] {
            victim.runtime.hit_enabled = enabled;
            victim
                .runtime
                .resources
                .motions
                .set_damage_type_override(Some(kind), now)?;
            assert!(dispatch(actor, victim, point)?.is_none());
        }
        victim
            .runtime
            .resources
            .motions
            .set_damage_type_override(Some(1), now)?;
        let hit = dispatch(actor, victim, point)?.expect("星落打直击缺少 13");
        assert_eq!(hit.target, target);
        assert!(!hit.stuck);
        let mut wrong = hit.clone();
        wrong.stuck = true;
        assert!(!accept_direct_hit(copy, remote, &wrong)?);
        wrong.stuck = false;
        wrong.target = neighbor;
        assert!(!accept_direct_hit(copy, remote, &wrong)?);
        remote.runtime.hit_enabled = false;
        assert!(!accept_direct_hit(copy, remote, &hit)?);
        remote.runtime.hit_enabled = true;
        if finish {
            // 末击解除跟随后，用 APC 与玩家共用的真实收件路径检查 13 的一次性消费。
            for count in [1, 0] {
                let hits = crate::dungeon::apc::contacts(
                    None,
                    copy,
                    remote,
                    &other.rules,
                    &mut None,
                    &mut -1,
                    None,
                    Some(&hit),
                    now,
                    &mut peer.combat.battle.effects,
                )?;
                assert_eq!(hits.len(), count);
            }
        } else {
            assert!(accept_direct_hit(copy, remote, &hit)?);
        }
        assert!(!accept_direct_hit(copy, remote, &hit)?);
        assert!(
            copy.sync_target_with(remote, key, peer.world.collision_map(), None)?
                .is_none()
        );
    }
    Ok(())
}
