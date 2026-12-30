//! 31010 直接放置 CNYoungSpider，和 819 破裂后调用同一怪物工厂。
use super::*;
use crate::character::state::CharacterState;

/// 不强制攻击槽。站立 ANI 自带攻击框，角色进入九后按实际按键缩短附着，直至抛开。
#[test]
fn underfoot_young_spider_contact() -> Result<()> {
    let mut ends = vec![];
    for shake in [false, true] {
        let (pvf, room, mut battle, _) = placement_fixture(31010, 0, 38)?;
        battle.install_control(11, None, 0);
        let m = &mut battle.monsters[0];
        assert!(m.attaches_on_contact());
        let mut player = actor(&pvf, 11, m.position())?;
        player
            .runtime
            .attributes
            .set_base("[stuck resistance]", -100000)?;
        player.runtime.attributes.set_base("[hp max]", 1000000)?;
        player.runtime.assign_hp(1000000, true);
        let mut held = false;
        let mut released = false;
        for now in (0..=3000).step_by(10) {
            player.update(now, &Default::default(), Some(&room.collision))?;
            battle.update(&mut player, &room.collision, now, &[])?;
            let hold = battle.monster_hold([0x111, 11]);
            let m = &mut battle.monsters[0];
            // 7EF430 只在附着期间拒绝 +42C，退出后的同一状态槽必须恢复。
            if (hold.is_some() && !held) || (hold.is_none() && held && !released) {
                use crate::character::active_status::{ActiveStatus, ActiveStatusSource};
                let stun = crate::attack::AttackActiveStatus {
                    status: ActiveStatus::Stun as i32,
                    level: 40,
                    duration: 2000,
                    ..Default::default()
                };
                let source = ActiveStatusSource::character(&player.runtime)?;
                let states = m.monster_statuses(&player.runtime.resources.statuses);
                assert_eq!(
                    states.set_monster(ActiveStatus::Stun, &stun, source, now)?,
                    hold.is_none()
                );
            }
            if player
                .runtime
                .update_body_hold(hold, &room.collision, hold.is_some(), false, None)
            {
                player.apply_notifications(None)?;
            }
            if hold.is_some() {
                assert_eq!(m.state_packet().state, 17);
                assert_eq!(m.state_packet().arguments, [0x111, 11]);
                assert_eq!(player.runtime.action.state, CharacterState::Down);
                assert!(player.runtime.resources.statuses.accepts_shake());
                if shake {
                    player.runtime.resources.statuses.shake();
                }
                held = true;
            } else if held && !released {
                assert_eq!(m.state_packet().state, 18);
                assert_eq!(player.runtime.action.state, CharacterState::Damage);
                assert!(!player.runtime.resources.statuses.accepts_shake());
                ends.push(now);
                released = true;
            }
            if m.hp <= 0 {
                break;
            }
        }
        assert!(
            held && released,
            "state={:?} hp={} target={:?}",
            battle.monsters[0].state,
            player.runtime.hp.value,
            player.runtime.action.state
        );
        assert!(player.runtime.hp.value < 1000000, "幼蜘蛛附着未造成伤害，挣脱 {shake}，结束 {ends:?}");
        assert_eq!(battle.monsters[0].hp, 0, "幼蜘蛛松开后未死亡，挣脱 {shake}，结束 {ends:?}，状态 {:?}", battle.monsters[0].state);
    }
    assert!(ends[0] > ends[1], "{ends:?}");
    Ok(())
}

/// 第一席负责碰撞和附着，第二席负责自己被击中的生命与动作，伪造来源和重放不得重复扣血。
#[test]
fn underfoot_young_spider_peer() -> Result<()> {
    let (pvf, room, mut host, party) = placement_fixture(31010, 0, 45)?;
    let (_, _, mut peer, _) = placement_fixture(31010, 0, 45)?;
    host.install_control(11, Some(party), 0);
    peer.install_control(22, Some(party), 0);
    let map = &room.collision;
    let [x, y, z] = host.monsters[0].position();
    let mut local = actor(&pvf, 11, [x + 300, y, z])?;
    let mut victim = actor(&pvf, 22, [x, y, z])?;
    victim
        .runtime
        .attributes
        .set_base("[stuck resistance]", -100000)?;
    victim.runtime.attributes.set_base("[hp max]", 1000000)?;
    victim.runtime.assign_hp(1000000, true);
    for b in [&mut host, &mut peer] {
        b.monsters[0].set_master(Some(11), 0);
    }
    victim.update(0, &Default::default(), Some(map))?;
    host.update(&mut local, map, 0, &[&victim])?;
    let p = host.hits.first().context("missing body contact")?;
    assert_eq!(p.target, [0x111, 22]);
    assert_eq!(victim.runtime.hp.value, 1000000);
    assert_eq!(
        peer.receive_native_contact(22, p, &mut victim, map, 0)?,
        Some(false)
    );
    assert_eq!(
        peer.receive_native_contact(11, p, &mut victim, map, 0)?,
        Some(true)
    );
    assert_eq!(
        peer.receive_native_contact(11, p, &mut victim, map, 0)?,
        Some(false)
    );
    assert!(victim.runtime.hp.value < 1000000);
    let state = host.monsters[0].state_packet();
    assert_eq!(state.state, 17);
    let mut spoof = state.clone();
    spoof.arguments[1] = 99;
    assert!(!peer.receive_object(11, ObjectMessage::State(spoof), map)?);
    assert!(peer.receive_object(11, ObjectMessage::State(state), map)?);
    peer.update(&mut victim, map, 10, &[&local])?;
    assert!(peer.monster_hold([0x111, 22]).is_some());
    assert!(peer.monster_hold([0x111, 11]).is_none());
    peer.monsters[0].confirm_death()?;
    assert!(peer.monster_hold([0x111, 22]).is_none());
    Ok(())
}

/// 7F11C0 的高度条件独立于两套框的实际相交，空中目标只收到普通接触。
#[test]
fn underfoot_young_spider_air() -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(31010, 0, 38)?;
    battle.install_control(11, None, 0);
    let [x, y, _] = battle.monsters[0].position();
    let mut p = actor(&pvf, 11, [x, y, 1])?;
    p.runtime
        .attributes
        .set_base("[stuck resistance]", -100000)?;
    p.update(0, &Default::default(), Some(&room.collision))?;
    p.runtime.physics.axes[2].position = 1.;
    let before = p.runtime.hp.value;
    battle.update(&mut p, &room.collision, 0, &[])?;
    assert!(p.runtime.hp.value < before);
    assert!(!battle.monsters[0].biting([0x111, 11]));
    Ok(())
}
