//! 用洛兰实景和原始穿戴快照验证派生装备、库存、聊天和攻击属性。
#[path = "tests/skill_effect_74_test.rs"]
mod skill_effect_74_test;
#[path = "tests/soldoros_test.rs"]
mod soldoros;
#[path = "tests/at_spitfire_support_test.rs"]
mod at_spitfire_support;
#[path = "tests/priest_common_test.rs"]
mod priest_common;
#[path = "tests/monk_apparition_test.rs"]
mod monk_apparition;
#[path = "tests/monk_pull_test.rs"]
mod monk_pull;
#[path = "tests/monk_awakening_test.rs"]
mod monk_awakening;
#[path = "tests/monk_driver_test.rs"]
mod monk_driver;
#[path = "tests/priest_crusader_test.rs"]
mod priest_crusader;
#[path = "tests/priest_crusader_attack_test.rs"]
mod priest_crusader_attack;
#[path = "tests/priest_awakening_test.rs"]
mod priest_awakening;
#[path = "tests/exorcist_test.rs"]
mod exorcist;
#[path = "tests/priest_area_test.rs"]
mod priest_area;
#[path = "tests/native_test.rs"]
mod native;
#[path = "tests/tower_transition_test.rs"]
mod tower_transition;
use super::*;
use crate::{font::Font, game_ui::GameUi};
use dnf_game::character::action_entry::ActionEntryEnvironment;
use dnf_game::character::attribute_record::AttributeRecord;
use dnf_game::combat::damage::AttackerDamageProperties;
use dnf_protocol::{
    inventory::Item,
    nudp::{FLUSH_MS, NUDPCore, PeerMessage},
    peer::{HitPacket, ObjectMessage, EQUIPMENT_STATUS},
    player::{CharacterDetails, CharacterStats, EquippedItem},
};

/// 从伤害消费者取得截断后的物理、魔法武器攻击。
fn attack_values(actor: &ActiveCharacter) -> Result<[f32; 2]> {
    let r = &actor.player.runtime;
    Ok(AttackerDamageProperties::initial_character(&r.attributes, 0, r.level)?.weapon_attack)
}

/// NUDP 可靠队列重复投递相同数据报，验证状态与命中顺序以及去重。
pub(in crate::dungeon) fn transfer(sender: u8, messages: Vec<PeerMessage>) -> Result<Vec<PeerMessage>> {
    let target = 1 - sender;
    let mut from = NUDPCore::new(sender)?;
    let mut to = NUDPCore::new(target)?;
    from.register(target)?;
    to.register(sender)?;
    let mut packets = Vec::new();
    for m in &messages {
        packets.extend(from.send(target, &m.encode(), true, 0)?);
    }
    packets.extend(from.update(FLUSH_MS + 1)?.into_iter().map(|(_, p)| p));
    for p in packets {
        for _ in 0..2 {
            let ack = to.receive(sender, &p)?;
            from.receive(target, &ack)?;
        }
    }
    let received = to
        .drain()
        .map(|(_, p)| PeerMessage::decode(&p))
        .collect::<Result<Vec<_>>>()?;
    assert_eq!(received, messages);
    Ok(received)
}

/// 两种控制归属分别结算一模一样的普通攻击，避免在同只怪物上叠加受击历史。
pub(in crate::dungeon) fn party_room(assets: &mut Assets, id: u16, leader: u8) -> Result<(DungeonScene, ActiveCharacter)> {
    party_with_loadout(assets, id, leader, loadout)
}

/// 双方使用同一份真实穿戴和外观声明，避免手工注入接收端的装备效果。
pub(in crate::dungeon) fn party_with_loadout(
    assets: &mut Assets,
    id: u16,
    leader: u8,
    loadout: impl Fn(&Assets, u16) -> Result<(Character, CharacterDetails)>,
) -> Result<(DungeonScene, ActiveCharacter)> {
    use dnf_protocol::{dungeon::Notification, party::Party, player::PlayerData};
    let (mut room, _) = super::super::room_fixture_test::setup(assets, 0)?;
    let (role, details) = loadout(assets, id)?;
    let mut actor = ActiveCharacter::from_assets(assets, &role, &details, false, 0)?;
    actor.player.runtime.controlling = true;
    super::super::party::spawn(room.entry.room().unwrap(), &mut actor, 0)?;
    let party = Party {
        id: 1,
        title: 0,
        capacity: 2,
        members: [Some(9), Some(10), None, None],
        leader,
    };
    let other = if id == 9 { 10 } else { 9 };
    let (role, details) = loadout(assets, other)?;
    room.install_party(
        assets,
        Some(party),
        id,
        &BTreeMap::from([(other, role)]),
        &PlayerData {
            details: vec![details],
            ..Default::default()
        },
        0,
    )?;
    room.await_finish()?;
    room.confirm(
        assets,
        &MapCatalog::load(&assets.pvf)?,
        &Notification::FinishLoading.frame()?,
        0,
    )?;
    for a in [&mut actor, &mut room.others[0].active] {
        let r = &mut a.player.runtime;
        let h = r.resources.load_attack(
            &assets.pvf,
            dnf_game::character::motion_player::AttackSelection::Normal(0),
        )?;
        r.resources.install_attack_info(h)?;
        r.resources.now_ms = 100;
    }
    assert_eq!(room.combat.battle.monsters[0].master(), Some(party.host()));
    Ok((room, actor))
}

/// 对照未激活、佩戴者结算和队友结算的实际扣血与 14 号报告。
#[test]
fn soul_chaser_party() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut source, mut owner) = party_room(&mut assets, 9, 1)?;
    let (mut peer, mut other) = party_room(&mut assets, 10, 1)?;
    let (mut plain, mut base) = party_room(&mut assets, 9, 0)?;
    let (mut reference, _) = party_room(&mut assets, 9, 0)?;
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
    let mut bag = CNRDInventory::default();
    bag.spaces.entry(0).or_default().insert(
        73,
        Item {
            id: 3187,
            slot: 73,
            additional: 2,
            ..Default::default()
        },
    );
    for ok in [false, true] {
        source
            .materials
            .refresh(&bag, &mut owner.player.skill_environment.inventory);
        for _ in 0..2 {
            source.event(
                &mut owner,
                pvf,
                EquipmentEvent::AttackSuccess,
                EventContext {
                    target: Some(target),
                    ..Default::default()
                },
                100,
            )?;
        }
        assert!(source.outgoing.is_empty());
        assert_eq!(attack_values(&owner)?, baseline);
        assert_eq!(
            source.materials.take_request(),
            Some(vec![Material {
                slot: 73,
                id: 3187,
                amount: 1
            }])
        );
        source.material_result(&mut owner, pvf, ok)?;
        assert_eq!(source.outgoing.len(), usize::from(ok));
    }
    let active = attack_values(&owner)?;
    assert_ne!(active, baseline);
    assert_eq!(attack_values(&peer.others[0].active)?, baseline);
    let packet = EquipmentStatusPacket::decode_body(&source.outgoing[0].body)?;
    assert_eq!(packet.state, EquipmentState::Timed(60_000));
    for bad in [
        EquipmentStatusPacket {
            owner: [0x111, 10],
            ..packet
        },
        EquipmentStatusPacket {
            seed: packet.seed ^ 1,
            ..packet
        },
        EquipmentStatusPacket { slot: 9, ..packet },
        EquipmentStatusPacket {
            item: 20110,
            ..packet
        },
        EquipmentStatusPacket {
            state: EquipmentState::Timed(60_001),
            ..packet
        },
    ] {
        assert!(!peer.receive(9, bad.message(), &mut other, pvf)?);
    }
    assert!(!peer.receive(10, packet.message(), &mut other, pvf)?);
    assert!(EquipmentStatusPacket::decode_body(&packet.message().body[..18]).is_err());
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
    assert!(!peer.materials.pending() && peer.materials.notices.is_empty());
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
        "灵魂猎者实际扣血 未激活 {} 本机 {} 队友 {}",
        normal.applied, local.applied, remote.applied
    );
    assert!(local.damage > normal.damage && local.applied > normal.applied);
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
    assert!(source.combat.pending_damage.is_empty() && !source.materials.pending());

    owner.player.runtime.resources.now_ms = 20_100;
    source.refresh_peer_state();
    source.collect_status(&mut owner)?;
    let snapshot = source
        .outgoing
        .drain(..)
        .find(|m| m.opcode == EQUIPMENT_STATUS)
        .unwrap();
    assert_eq!(
        EquipmentStatusPacket::decode_body(&snapshot.body)?.state,
        EquipmentState::Timed(40_000)
    );
    // 另一名接收者在离线后重建基准，不再收到撤销，也必须按剩余量自行到期。
    other.player.runtime.resources.now_ms = 20_100;
    assert!(
        source.receive(
            10,
            EquipmentStatusPacket {
                owner: other.player.runtime.network_identity.unwrap(),
                ..EquipmentStatusPacket::decode_body(&snapshot.body)?
            }
            .message(),
            &mut owner,
            pvf
        )?
    );
    assert_eq!(attack_values(&source.others[0].active)?, active);
    source.update_auras(&mut owner, pvf, 60_100)?;
    assert_eq!(attack_values(&source.others[0].active)?, baseline);
    let stop = source
        .outgoing
        .drain(..)
        .find(|m| m.opcode == EQUIPMENT_STATUS)
        .unwrap();
    assert!(peer.receive(9, stop, &mut other, pvf)?);
    assert_eq!(attack_values(&peer.others[0].active)?, baseline);
    Ok(())
}

/// 两端从同一份等级、武器和项链资料重建角色。
pub(in crate::dungeon) fn loadout(assets: &Assets, actor_id: u16) -> Result<(Character, CharacterDetails)> {
    let character = Character {
        slot: 0,
        name: String::new(),
        job: 0,
        growth: 0,
        level: 60,
        pvp_grade: 0,
        appearance: vec![dnf_protocol::Appearance {
            slot: 9,
            item: 27708,
            attribute: 0,
            look: 0,
            enchant: 0,
        }],
    };
    let (_, doc) = dnf_pvf::character::Document::for_job(&assets.pvf, 0)?;
    let item = |slot, id| EquippedItem {
        slot,
        id,
        durability: 35,
        attribute: 0,
        look: 0,
        enchant: 0,
        additional: 0,
        enhance_type: 0,
        enhance_value: 0,
        avatar_sockets: vec![],
    };
    let details = CharacterDetails {
        actor_id,
        experience: 0,
        stats: CharacterStats::new(AttributeRecord::for_level(&doc, 60, 0)?.wire(100))?,
        equipment: vec![item(9, 27708), item(16, 20143)],
        skills: vec![],
        creature_level: 0,
        extensions: [0; 3],
    };
    Ok((character, details))
}

/// 装备事件与时间事件分别输入，验证缺料通知、补料、真实扣料正文、回执与穿脱。
#[test]
fn soul_chaser() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    let (mut scene, mut actor) = super::super::room_fixture_test::setup(&mut assets, 0)?;
    let mut font = Font::new(assets.font()?)?;
    let mut ui = GameUi::default();
    let (character, mut details) = loadout(&assets, actor.actor_id)?;
    actor.install_details(&assets.pvf, &character, &details, true)?;
    let baseline = attack_values(&actor)?;
    let expected = actor.player.runtime.attributes.weapon_attack.map(|mut v| {
        v.multiplier += 0.2;
        v.integer() as f32
    });
    assert!(expected[0] > baseline[0] && expected[1] > baseline[1]);
    let target = scene.combat.battle.monsters[0].identity();
    let fire = |s: &mut DungeonScene, a: &mut ActiveCharacter, assets: &Assets, event, now| {
        s.event(
            a,
            &assets.pvf,
            event,
            EventContext {
                target: Some(target),
                damage_known: true,
                ..Default::default()
            },
            now,
        )
    };
    let hit = EquipmentEvent::AttackSuccess;
    let mut bag = CNRDInventory::default();
    scene
        .materials
        .refresh(&bag, &mut actor.player.skill_environment.inventory);
    for event in [
        EquipmentEvent::Timer,
        EquipmentEvent::Hit,
        EquipmentEvent::EventAttackSuccess,
    ] {
        fire(&mut scene, &mut actor, &assets, event, 0)?;
    }
    actor.player.runtime.controlling = false;
    fire(&mut scene, &mut actor, &assets, hit, 0)?;
    actor.player.runtime.controlling = true;
    assert!(scene.materials.notices.is_empty());
    for now in [0, 0, 1, 59_999] {
        fire(&mut scene, &mut actor, &assets, hit, now)?;
    }
    assert_eq!(scene.materials.notices, [3187]);
    assert!(!scene.materials.pending());
    assert_eq!(attack_values(&actor)?, baseline);
    scene.materials.notify_missing(&mut ui, &assets)?;
    ui.chatting.update(&mut font, 59_999, true, false)?;
    assert_eq!(ui.chatting.last_line(), Some("缺少[灵魂晶石]物品"));
    let mut hud = Scene::from_document(
        "test",
        dnf_pvf::ui::Document {
            encoding: "UTF-8",
            controls: vec![],
        },
        &mut assets,
    )?;
    hud.enable_wide_preview();
    ui.chatting.build(&mut hud, &mut assets, &mut font)?;
    let line = hud.state(hud.find("chat:line:0")?)?;
    // 这里传入的是副本状态。与聊天布局测试一致，正文位于副本聊天区顶端下方 8 像素。
    assert_eq!(line.position, [hud.screen_view().left + 21, 85 + 8]);
    assert!(line.visible);
    fire(&mut scene, &mut actor, &assets, hit, 60_000)?;
    assert_eq!(scene.materials.notices, [3187]);
    scene.materials.notify_missing(&mut ui, &assets)?;

    bag.spaces.entry(0).or_default().insert(
        73,
        Item {
            id: 3187,
            slot: 73,
            additional: 2,
            ..Default::default()
        },
    );
    scene
        .materials
        .refresh(&bag, &mut actor.player.skill_environment.inventory);
    scene.update_auras(&mut actor, &assets.pvf, 61_000)?;
    assert!(!scene.materials.pending());
    for _ in 0..2 {
        fire(&mut scene, &mut actor, &assets, hit, 61_000)?;
    }
    assert_eq!(attack_values(&actor)?, expected);
    let rows = scene.materials.take_request().unwrap();
    assert_eq!(
        rows,
        [Material {
            slot: 73,
            id: 3187,
            amount: 1
        }]
    );
    assert_eq!(Material::parse(&Material::body(&rows, 0)?)?.0, rows);
    let update = Material::remaining(&rows, &bag)?;
    bag.apply(&update.body(false)?, false)?;
    assert_eq!(bag.spaces[&0][&73].additional, 1);
    scene.material_result(&mut actor, &assets.pvf, true)?;
    actor.install_details(&assets.pvf, &character, &details, true)?;
    scene.materials.change_room(&mut actor)?;
    actor.enter_equipment(1, 62_000)?;
    assert_eq!(attack_values(&actor)?, expected);
    scene
        .materials
        .refresh(&bag, &mut actor.player.skill_environment.inventory);
    scene.update_auras(&mut actor, &assets.pvf, 120_000)?;
    fire(&mut scene, &mut actor, &assets, hit, 120_999)?;
    assert_eq!(attack_values(&actor)?, expected);
    scene.update_auras(&mut actor, &assets.pvf, 121_000)?;
    fire(
        &mut scene,
        &mut actor,
        &assets,
        EquipmentEvent::Timer,
        121_000,
    )?;
    assert!(!scene.materials.pending());
    assert!(scene.materials.notices.is_empty());
    assert_eq!(attack_values(&actor)?, baseline);
    fire(&mut scene, &mut actor, &assets, hit, 121_001)?;
    assert_eq!(scene.materials.take_request(), Some(rows.clone()));
    scene.material_result(&mut actor, &assets.pvf, false)?;
    assert_eq!(attack_values(&actor)?, baseline);
    scene
        .materials
        .refresh(&bag, &mut actor.player.skill_environment.inventory);
    fire(&mut scene, &mut actor, &assets, hit, 121_002)?;
    scene.materials.change_room(&mut actor)?;
    assert!(!scene.materials.pending());
    assert_eq!(attack_values(&actor)?, baseline);
    scene
        .materials
        .refresh(&bag, &mut actor.player.skill_environment.inventory);
    fire(&mut scene, &mut actor, &assets, hit, 121_003)?;
    assert_eq!(scene.materials.take_request(), Some(rows));
    assert_eq!(attack_values(&actor)?, expected);
    details.equipment.pop();
    actor.install_details(&assets.pvf, &character, &details, true)?;
    scene.material_result(&mut actor, &assets.pvf, true)?;
    assert_eq!(attack_values(&actor)?, baseline);
    fire(&mut scene, &mut actor, &assets, hit, 121_004)?;
    assert!(scene.materials.notices.is_empty() && !scene.materials.pending());
    Ok(())
}

/// 两份独立房间回放队员的人偶，验证过门不重发 2E，首个运动包仍由召唤者发出。
#[test]
#[ignore]
fn consumable_summons_party() -> Result<()> {
    use dnf_protocol::dungeon::{MapCreateInfo, MapInfo, Notification, StartMap};
    use dnf_protocol::peer::{CREATE_APC, MOTION, USE_ITEM};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let (mut source, mut owner) = party_room(&mut assets, 9, 1)?;
    let (mut peer, mut other) = party_room(&mut assets, 10, 1)?;
    source.used_stackable(&mut owner, &assets.pvf, 2600034, 100, &mut Default::default())?;
    source.update_auras(&mut owner, &assets.pvf, 100)?;
    source.update_auras(&mut owner, &assets.pvf, 1600)?;
    let msgs = transfer(0, std::mem::take(&mut source.outgoing))?;
    // 18h 到达时队友的位置可能尚未同步，2Eh 的生成点才是双方选点的依据。
    peer.others[0].active.player.runtime.physics.axes[0].position += 36.0;
    for opcode in [USE_ITEM, CREATE_APC] {
        let msg = msgs.iter().find(|p| p.opcode == opcode).context("missing APC packet")?;
        assert!(peer.receive(9, msg.clone(), &mut other, &assets.pvf)?);
    }
    peer.update_auras(&mut other, &assets.pvf, 1600)?;
    assert_eq!(source.combat.battle.apcs[0].player.runtime.position(),
               peer.combat.battle.apcs[0].player.runtime.position());
    let id = source.combat.battle.apcs[0].identity();
    let first = source.combat.position;
    let next = source.entry.layout().unwrap().rooms.iter()
        .find(|r| r.exits.contains(&first)).unwrap();
    let start = Notification::StartMap(StartMap {
        position: next.position, map_random_seed: 2000, dungeon_flags: 0,
        info: MapInfo::Create(MapCreateInfo {
            map_index: next.maps[0], monsters: vec![], items: vec![], hell_enabled: 0,
        }),
    }).frame()?;
    for (room, active, controlling) in [(&mut source, &mut owner, true), (&mut peer, &mut other, false)] {
        room.change_room(&mut assets, &maps, &start, active, &mut Default::default(), 2000)?;
        room.await_finish()?;
        room.confirm(&assets, &maps, &Notification::FinishLoading.frame()?, 2000)?;
        room.update_auras(active, &assets.pvf, 2000)?;
        assert!(!room.outgoing.iter().any(|p| p.opcode == CREATE_APC));
        assert_eq!(room.combat.battle.apcs.len(), 1);
        let a = &room.combat.battle.apcs[0];
        assert_eq!((a.identity(), a.master, a.player.runtime.controlling), (id, Some(9), controlling));
    }
    let mut messages = Vec::new();
    source.combat.battle.collect_peer([0x111,9], source.combat.position, 2000, &mut messages)?;
    let motion = messages.into_iter().find(|m| m.opcode == MOTION).context("missing APC motion")?;
    assert!(peer.receive(9, motion, &mut other, &assets.pvf)?);
    assert_eq!(source.combat.battle.apcs[0].player.runtime.position(),
               peer.combat.battle.apcs[0].player.runtime.position());
    Ok(())
}

/// 光炎剑 - 烈日裁决的同号连段各发一枚，重复读状态和重复投递都不得复制对象。
#[test]
fn equipment_sunslasher_party() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let weapon = |assets: &Assets, actor| -> Result<_> {
        let (mut role, mut details) = loadout(assets, actor)?;
        details.equipment.truncate(1);
        role.appearance[0].item = 28284;
        details.equipment[0].id = 28284;
        Ok((role, details))
    };
    let (mut source, mut owner) = party_with_loadout(&mut assets, 9, 1, weapon)?;
    let (mut peer, mut other) = party_with_loadout(&mut assets, 10, 1, weapon)?;
    let pvf = &assets.pvf;
    source.update_auras(&mut owner, pvf, 100)?;
    peer.update_auras(&mut other, pvf, 100)?;
    for index in 0..2 {
        assert!(owner.player.runtime.queue.addSetStatePacket(
            CharacterState::NormalAttack,
            vec![index],
            1,
            true,
            false,
        ));
        owner
            .player
            .apply_notifications(Some(&mut source.outgoing))?;
        source.equipment_state_changed(&mut owner, pvf, 100)?;
        source.equipment_state_changed(&mut owner, pvf, 100)?;
        let messages = transfer(0, std::mem::take(&mut source.outgoing))?;
        assert_eq!(
            messages.iter().map(|m| m.opcode).collect::<Vec<_>>(),
            [0x05, 0x2D, 0x15]
        );
        for message in messages {
            assert!(peer.receive(9, message, &mut other, pvf)?);
        }
        let count = index as usize + 1;
        assert_eq!(owner.player.objects.instances.len(), count);
        assert_eq!(peer.others[0].active.player.objects.instances.len(), count);
    }
    let remote = &mut peer.others[0].active.player;
    for now in [116, 148, 212, 308] {
        for p in [&mut owner.player, &mut *remote] {
            p.objects.advance(now, p.runtime.position(), true)?;
            assert_eq!(p.objects.instances.len(), 2);
        }
        for (a, b) in owner
            .player
            .objects
            .instances
            .iter()
            .zip(&remote.objects.instances)
        {
            assert_eq!(a.definition.index, 8085);
            assert_eq!(a.local_identity(), b.local_identity());
            assert_eq!(a.position(), b.position());
            assert_eq!(a.candidate().team, Some(0));
            assert_eq!(b.candidate().team, Some(0));
        }
    }
    Ok(())
}

/// 46DD44 用 48012 登记流星，6CBE6D 的运动子包带单位比例，必须通过房间的完整分派。
#[test]
fn equipment_warning_party_delivery() -> Result<()> {
    use dnf_protocol::peer::{WarningChild, passive_network};
    use dnf_pvf::equipment::PassiveObjectEffect;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut room, mut local) = party_room(&mut assets, 10, 0)?;
    let member = &mut room.others[0];
    let owner = member.active.player.runtime.network_identity.unwrap();
    let mut source = dnf_game::passive_object::ObjectWorld::default();
    source.install_scene(owner, false, Default::default());
    member
        .active
        .player
        .objects
        .install_scene(owner, true, Default::default());
    let effect = PassiveObjectEffect {
        index: 48030,
        offset: [0; 3],
        level: 50,
        mode: 1,
        particle: String::new(),
    };
    let id = source.create_equipment(&assets.pvf, &effect, [0; 3], [140, 30, 0], false, 0)?;
    member.equipment_objects.push(effect);
    let marker = source.register_warning(id, owner, passive_network(member.seat))?;
    assert!(room.receive(9, marker, &mut local, &assets.pvf)?);
    source.advance(5000, [0; 3], true)?;
    let events = transfer(0, source.take_messages())?;
    assert_eq!(events.len(), 2);
    let WarningChild::Moving(child) = WarningChild::decode(&events[0].body)? else {
        anyhow::bail!("流星缺少运动子包");
    };
    local.player.runtime.resources.now_ms = 5000;
    let mut wrong = child.clone();
    wrong.secondary = owner;
    assert!(!room.receive(
        9,
        WarningChild::Moving(wrong).message()?,
        &mut local,
        &assets.pvf
    )?);
    let mut wrong = child.clone();
    wrong.data.push(1);
    assert!(!room.receive(
        9,
        WarningChild::Moving(wrong).message()?,
        &mut local,
        &assets.pvf
    )?);
    let mut wrong = child.clone();
    wrong.motion.position[0] += 1;
    assert!(!room.receive(
        9,
        WarningChild::Moving(wrong).message()?,
        &mut local,
        &assets.pvf
    )?);
    assert!(room.receive(9, events[0].clone(), &mut local, &assets.pvf)?);
    assert!(!room.receive(9, events[0].clone(), &mut local, &assets.pvf)?);
    assert!(room.receive(9, events[1].clone(), &mut local, &assets.pvf)?);
    let remote = &mut room.others[0].active.player.objects;
    for now in [5000, 5100] {
        source.advance(now, [0; 3], true)?;
        remote.advance(now, [0; 3], true)?;
        assert_eq!(remote.instances.len(), 1);
        assert_eq!(remote.instances[0].network_identity(), Some(child.identity));
        assert_eq!(
            remote.instances[0].position(),
            source.instances[0].position()
        );
    }
    Ok(())
}

/// 魔法记忆在角色装入、首房和再次进场时均取实际 L0，施放时钟与面板应共享投影。
#[test]
fn elementalist_memory_entry() -> Result<()> {
    let mut a = monk_apparition::assets()?;
    let mage = |a: &Assets, id, lv| -> Result<_> {
        let (mut c, mut d) = loadout(a, id)?;
        c.job = 3;
        c.growth = 1;
        c.appearance.clear();
        d.equipment.clear();
        let (_, doc) = dnf_pvf::character::Document::for_job(&a.pvf, c.job)?;
        d.stats = CharacterStats::new(AttributeRecord::for_level(&doc, 60, 1)?.wire(100))?;
        d.skills = if lv == 0 { vec![] } else { vec![[19, lv]] };
        Ok((c, d))
    };
    for lv in [0, 1, 10] {
        let (c, d) = mage(&a, 9, lv)?;
        let mut actor = ActiveCharacter::from_assets(&mut a, &c, &d, false, 0)?;
        let runtime = &actor.player.runtime;
        let bonus = runtime
            .skills
            .skills
            .get(&19)
            .filter(|s| s.level > 0)
            .map_or(0, |s| s.level_data(0, s.level, None));
        let cast = runtime.resources.attributes.cast_speed;
        let panel = actor.status().personal_number(13)?;
        assert!((panel - f64::from(bonus) / 10.).abs() < 0.0001);
        for time in [200, 500] {
            actor.enter_equipment(43, time)?;
            let runtime = &actor.player.runtime;
            assert_eq!(
                runtime
                    .common_skills
                    .changes()
                    .filter(|v| v.kind == 12)
                    .count(),
                usize::from(lv != 0)
            );
            assert_eq!(actor.status().personal_number(13)?, panel);
            assert_eq!(runtime.resources.attributes.cast_speed, cast);
        }
        if lv == 10 {
            let (room, owner) = party_with_loadout(&mut a, 9, 1, |a, id| mage(a, id, lv))?;
            for member in [&owner, &room.others[0].active] {
                assert_eq!(member.status().personal_number(13)?, panel);
                assert_eq!(member.player.runtime.resources.attributes.cast_speed, cast);
            }
        }
    }
    Ok(())
}
