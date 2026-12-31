//! 双席洛兰内核对 5D9BDB 的标记受体，保留本机和对端控制者的区别。
use super::*;
use dnf_game::character::movement::MovementDirection;

/// 怪物仅允许当前控制席生成周期附伤，角色仅取本人。注销、死亡和另一名队员均不返回交点。
#[test]
fn summoner_support_controlled_position() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut room, mut local) = equipment::tests::party_room(&mut assets, 9, 0)?;
    let other = &room.others[0].active;
    let battle = &mut room.combat.battle;
    let hero = local
        .player
        .runtime
        .network_identity
        .context("缺少本机身份")?;
    let remote = other
        .player
        .runtime
        .network_identity
        .context("缺少队友身份")?;
    let id = battle.monsters[0].identity();
    assert_eq!(battle.monsters[0].master(), Some(local.actor_id));
    for (right, dx) in [(true, 10), (false, -10)] {
        let m = &mut battle.monsters[0];
        m.right = right;
        let [x, y, z] = m.position();
        let expected = [x + dx, y, z + m.hit_height() / 2];
        assert_eq!(
            battle.controlled_mark_position(Key::Monster(id), &local.player, local.actor_id),
            Some((id, expected))
        );
        assert!(
            battle
                .controlled_mark_position(Key::Monster(id), &other.player, other.actor_id)
                .is_none()
        );
        let r = &mut local.player.runtime;
        r.resources.facing = if right {
            MovementDirection::Right
        } else {
            MovementDirection::Left
        };
        let [x, y, z] = r.position();
        let expected = [x + dx, y, z + r.height / 2];
        assert_eq!(
            battle.controlled_mark_position(Key::Character(hero), &local.player, local.actor_id),
            Some((hero, expected))
        );
        assert!(
            battle
                .controlled_mark_position(Key::Character(remote), &local.player, local.actor_id)
                .is_none()
        );
    }
    local.player.runtime.hp.dead = true;
    assert!(
        battle
            .controlled_mark_position(Key::Character(hero), &local.player, local.actor_id)
            .is_none()
    );
    battle.monsters[0].acknowledged = true;
    assert!(
        battle
            .controlled_mark_position(Key::Monster(id), &local.player, local.actor_id)
            .is_none()
    );
    battle.monsters[0].acknowledged = false;
    battle.monsters[0].hp = 0;
    assert!(
        battle
            .controlled_mark_position(Key::Monster(id), &local.player, local.actor_id)
            .is_none()
    );
    Ok(())
}
