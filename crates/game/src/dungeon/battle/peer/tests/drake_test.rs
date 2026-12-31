//! 原 MAP 5424 和两份 MOB。只手动指定首个攻击槽，所有帧、物件和召唤走战斗循环。
use super::*;
use crate::character::active_status::ActiveStatus;
/// 检查不移动的龙头、每个技能的阶段和落地物件。
#[test]
fn drake_actions() -> Result<()> {
    for slot in [0, 2, 3, 4, 1] {
        let (pvf, room, mut battle, _) = placement_fixture(5424, 3, 47)?;
        battle.install_control(11, None, 0);
        let point = [500, 202, 0];
        let mut local = actor(&pvf, 11, point)?;
        local.objects.install_scene(
            [0x111, 11],
            false,
            Arc::from([super::candidate_test::character(11, 0, point)]),
        );
        let mut scene = crate::particle_scene::ParticleScene::default();
        let m = &mut battle.monsters[0];
        assert_eq!(m.info.monster_index, 1010);
        assert!(!m.right);
        let anchor = m.position();
        let i = m.data.attack_slot(slot).unwrap();
        m.switch(State::Attack(i), 0)?;
        let mut seen = std::collections::BTreeMap::new();
        let mut extra = Vec::new();
        let mut stunned = false;
        let mut n = 0;
        let mut bite = false;
        let mut command = false;
        let mut wait = false;
        let mut breath = false;
        for now in (0..=27000).step_by(20) {
            local.runtime.resources.now_ms = now;
            battle.update(&mut local, &room.collision, now, &[])?;
            battle.resolve_monster_summons(&pvf, &room.collision, &mut local, &mut scene, now)?;
            battle.resolve_zealots(&pvf, &room.collision, &mut local, now)?;
            let m = &battle.monsters[0];
            assert_eq!(m.position(), anchor);
            bite |= m
                .animation
                .current_frame()
                .is_some_and(|f| !f.attack_boxes.is_empty());
            command |= m.state == State::Ritual(Ritual::DrakeCommand);
            wait |= m.state == State::Ritual(Ritual::DrakeWait);
            if slot == 1 && wait && matches!(m.state,State::Attack(k) if m.data.skills[k].index==4)
            {
                break;
            }
            if slot == 2
                && let Some(o) = m
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.definition.index == 30395)
            {
                if now < 1500 {
                    assert!(!o.attack_enabled);
                }
                breath |= o.attack_enabled && !o.attack_boxes().is_empty();
            }
            assert!(!m.right);
            if let Some(e) = m.attack_motion.extra
                && extra.last() != Some(&e)
            {
                extra.push(e);
            }
            for monster in &battle.monsters {
                for o in &monster.objects.instances {
                    seen.insert((monster.identity(), o.id), o.definition.index);
                }
            }
            stunned |= local.runtime.has_active_status(ActiveStatus::Stun);
            n = n.max(battle.monsters.len() - 1);
            if slot != 1 && !matches!(m.state,State::Attack(j) if j==i) {
                break;
            }
        }
        let count = |index: u32| seen.values().filter(|v| **v == index).count();
        match slot {
            0 => assert!(bite),
            1 => {
                assert!(command && wait && stunned);
                assert_eq!((n, count(30512)), (10, 10));
                assert!(
                    !local
                        .objects
                        .instances
                        .iter()
                        .any(|o| o.definition.index == 30396)
                );
                assert!(
                    matches!(battle.monsters[0].state,State::Attack(k) if battle.monsters[0].data.skills[k].index==4)
                );
            }
            2 => {
                assert_eq!(extra, [0, 1]);
                assert_eq!(count(30395), 1);
                assert!(breath);
            }
            3 | 4 => {
                let total = if slot == 3 { 3 } else { 9 };
                assert_eq!((count(30511), count(30548)), (total, total));
                assert!(
                    !battle.monsters[0]
                        .objects
                        .instances
                        .iter()
                        .any(|o| !o.dead && o.definition.index == 30511)
                );
            }
            _ => unreachable!(),
        }
    }
    Ok(())
}
/// 未接到献祭命令的祭品由角色击杀，只有该角色得到减速。
#[test]
fn drake_offering_slow() -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(5424, 3, 47)?;
    battle.install_control(11, None, 0);
    let player = actor(&pvf, 11, [480, 202, 0])?;
    let mut player = kill_offering(&pvf, &room, &mut battle, player)?;
    assert_eq!(
        player
            .objects
            .instances
            .iter()
            .filter(|o| o.definition.index == 30396)
            .count(),
        1
    );
    assert!(
        player
            .runtime
            .common_skills
            .changes()
            .any(|c| c.kind == 11 && !c.percent && c.value == -50.)
    );
    player.objects.advance_on_map(
        17000,
        player.runtime.position(),
        true,
        Some(&room.collision),
    )?;
    assert!(
        !player
            .objects
            .instances
            .iter()
            .any(|o| !o.dead && o.definition.index == 30396)
    );
    Ok(())
}

/// 从攻击槽生成祭品，走同一伤害回调、死亡动作和物件创建。
fn kill_offering(
    pvf: &Archive,
    room: &Room,
    battle: &mut Battle,
    mut player: PlayerCharacter,
) -> Result<PlayerCharacter> {
    player.objects.install_scene(
        [0x111, 11],
        false,
        Arc::from([super::candidate_test::character(11, 0, player.runtime.position())]),
    );
    let mut scene = crate::particle_scene::ParticleScene::default();
    let m = &mut battle.monsters[0];
    m.switch(State::Attack(m.data.attack_slot(1).unwrap()), 0)?;
    let mut killed = false;
    for now in (0..=6000).step_by(20) {
        player.runtime.resources.now_ms = now;
        battle.update(&mut player, &room.collision, now, &[])?;
        battle.resolve_monster_summons(pvf, &room.collision, &mut player, &mut scene, now)?;
        battle.resolve_zealots(pvf, &room.collision, &mut player, now)?;
        if !killed
            && let Some(child) = battle.monsters.get_mut(1)
            && child.master() == Some(11)
        {
            assert_eq!(
                (child.info.monster_index, child.info.monster_level),
                (1011, 35)
            );
            // 走真实 13 的受体回调，普通低伤攻击也应触发祭品独立的死亡动作。
            let attack = AttackInfo::from_script(b"[attack enemy] 1 [damage] 1")?;
            player.runtime.resources.install_attack(Some(&attack));
            let [x, y, z] = child.position();
            let contact = crate::collision::CollisionBox::from_bounds([x, y, z, 10, 10, 10]);
            let packet = crate::global::network::SendHitObjectPacketWithNoStuck(
                &mut player,
                [0x111, 11],
                child.identity(),
                contact,
            );
            killed = child.receive_attack(
                &mut player,
                &packet,
                true,
                &battle.rules,
                &mut battle.effects,
                None,
            )?;
            assert_eq!(child.hp, 0);
            assert!(
                child
                    .objects
                    .effects
                    .iter()
                    .any(|e| e.path.ends_with("/die.ani"))
            );
        }
    }
    assert!(killed);
    Ok(player)
}

/// 让蓝拳本人实际击杀祭品，再在同一个有祭品的战场切换到观察席重放其 15h。
#[test]
fn monk_drake_order_peer() -> Result<()> {
    use crate::character::equipment_effects::StatusProjection;
    use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, StationaryObjectPacket};
    let (pvf, room, mut battle, group) = placement_fixture(5424, 3, 47)?;
    battle.install_control(11, Some(group.clone()), 0);
    battle.monsters[0].set_master(Some(11), 0);
    let monk = |remote: bool| -> Result<PlayerCharacter> {
        let mut p = PlayerCharacter::load_job(&pvf, 4, [480., 202., 0.], 2, 0, 60, 2)?;
        p.install_skills(&pvf, &[[14, 10]])?;
        p.runtime.network_identity = Some([0x111, 11]);
        p.runtime.controlling = !remote;
        p.runtime.physics.locally_controlled = !remote;
        p.runtime.damage.clock = || 0;
        Ok(p)
    };
    let mut local = kill_offering(&pvf, &room, &mut battle, monk(false)?)?;
    let mut remote = monk(true)?;
    remote.objects.install_scene(
        [0x111, 11],
        true,
        Arc::from([super::candidate_test::character(11, 0, remote.runtime.position())]),
    );
    let packets: Vec<_> = local
        .objects
        .take_messages()
        .into_iter()
        .filter(|m| m.opcode == CREATE_PASSIVE_OBJECT)
        .filter_map(|m| StationaryObjectPacket::<0>::decode_body(&m.body).ok())
        .filter(|p| p.index == 30396)
        .collect();
    assert_eq!(packets.len(), 1);
    let packet = &packets[0];
    assert!(!battle.receive_drake_slow(11, &mut remote, packet, 6000)?);
    battle.install_control(22, Some(group), 6000);
    let mut wrong = actor(&pvf, 22, [500, 202, 0])?;
    assert!(!battle.receive_drake_slow(11, &mut wrong, packet, 6000)?);
    assert!(battle.receive_drake_slow(11, &mut remote, packet, 6000)?);
    assert!(remote.objects.take_messages().is_empty());
    for mut p in [local, remote] {
        let mut projection = StatusProjection::default();
        // 原 4C94B0 的两个截断结果由 test_monk_order.py 在独立映像核对。
        for expected in [779, 780] {
            assert!(projection.sync_actor_sources(&mut p, Some(vec![]))?);
            p.on_attributes_changed(true, false)?;
            assert_eq!(p.runtime.resources.attributes.movement_speed, expected);
            assert_eq!(p.runtime.attributes.action_speed("[move speed]")?, expected);
            assert!(!projection.sync_actor_sources(&mut p, None)?);
            p.install_skills(&pvf, &[[14, 10]])?;
        }
    }
    Ok(())
}

/// 用实际 05、1A、15 包回放九连锁链，重放同一创建包必须拒绝。
#[test]
fn drake_chain_peer() -> Result<()> {
    use dnf_protocol::peer::{
        CHANGE_SKILL_EFFECT, CREATE_PASSIVE_OBJECT, ParticleMovement, PassiveObjectPacket,
        SkillEffectPacket, StationaryObjectPacket,
    };
    let (pvf, room, mut host, group) = placement_fixture(5424, 3, 47)?;
    let (_, _, mut peer, _) = placement_fixture(5424, 3, 47)?;
    host.install_control(11, Some(group.clone()), 0);
    peer.install_control(22, Some(group), 0);
    host.monsters[0].set_master(Some(11), 0);
    peer.monsters[0].set_master(Some(11), 0);
    let mut local = actor(&pvf, 11, [400, 202, 0])?;
    let mut remote = actor(&pvf, 22, [460, 202, 0])?;
    let m = &mut host.monsters[0];
    m.switch(State::Attack(m.data.attack_slot(4).unwrap()), 0)?;
    let mut n = [0; 3];
    for now in (0..=4500).step_by(20) {
        host.update(&mut local, &room.collision, now, &[&remote])?;
        peer.update(&mut remote, &room.collision, now, &[&local])?;
        let mut out = Vec::new();
        host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        for msg in transfer(0, out)? {
            match msg.opcode {
                MOTION | SET_STATE | SET_HP => {
                    let packet =
                        ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| peer.motion(id))?
                            .unwrap();
                    assert!(peer.receive_object(11, packet, &room.collision)?);
                }
                CHANGE_SKILL_EFFECT => {
                    let p = SkillEffectPacket::<36>::decode_body(&msg.body)?;
                    assert!(!peer.receive_drake_points(22, &p));
                    assert!(peer.receive_drake_points(11, &p));
                    assert!(!peer.receive_drake_points(11, &p));
                    n[0] += 1;
                }
                CREATE_PASSIVE_OBJECT => {
                    if let Ok(p) =
                        PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)
                    {
                        assert_eq!(peer.receive_drake_chain(11, &p, now)?, Some(true));
                        assert_eq!(peer.receive_drake_chain(11, &p, now)?, Some(false));
                        n[1] += 1;
                    } else {
                        let p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                        assert_eq!(peer.receive_drake_object(11, &p, now)?, Some(true));
                        assert_eq!(peer.receive_drake_object(11, &p, now)?, Some(false));
                        n[2] += 1;
                    }
                }
                _ => {}
            }
        }
        assert!(!peer.monsters[0].right);
    }
    assert_eq!(n, [1, 9, 9]);
    Ok(())
}
