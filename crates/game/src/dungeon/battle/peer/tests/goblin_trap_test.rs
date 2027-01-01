//! 16108 的第二行 61520 属于玩家队，清房判定与陷阱的攻击许可分开验证。
use super::*;
use crate::passive_object::ObjectDefinition;
use dnf_pvf::summon::{Kind, SummonDocument};

/// 避免目标提前死亡或随机 STUCK，仍通过原来的判交、伤害和对象更新路径。
fn prepare(p: &mut PlayerCharacter, room: &Room) -> Result<()> {
    p.update(0, &Default::default(), Some(&room.collision))?;
    p.runtime
        .attributes
        .set_base("[stuck resistance]", -100_000)?;
    p.runtime.attributes.set_base("[hp max]", 100_000)?;
    p.runtime.assign_hp(100_000, true);
    p.runtime.damage.clock = || 0;
    Ok(())
}

/// 三个动作的原始地图坐标与 ATK 许可。停掉其他选招，防止误计本体或下一槽的命中。
#[test]
fn goblin_trap_map() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    for (slot, index, pos) in [
        (0, 8371, [600, 250, 0]),
        (1, 8370, [100, 200, 0]),
        (2, 8366, [1100, 335, 0]),
    ] {
        let (room, mut battle, _) = placement_with_maps(pvf, maps, 16108, 1, 60)?;
        battle.install_control(11, None, 0);
        let m = &mut battle.monsters[0];
        assert_eq!(
            (m.info.monster_index, m.hostile, m.team()),
            (61520, false, 0)
        );
        m.set_master(Some(11), 0);
        let target = super::candidate_test::character(11, 0, pos);
        let mut player = actor(pvf, 11, pos)?;
        prepare(&mut player, &room)?;
        player
            .objects
            .install_scene([0x111, 11], false, Arc::from([target]));
        m.right = false;
        m.control.target = Some(target.key);
        m.switch(State::Attack(m.data.attack_slot(slot).unwrap()), 0)?;
        let mut scene = crate::particle_scene::ParticleScene::default();
        let mut contact = false;
        let mut last = None;
        for now in (0..=8000).step_by(20) {
            let m = &mut battle.monsters[0];
            m.next_attack = i32::MAX;
            m.next_think = i32::MAX;
            for (axis, v) in player.runtime.physics.axes.iter_mut().zip(pos) {
                axis.position = v as f32;
            }
            player.runtime.resources.now_ms = now;
            battle.update(&mut player, &room.collision, now, &[])?;
            battle.resolve_monster_summons(pvf, &room.collision, &mut player, &mut scene, now)?;
            for o in &battle.monsters[0].objects.instances {
                if o.definition.index != index {
                    continue;
                }
                let atk = o.attack.as_ref().unwrap();
                assert!(atk.attack_friend);
                assert_eq!(atk.attack_enemy, index != 8371);
                last = Some((o.position(), o.team, o.attack_boxes().len(), o.motion.right));
                contact |= !o.history.objects.is_empty();
            }
            if contact && player.runtime.hp.value < 100_000 {
                break;
            }
        }
        assert!(
            contact && player.runtime.hp.value < 100_000,
            "OBJ {index} last={last:?} contact={contact} hp={}",
            player.runtime.hp.value
        );
    }
    Ok(())
}

/// 在同一站位创建原始木桩，便于逐个隔离阵营、ATK 开关与受体控制席。
fn wood(pvf: &Archive, m: &mut Monster, pos: [i32; 3]) -> Result<[u16; 2]> {
    m.set_master(Some(11), 0);
    m.next_attack = i32::MAX;
    m.next_think = i32::MAX;
    m.switch(State::Waiting, 0)?;
    let owner = m.identity();
    let attack = m.attack_values();
    let me = m.instance_candidate();
    let id = [passive_network(0), 101];
    m.objects.install_scene(owner, false, Arc::from([me]));
    m.objects.create_stationary(
        ObjectDefinition::load(pvf, 8371)?.into(),
        pos,
        true,
        40,
        0,
        (id[0], Some(id[1])),
    )?;
    m.objects.published.insert(id);
    let o = &mut m.objects.instances[0];
    o.inherit_monster(&attack);
    o.set_monster_creator(owner);
    Ok(id)
}

/// 同队角色和同队 APC 分别受击。反例只改攻击开关或攻击物件自身的队伍，均不能用创建者队伍越过限制。
#[test]
fn goblin_trap_character_and_apc() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(pvf)?;
    let rules = crate::character::equipment::EquipmentRules::load(pvf)?;
    let pos = [600, 250, 0];
    let packet = SummonActorPacket {
        source: [0x111, 11],
        identity: [0x111, 29000],
        index: 20405,
        team: 0,
        level: 55,
        right: true,
        position: pos.map(|v| v as i16),
        stat: 120,
        options: SummonOptions::equipment(30000),
        actor: SummonActor::Apc,
    };
    let script = SummonDocument::load(pvf, Kind::Apc, u32::from(packet.index))?;
    for (team, friend, enemy, allowed) in [
        (0, true, false, true),
        (0, false, true, false),
        (100, true, false, false),
        (100, false, true, true),
    ] {
        let (room, mut battle, _) = placement_with_maps(pvf, maps, 16108, 1, 60)?;
        battle.install_control(11, None, 0);
        let mut player = actor(pvf, 11, pos)?;
        prepare(&mut player, &room)?;
        let mut apc = Apc::from_summon(pvf, &catalog, &rules, &room, &script.path, packet, 0)?;
        apc.setMaster(11, 11);
        prepare(&mut apc.player, &room)?;
        battle.apcs.push(apc);
        let m = &mut battle.monsters[0];
        wood(pvf, m, pos)?;
        let o = &mut m.objects.instances[0];
        o.team = Some(team);
        let atk = o.attack.as_mut().unwrap();
        atk.attack_friend = friend;
        atk.attack_enemy = enemy;
        battle.update(&mut player, &room.collision, 10, &[])?;
        assert_eq!(
            player.runtime.hp.value < 100_000,
            allowed,
            "角色 team={team} friend={friend}"
        );
        assert_eq!(
            battle.apcs[0].player.runtime.hp.value < 100_000,
            allowed,
            "APC team={team} friend={friend}"
        );
    }
    Ok(())
}

/// 控制变体只降低贯穿值，使通用物件走 13h 回报。跨席不得冒认受体，回报也不能绕过友方开关或重复结算。
#[test]
fn goblin_trap_report() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    let (room, mut battle, group) = placement_with_maps(pvf, maps, 16108, 1, 60)?;
    battle.install_control(11, Some(group), 0);
    let pos = [600, 250, 0];
    let mut remote = actor(pvf, 22, pos)?;
    let id = wood(pvf, &mut battle.monsters[0], pos)?;
    let o = &mut battle.monsters[0].objects.instances[0];
    o.piercing_power = Some(0);
    assert!(o.target_reports_contact());
    let packet = crate::global::network::SendHitObjectPacketWithNoStuck(
        &mut remote,
        id,
        [0x111, 22],
        crate::collision::CollisionBox {
            origin: pos.map(|v| v as f32),
            size: [1.; 3],
        },
    );
    let mut bad = packet.clone();
    bad.target = [0x111, 11];
    let mut local = actor(pvf, 11, pos)?;
    assert_eq!(
        battle.receive_native_contact(22, &bad, &mut local, &room.collision, 10)?,
        Some(false)
    );
    battle.monsters[0].objects.instances[0]
        .attack
        .as_mut()
        .unwrap()
        .attack_friend = false;
    assert_eq!(
        battle.receive_native_contact(22, &packet, &mut remote, &room.collision, 10)?,
        Some(false)
    );
    battle.monsters[0].objects.instances[0]
        .attack
        .as_mut()
        .unwrap()
        .attack_friend = true;
    assert_eq!(
        battle.receive_native_contact(22, &packet, &mut remote, &room.collision, 10)?,
        Some(true)
    );
    assert_eq!(
        battle.receive_native_contact(22, &packet, &mut remote, &room.collision, 10)?,
        Some(false)
    );
    Ok(())
}
