//! 6203 实际摆放与塔内登记的 CNThiefHakudo。
use super::*;
use crate::character::active_status::ActiveStatus;

/// 反击只在前三次于原地建立法阵。两席分别消费 05、15h 和 16h，仍可第四次跨过目标。
#[test]
fn hakudo_counter_peer() -> Result<()> {
    let (pvf, room, mut host, group) = placement_fixture(6203, 2, 52)?;
    let (_, _, mut peer, _) = placement_fixture(6203, 2, 52)?;
    let map = &room.collision;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let pos = host.monsters[0].position();
    let mut local = actor(&pvf, 11, [pos[0] + 60, pos[1], 0])?;
    let mut remote = actor(&pvf, 22, [pos[0] + 200, pos[1], 0])?;
    let mut scene = Default::default();
    let attack = AttackInfo {
        damage_reaction: 1,
        ..Default::default()
    };
    for m in [&mut host.monsters[0], &mut peer.monsters[0]] {
        assert_eq!(m.info.monster_index, 50084);
        m.set_master(Some(11), 0);
        m.advance_counter();
    }
    for round in 0..4 {
        let start = round * 4000;
        let m = &mut host.monsters[0];
        m.set_attack_position(pos);
        m.switch(State::Waiting, start)?;
        assert!(m.counter_on_hit(&attack, false, start, || 29)?);
        assert_eq!(m.state_packet().arguments, [3]);
        let other = &mut peer.monsters[0];
        other.set_attack_position(pos);
        assert!(other.receive(map, ObjectMessage::State(m.state_packet()))?);
        m.advance_hakudo(&mut local, &[&remote], map, true, start, &mut vec![])?;
        other.advance_hakudo(&mut remote, &[&local], map, false, start, &mut vec![])?;
        assert_eq!(m.position(), [pos[0] + 250, pos[1], 0]);
        assert!(m.right);
        assert_eq!(other.position(), pos);
        assert!(other.act_summons.is_empty());
        assert_eq!(m.act_summons.len(), usize::from(round < 3));
        for ms in [600, 601] {
            m.advance_hakudo(&mut local, &[&remote], map, true, start + ms, &mut vec![])?;
            assert_eq!(m.state_packet().arguments, [if ms == 600 { 3 } else { 0 }]);
            assert_eq!(m.super_armor(), ms > 600);
        }
        m.switch(State::Waiting, start + 602)?;
        assert!(!m.super_armor());
        for now in (start..=start + 3000).step_by(20) {
            host.resolve_monster_summons(&pvf, map, &mut local, &mut scene, now)?;
            for msg in std::mem::take(&mut host.summons.created) {
                match msg.opcode {
                    CREATE_PASSIVE_OBJECT => {
                        let (p, data) = SummonCircleData::decode(&msg.body)?;
                        assert_eq!(data.index, 1073);
                        assert_eq!(p.position.map(i32::from), pos);
                        assert!(!peer.receive_monster_circle(&pvf, 22, &p, data, now)?);
                        assert!(peer.receive_monster_circle(&pvf, 11, &p, data, now)?);
                        assert!(!peer.receive_monster_circle(&pvf, 11, &p, data, now)?);
                    }
                    SUMMON_MONSTER => {
                        let packet = SummonPacket::decode_body(&msg.body)?;
                        assert_eq!(packet.monsters[0].index, 1073);
                        assert!(peer.receive_summon(&pvf, map, &local, packet.clone(), now)?);
                        assert!(!peer.receive_summon(&pvf, map, &local, packet, now)?);
                    }
                    DESTROY_OBJECT => {
                        assert!(peer.remove_monster_circle(
                            11,
                            DestroyObjectPacket::decode_body(&msg.body)?.0
                        ))
                    }
                    _ => {}
                }
            }
        }
        for b in [&host, &peer] {
            assert_eq!(b.monsters.len(), 2 + round.min(2) as usize);
            assert!(b.monster_circles().is_empty());
            assert_eq!(b.monsters[1].source(), Some(b.monsters[0].identity()));
        }
    }
    Ok(())
}

/// 变犬使用独立的站立和移动动作、同一来源的两项速度光环和原四列灼伤。检查到期与提前解除。
#[test]
fn hakudo_dog_lifecycle() -> Result<()> {
    let (pvf, room, battle, _) = placement_fixture(6203, 2, 52)?;
    let maps = MapCatalog::load(&pvf)?;
    let mut player = actor(&pvf, 11, [400, 300, 0])?;
    for id in [50084, 50505] {
        let mut m = super::native_behavior::native_monster(
            &pvf,
            &maps,
            &room,
            &battle.monsters[0].info,
            id,
        )?;
        for (start, hit) in [(0, true), (4000, false)] {
            m.switch(State::Attack(m.data.attack_slot(4).unwrap()), start)?;
            m.advance_hakudo(&mut player, &[], &room.collision, true, start, &mut vec![])?;
            assert!(m.attack_body().body.ends_with("/dogstay.ani"));
            m.switch(State::Moving, start + 1)?;
            assert!(m.attack_body().body.ends_with("/dogmove.ani"));
            assert_eq!(m.data.skills[m.installed_attack.unwrap()].index, 4);
            let mut changes = vec![];
            m.advance_native_appendages(start + 1, &[], &mut changes);
            assert_eq!(
                changes
                    .iter()
                    .map(|(t, c)| (*t, c.kind, c.percent, c.value))
                    .collect::<Vec<_>>(),
                [
                    (m.identity(), 11, true, 150.),
                    (m.identity(), 10, true, 100.)
                ]
            );
            let status = &m
                .statuses
                .as_ref()
                .unwrap()
                .get(ActiveStatus::Burn)
                .instances[0];
            assert_eq!((status.level, status.duration), (30, 3000));
            assert_eq!(status.parameters, [0, 200, 0, 500]);
            if hit {
                m.hit_hakudo(&mut player, true, start + 50)?;
                assert!(!m.statuses.as_ref().unwrap().has(ActiveStatus::Burn));
                assert_eq!(m.statuses.as_ref().unwrap().outgoing.len(), 1);
            } else {
                m.advance_equipment(start + 100, true)?;
                // 5280AA 的抗性分支保留状态计时，受击主动解除另走上面的分支。
                assert!(m.statuses.as_ref().unwrap().has(ActiveStatus::Burn));
                m.advance_equipment(start + 3000, true)?;
                assert!(!m.statuses.as_ref().unwrap().has(ActiveStatus::Burn));
                m.advance_hakudo(
                    &mut player,
                    &[],
                    &room.collision,
                    true,
                    start + 3000,
                    &mut vec![],
                )?;
                assert!(m.hakudo_dog());
                m.advance_hakudo(
                    &mut player,
                    &[],
                    &room.collision,
                    true,
                    start + 3001,
                    &mut vec![],
                )?;
            }
            assert!(!m.hakudo_dog());
            assert!(!m.attack_body().body.contains("/dog"));
            changes.clear();
            m.advance_native_appendages(start + 3002, &[], &mut changes);
            assert!(changes.is_empty());
        }
    }
    Ok(())
}

/// 保持原槽四的选招距离。自然进入犬形移动后让玩家走进攻击框，检查同一套判交。
#[test]
fn hakudo_natural_transform() -> Result<()> {
    let (pvf, room, mut host, _) = placement_fixture(6203, 2, 52)?;
    host.install_control(11, None, 0);
    let pos = host.monsters[0].position();
    let mut local = actor(&pvf, 11, [pos[0] + 230, pos[1], 0])?;
    let mut moving = false;
    for now in (0..60000).step_by(50) {
        let m = &mut host.monsters[0];
        if !m.hakudo_dog() {
            m.set_attack_position(pos);
        } else if m.state == State::Moving {
            assert!(m.attack_body().body.ends_with("/dogmove.ani"));
            assert_eq!(m.data.skills[m.installed_attack.unwrap()].index, 4);
            moving = true;
            let [x, y, _] = m.position();
            local.runtime.physics.axes[0].position = (x + if m.right { 35 } else { -35 }) as f32;
            local.runtime.physics.axes[1].position = y as f32;
        }
        local.update(now, &Default::default(), Some(&room.collision))?;
        let hp = local.runtime.hp.value;
        host.update(&mut local, &room.collision, now, &[])?;
        let m = &host.monsters[0];
        if moving && m.hakudo_dog() && (local.runtime.hp.value < hp || m.consumed) {
            return Ok(());
        }
    }
    anyhow::bail!("6203 犬形移动 {moving}，未检测到接触")
}
