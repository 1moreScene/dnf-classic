//! 动态地火的 15h 身份必须产生一份真实 13h，和角色持有的 MAP 后继分开。
use super::*;
use crate::passive_object::ObjectDefinition;

/// 4FEE06 的友方开关来自实际攻击物件。地火不会打中同根对象，另一只地图怪物保留 211h 归属。
#[test]
fn jungle_plant_friend_death() -> Result<()> {
    for (index, friend) in [
        (30051, false),
        (30052, false),
        (40003, true),
        (40006, true),
        (1070, true),
    ] {
        let (pvf, _, mut battle, party) = placement_fixture(3216, 2, 31)?;
        battle.install_control(11, Some(party), 0);
        let m = &mut battle.monsters[0];
        m.set_master(Some(11), 0);
        let owner = m.identity();
        let pos = m.position();
        let mut local = actor(&pvf, 11, pos)?;
        local.runtime.damage.clock = || 7;
        let def = Arc::new(ObjectDefinition::load(&pvf, index)?);
        assert_eq!(def.attack.as_ref().unwrap().attack_friend, friend);
        m.publish_stationary(
            &mut local,
            &mut battle.summons,
            0,
            true,
            0,
            owner,
            def,
            pos,
            dnf_protocol::peer::ObjectDirection::Neutral,
            20,
            false,
        )?;
        let mut row = m.info.clone();
        row.monster_unique_id += 1;
        let mut twin = Monster::spawn(m.data.clone(), row.clone(), pos, true, 0)?;
        twin.set_master(Some(11), 0);
        twin.animation.advance(0)?;
        twin.hp = 1;
        battle.monsters.push(twin);
        for now in (0..=500).step_by(10) {
            battle.monsters[0].objects.advance(now, pos, true)?;
            let count = battle.monsters[0].objects.instances.len();
            battle.resolve_projectiles(0, count, &mut local, now, true)?;
        }
        assert_eq!(
            battle.hits.len(),
            usize::from(friend),
            "{index} {:?}",
            battle.hits
        );
        // 4C1D5B 跳过即时报告。40003、40006 保留 13h，只有 1070 额外提交一次 14h。
        let reports = battle.monsters[1].take_damage_reports();
        assert_eq!(reports.len(), usize::from(index == 1070), "{index}");
        // 40003、40006 用 [burn]，接触当帧的 HP 和贡献都不提前变化。
        battle.monsters[1].advance_resources(1500, true)?;
        let m = &battle.monsters[1];
        assert_eq!(m.hp, i32::from(!friend), "{index} {:?}", battle.hits);
        if friend {
            assert_eq!(battle.hits[0].target, m.identity());
            assert_eq!(m.killer, Some(u16::MAX));
            let cmd = battle.death_command(&row, m.killer.unwrap(), 0)?;
            if index == 1070 {
                assert!(
                    matches!(cmd.contributions.as_slice(),[(0x211,id,n,1)] if *id==owner[1] && *n>0)
                );
            } else {
                assert!(cmd.contributions.is_empty());
            }
        }
    }
    Ok(())
}

/// 按正式静止对象创建路径登记地火并推进原 ANI。检查玩家受击历史与旧投射物分支互斥。
#[test]
fn jungle_earthfire_contact() -> Result<()> {
    for index in [30048, 30051, 30052, 40003, 40006] {
        let (pvf, room, mut battle, party) = placement_fixture(3251, 6, 32)?;
        battle.install_control(11, Some(party), 0);
        let m = &mut battle.monsters[0];
        m.set_master(Some(11), 0);
        let [x, y, _] = m.position();
        let pos = [x - 150, y, 0];
        let mut local = actor(&pvf, 11, pos)?;
        local
            .runtime
            .attributes
            .set_base("[stuck resistance]", -100000)?;
        local.runtime.attributes.set_base("[hp max]", 1000000)?;
        local.runtime.assign_hp(1000000, true);
        let other = actor(&pvf, 22, [x + 120, y, 0])?;
        let owner = m.identity();
        let definition = Arc::new(ObjectDefinition::load(&pvf, index)?);
        m.publish_stationary(
            &mut local,
            &mut battle.summons,
            0,
            true,
            0,
            owner,
            definition,
            pos,
            dnf_protocol::peer::ObjectDirection::Neutral,
            5,
            false,
        )?;
        let o = &m.objects.instances[0];
        assert!(o.has_native_contact() && !o.device_attack());
        let identity = o.local_identity();
        let initial = local.runtime.hp.value;
        for now in [0, 10, 20] {
            local.update(now, &Default::default(), Some(&room.collision))?;
            battle.update(&mut local, &room.collision, now, &[&other])?;
        }
        let packets: Vec<_> = battle
            .hits
            .iter()
            .filter(|p| p.attacker == identity)
            .collect();
        assert_eq!(packets.len(), 1, "{index}");
        assert_eq!(packets[0].target, [0x111, 11]);
        assert!(!packets[0].stuck && local.runtime.hp.value < initial);
        let o = &battle.monsters[0].objects.instances[0];
        assert_eq!(o.history.objects.len(), 1, "重复命中 {index}");
        assert!(o.history.objects.contains(&0x0111000b));
        assert!(!o.history.objects.contains(&0x111));
    }
    Ok(())
}

/// 用实际火属性 ATK 及帧碰撞触发怪物所持有的花和地雷，检查是否仍沿用 MAP 的派生流程。
#[test]
fn jungle_dynamic_fire_response() -> Result<()> {
    let (pvf, _, mut battle, party) = placement_fixture(3217, 2, 31)?;
    battle.install_control(11, Some(party), 0);
    let m = &mut battle.monsters[0];
    m.set_master(Some(11), 0);
    let point = m.position();
    let mut player = actor(&pvf, 11, point)?;
    player
        .objects
        .install_scene([0x111, 11], false, Arc::from([]));
    let owner = m.identity();
    for index in [261, 1006, 1007] {
        let def = Arc::new(ObjectDefinition::load(&pvf, index)?);
        m.publish_stationary(
            &mut player,
            &mut battle.summons,
            0,
            true,
            0,
            owner,
            def,
            point,
            dnf_protocol::peer::ObjectDirection::Neutral,
            1,
            false,
        )?;
    }
    m.objects.advance(1000, point, true)?;
    m.objects.advance(1500, point, true)?;
    let fire = Arc::new(ObjectDefinition::load(&pvf, 40006)?);
    player.objects.create_stationary(
        fire,
        point,
        true,
        7,
        1500,
        (passive_network(0), Some(801)),
    )?;
    player.runtime.resources.now_ms = 1500;
    battle.attack_grabbing_legs(&mut player, true)?;
    assert_eq!(battle.hits.len(), 3, "未触发动态植物的真实受击");
    let m = &mut battle.monsters[0];
    m.objects.advance(1501, point, true)?;
    assert_eq!(
        m.objects
            .instances
            .iter()
            .filter(|o| o.definition.index == 40003)
            .count(),
        1
    );
    m.objects.advance(2000, point, true)?;
    assert_eq!(
        m.objects
            .instances
            .iter()
            .filter(|o| o.definition.index == 1070)
            .count(),
        2
    );
    assert!(
        !m.objects
            .instances
            .iter()
            .any(|o| matches!(o.definition.index, 261 | 1006 | 1007))
    );
    Ok(())
}

/// 直接创建的地火与同一只怪物生成的花同根。另一只怪物的花虽同队，仍按友方许可受击。
#[test]
fn jungle_device_dynamic_targets() -> Result<()> {
    use crate::passive_object::ObjectWorld;
    let (pvf, _, mut battle, mut party) = placement_fixture(3217, 2, 31)?;
    party.leader = 1;
    battle.install_control(11, Some(party), 0);
    assert!(!battle.is_host());
    let m = &battle.monsters[0];
    let point = m.position();
    let mut row = m.info.clone();
    row.monster_unique_id += 1;
    let twin = Monster::spawn(m.data.clone(), row, point, true, 0)?;
    battle.monsters.push(twin);
    let mut player = actor(&pvf, 11, point)?;
    for m in &mut battle.monsters {
        m.set_master(Some(11), 0);
        m.publish_stationary(
            &mut player,
            &mut battle.summons,
            0,
            true,
            0,
            m.identity(),
            Arc::new(ObjectDefinition::load(&pvf, 1007)?),
            point,
            dnf_protocol::peer::ObjectDirection::Neutral,
            1,
            false,
        )?;
        m.objects.advance(1000, point, true)?;
        m.objects.advance(1500, point, true)?;
    }
    let other = battle.monsters[1].objects.instances[0].local_identity();
    let m = &mut battle.monsters[0];
    m.publish_stationary(
        &mut player,
        &mut battle.summons,
        0,
        true,
        1500,
        m.identity(),
        Arc::new(ObjectDefinition::load(&pvf, 40006)?),
        point,
        dnf_protocol::peer::ObjectDirection::Neutral,
        20,
        false,
    )?;
    let source = m.objects.instances[1].local_identity();
    let mut hits = vec![];
    let mut map = ObjectWorld::default();
    player.runtime.hp.dead = true;
    for now in [1500, 1501] {
        player.runtime.resources.now_ms = now;
        battle.attack_map_devices(&mut player, std::iter::empty(), &mut map, &mut hits)?;
    }
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!((hits[0].attacker, hits[0].target), (source, other));
    for m in &mut battle.monsters {
        m.objects.advance(2000, point, true)?;
    }
    assert!(
        battle.monsters[0]
            .objects
            .instances
            .iter()
            .any(|o| o.definition.index == 1007)
    );
    assert!(
        battle.monsters[1]
            .objects
            .instances
            .iter()
            .any(|o| o.definition.index == 1070)
    );
    Ok(())
}
