//! 用真实 EQU、主背包通知、洛兰战斗和可靠对等消息核对快捷栏派生状态。
use super::*;
use dnf_protocol::player::PlayerData;

/// 角色同时穿戴灵魂猎者，验证两种派生状态独立维护。
fn equipped(assets: &Assets, id: u16) -> Result<(Character, CharacterDetails)> {
    let (mut role, mut details) = loadout(assets, id)?;
    role.appearance[0].item = 27095;
    details.equipment[0].id = 27095;
    details.equipment[0].additional = 123;
    Ok((role, details))
}

/// 模拟频道已提交的主背包。默认耐久为零，栏内实例不受破损过滤。
fn bag(rows: &[(u16, u32)]) -> PlayerData {
    let mut data = PlayerData::default();
    for &(slot, id) in rows {
        data.inventory.spaces.entry(0).or_default().insert(
            slot,
            Item {
                id,
                slot,
                ..Default::default()
            },
        );
    }
    data
}

/// 比较原版截止帧、同类换位、空闲后的帧偏移、清空、重装和品质变化。
#[test]
fn inventory() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut actor) = party_with_loadout(&mut assets, 9, 0, equipped)?;
    let pvf = &assets.pvf;
    let base = attack_values(&actor)?;
    let (role, mut details) = equipped(&assets, 9)?;
    assert_eq!(base, [612., 461.]);
    let one = bag(&[
        (2, 27300),
        (3, 27000),
        (4, 27044),
        (5, 29000),
        (6, 3187),
        (9, 27600),
    ]);
    actor.sync_inventory(&one)?;
    scene.update_auras(&mut actor, pvf, 499)?;
    assert_eq!(attack_values(&actor)?, base);
    scene.update_auras(&mut actor, pvf, 500)?;
    let first = [base[0] + 61., base[1]];
    assert_eq!(attack_values(&actor)?, first);
    assert_eq!(scene.outgoing.len(), 1);
    scene.outgoing.clear();
    actor.install_details(pvf, &role, &details, true)?;
    actor.sync_inventory(&one)?;
    actor.sync_inventory(&bag(&[(8, 22000)]))?;
    scene.update_auras(&mut actor, pvf, 1017)?;
    assert_eq!(attack_values(&actor)?, first);
    scene.update_auras(&mut actor, pvf, 1521)?;
    assert!(scene.outgoing.is_empty());
    let mut full = bag(&[
        (3, 27000),
        (4, 27600),
        (5, 27900),
        (6, 27300),
        (7, 28200),
        (8, 11612),
    ]);
    actor.sync_inventory(&PlayerData::default())?;
    actor.sync_inventory(&full)?;
    scene.update_auras(&mut actor, pvf, 2020)?;
    assert_eq!(attack_values(&actor)?, first);
    scene.update_auras(&mut actor, pvf, 2021)?;
    assert_eq!(attack_values(&actor)?, [base[0] + 367., base[1]]);
    assert_eq!(scene.outgoing.len(), 1);
    full.inventory.spaces.get_mut(&0).unwrap().remove(&8);
    actor.sync_inventory(&full)?;
    scene.update_auras(&mut actor, pvf, 2521)?;
    assert_eq!(attack_values(&actor)?, [base[0] + 306., base[1]]);
    actor.sync_inventory(&PlayerData::default())?;
    scene.update_auras(&mut actor, pvf, 3021)?;
    assert_eq!(attack_values(&actor)?, base);
    actor.sync_inventory(&one)?;
    scene.update_auras(&mut actor, pvf, 3521)?;
    actor.player.runtime.resources.now_ms = 3521;
    details.equipment[0].additional += 1;
    actor.install_details(pvf, &role, &details, true)?;
    actor.sync_inventory(&one)?;
    let new_base = attack_values(&actor)?;
    assert_eq!(
        actor.attack_instances.quick_slot_state(),
        Some((9, 27095, 124, 0))
    );
    scene.update_auras(&mut actor, pvf, 4021)?;
    assert_eq!(
        attack_values(&actor)?[0],
        new_base[0] + (new_base[0] as i32 / 10) as f32
    );
    let (plain, old) = loadout(&assets, 9)?;
    actor.install_details(pvf, &plain, &old, true)?;
    actor.sync_inventory(&full)?;
    scene.update_auras(&mut actor, pvf, 4521)?;
    assert!(actor.attack_instances.quick_slot_state().is_none());
    assert_eq!(
        attack_values(&actor)?,
        attack_values(&ActiveCharacter::from_assets(
            &mut assets,
            &plain,
            &old,
            false,
            0
        )?)?
    );
    Ok(())
}

/// 同一攻击先传有效档数再传 13，分别由佩戴者与队友计算并回送 14。
#[test]
fn party() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut source, mut owner) = party_with_loadout(&mut assets, 9, 1, equipped)?;
    let (mut peer, mut other) = party_with_loadout(&mut assets, 10, 1, equipped)?;
    let (mut plain, mut base) = party_with_loadout(&mut assets, 9, 0, equipped)?;
    let (mut reference, _) = party_with_loadout(&mut assets, 9, 0, equipped)?;
    let pvf = &assets.pvf;
    let baseline = attack_values(&owner)?;
    let target = source.combat.battle.monsters[0].identity();
    let hit = HitPacket {
        attacker: owner.player.runtime.network_identity.unwrap(),
        target,
        contact_x_bits: 200f32.to_bits(),
        contact_remaining: [180, 0, 10, 10, 10],
        stuck: false,
        random_seed: 128,
    };
    owner.sync_inventory(&bag(&[(3, 27000), (8, 27300)]))?;
    source.update_auras(&mut owner, pvf, 500)?;
    let active = attack_values(&owner)?;
    assert_eq!(active, [baseline[0] + 122., baseline[1]]);
    assert_eq!(source.outgoing.len(), 1);
    let packet = EquipmentStatusPacket::decode_body(&source.outgoing[0].body)?;
    let counts = |additional, count| EquipmentState::QuickSlots { additional, count };
    assert_eq!(packet.state, counts(123, 2));
    for bad in [
        EquipmentStatusPacket {
            seed: packet.seed ^ 1,
            ..packet
        },
        EquipmentStatusPacket {
            owner: [0x111, 10],
            ..packet
        },
        EquipmentStatusPacket { slot: 16, ..packet },
        EquipmentStatusPacket {
            item: 27115,
            ..packet
        },
        EquipmentStatusPacket {
            state: counts(124, 2),
            ..packet
        },
        EquipmentStatusPacket {
            state: counts(123, 7),
            ..packet
        },
        EquipmentStatusPacket {
            state: EquipmentState::Timed(123),
            ..packet
        },
    ] {
        assert!(!peer.receive(9, bad.message(), &mut other, pvf)?);
    }
    assert!(!peer.receive(10, packet.message(), &mut other, pvf)?);
    assert_eq!(attack_values(&peer.others[0].active)?, baseline);
    source
        .outgoing
        .push(ObjectMessage::Hit(hit.clone()).message()?);
    let before = peer.combat.battle.monsters[0].hp;
    for message in transfer(0, std::mem::take(&mut source.outgoing))? {
        assert!(peer.receive(9, message, &mut other, pvf)?);
    }
    assert!(!peer.receive(9, packet.message(), &mut other, pvf)?);
    assert_eq!(attack_values(&peer.others[0].active)?, active);
    assert_eq!(attack_values(&other)?, baseline);
    assert!(
        plain
            .combat
            .battle
            .receive_hit(&mut base.player, hit.clone())?
    );
    assert!(
        reference
            .combat
            .battle
            .receive_hit(&mut owner.player, hit.clone())?
    );
    let report = |scene: &mut DungeonScene| {
        let m = &mut scene.combat.battle.monsters[0];
        let reports = m.take_damage_reports();
        assert_eq!(reports.len(), 1);
        assert_eq!(before - m.hp, reports[0].applied);
        reports[0]
    };
    let normal = report(&mut plain);
    let local = report(&mut reference);
    let remote = report(&mut peer);
    eprintln!(
        "逸龙剑未激活 {} 本机 {} 队友 {}",
        normal.applied, local.applied, remote.applied
    );
    assert!(local.damage > normal.damage);
    assert_eq!(
        (local.damage, local.applied),
        (remote.damage, remote.applied)
    );
    source.combat.pending_damage.push(EventContext {
        target: Some(target),
        hit: Some(hit),
        ..Default::default()
    });
    for message in transfer(1, vec![remote.message()])? {
        assert!(source.receive(10, message, &mut owner, pvf)?);
    }
    assert_eq!(
        source.combat.battle.monsters[0].hp,
        peer.combat.battle.monsters[0].hp
    );
    source.refresh_peer_state();
    source.collect_status(&mut owner)?;
    assert!(source.outgoing.contains(&packet.message()));
    source.outgoing.clear();
    owner.sync_inventory(&PlayerData::default())?;
    source.update_auras(&mut owner, pvf, 1000)?;
    for message in transfer(0, std::mem::take(&mut source.outgoing))? {
        assert!(peer.receive(9, message, &mut other, pvf)?);
    }
    assert_eq!(attack_values(&peer.others[0].active)?, baseline);
    Ok(())
}

/// 重力装备的重量、灵魂猎者的百分比和快捷栏的固定值分别更新和撤销。
#[test]
fn stacked() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (role, mut details) = equipped(&assets, 9)?;
    let mut armor = details.equipment[0].clone();
    armor.id = 10917;
    armor.slot = assets.equipment()?.get(armor.id)?.slot;
    details.equipment.push(armor);
    let mut actor = ActiveCharacter::from_assets(&mut assets, &role, &details, false, 0)?;
    let mut data = bag(&[(3, 27000), (4, 27300)]);
    data.actor_id = Some(9);
    data.details.push(details.clone());
    actor.sync_inventory(&data)?;
    let initial = actor.player.runtime.attributes.armor_ignore_attack[0];
    assert!(
        actor
            .attack_instances
            .apply_quick_slots(&actor.catalog, 500)
    );
    actor.sync_attack_status()?;
    assert_eq!(attack_values(&actor)?, [734., 461.]);
    data.inventory.spaces.entry(2).or_default().insert(
        0,
        Item {
            slot: 0,
            id: 1110,
            additional: 600,
            ..Default::default()
        },
    );
    actor.sync_inventory(&data)?;
    let heavier = actor.player.runtime.attributes.armor_ignore_attack[0];
    assert!(heavier > initial);
    assert!(
        actor
            .attack_instances
            .receive_status(16, 20143, 60_000, 500)
    );
    actor.sync_attack_status()?;
    assert_eq!(attack_values(&actor)?, [880., 553.]);
    assert_eq!(
        actor.player.runtime.attributes.armor_ignore_attack[0],
        heavier
    );
    assert!(actor.attack_instances.advance_status(60_500));
    actor.sync_attack_status()?;
    assert_eq!(attack_values(&actor)?, [734., 461.]);
    assert_eq!(
        actor.player.runtime.attributes.armor_ignore_attack[0],
        heavier
    );
    details.equipment[0].durability = 0;
    actor.install_details(&assets.pvf, &role, &details, true)?;
    let broken = attack_values(&actor)?;
    actor.sync_inventory(&PlayerData::default())?;
    assert!(
        actor
            .attack_instances
            .apply_quick_slots(&actor.catalog, 61_000)
    );
    actor.sync_attack_status()?;
    let bare = attack_values(&actor)?;
    assert_eq!(broken, [bare[0] + 122., bare[1]]);
    Ok(())
}
