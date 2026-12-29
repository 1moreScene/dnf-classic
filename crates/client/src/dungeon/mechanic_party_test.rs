//! 708C36 的蓄力 WORD 与法师空目标表均为 1Ah 的两个零字节，收包必须先按实际来源分派。
use super::*;
use dnf_game::{
    ai_character::Scripts, character::attribute_record::AttributeRecord, dungeon::battle::Apc,
};
use dnf_protocol::{
    dungeon::{MapMonster, Notification},
    party::Party,
    peer::{
        ObjectMessage, SetStatePacket, SkillEffectPacket, SkillTargetPacket, SummonMonster,
        SummonPacket, passive_network,
    },
    player::{CharacterStats, PlayerData},
};
use std::sync::Arc;

/// 用原 AIC 10618 的动作、装备、职业和控制权，仅向测试用的已学列表添入 28。
fn observer_apc(assets: &Assets, local: &ActiveCharacter) -> Result<Apc> {
    let a = &assets.pvf;
    let values = dnf_pvf::monster::ai::OperatingValues::load(a)?;
    let mut scripts = Scripts::load(a, &values, "aicharacter/_weresist/gunner/tempi/body.aic", 0)?;
    assert_eq!(scripts.character.profile.identity.job, 2);
    scripts.character.profile.skills.push([28, 1]);
    let info = MapMonster {
        prefix: 0,
        list_index: 0,
        monster_unique_id: 30000,
        monster_index: 10618,
        monster_level: scripts.character.profile.identity.level,
        monster_type: 5,
        is_box_monster: 0,
        box_index: 0,
    };
    Apc::from_scripts(
        a,
        &local.catalog,
        &local.equipment_rules,
        Arc::new(scripts),
        info,
        local.player.runtime.position(),
        100,
        0,
    )
}

/// 通过房间 05h 入口切换对应角色和 APC 的实际动作，保留发送人和被控制对象不同的情况。
fn enter(
    room: &mut DungeonScene,
    local: &mut ActiveCharacter,
    assets: &Assets,
    sender: u16,
    identity: [u16; 2],
    state: u8,
    arguments: Vec<i32>,
) -> Result<()> {
    let packet = ObjectMessage::State(SetStatePacket {
        network_id: identity[0],
        object_id: identity[1],
        state,
        arguments,
    })
    .message()?;
    assert!(
        room.receive(sender, packet, local, &assets.pvf)?,
        "sender={sender} identity={identity:?} state={state}"
    );
    Ok(())
}

/// 同一副本内保留男枪手、法师和男枪手 APC，验证技能号、长度相同的两种协议与错误席位。
#[test]
fn mechanic_party_ez8_and_dispel() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut room, mut local) =
        benchmark_room::setup_monsters(&mut assets, 0, 0, benchmark_room::LORIEN)?;
    let (gunner, mage) = (11, 22);
    let party = Party {
        id: 1,
        title: 0,
        capacity: 4,
        members: [Some(gunner), Some(local.actor_id), Some(mage), None],
        leader: 0,
    };
    let mut characters = std::collections::BTreeMap::new();
    let mut data = PlayerData::default();
    for (sender, job, growth, weapon) in [(gunner, 2, 3, 31337), (mage, 3, 0, 33023)] {
        let mut ch = room.view.character.clone();
        ch.job = job;
        ch.level = 60;
        ch.growth = growth;
        ch.appearance = dnf_protocol::default_appearance(job)?;
        let hand = ch
            .appearance
            .iter_mut()
            .find(|a| a.slot == 9)
            .context("missing weapon")?;
        hand.item = weapon;
        hand.look = weapon;
        let mut details = benchmark_room::swordman_details(&assets, sender, 60)?;
        let (_, doc) = dnf_pvf::character::Document::for_job(&assets.pvf, job)?;
        details.stats =
            CharacterStats::new(AttributeRecord::for_level(&doc, 60, ch.grow_type())?.wire(100))?;
        details.skills = vec![[28, 1]];
        details.equipment[0].id = weapon;
        details.equipment[0].look = weapon;
        characters.insert(sender, ch);
        data.details.push(details);
    }
    let apc = observer_apc(&assets, &local)?;
    let apc_id = apc.identity();
    room.combat.battle.apcs.push(apc);
    room.install_party(
        &mut assets,
        Some(party),
        local.actor_id,
        &characters,
        &data,
        0,
    )?;
    room.await_finish()?;
    room.confirm(
        &assets,
        &MapCatalog::load(&assets.pvf)?,
        &Notification::FinishLoading.frame()?,
        0,
    )?;
    let role = [0x111, gunner];
    let caster = [0x111, mage];
    let charge = |identity, elapsed: u16| {
        SkillEffectPacket {
            identity,
            skill: 28,
            data: elapsed.to_le_bytes(),
        }
        .message()
    };
    let empty = SkillTargetPacket {
        identity: caster,
        skill: 28,
        targets: vec![],
    }
    .message()?;
    assert_eq!(empty, charge(caster, 0));
    assert!(!room.receive(mage, empty.clone(), &mut local, &assets.pvf)?);
    for (n, id) in [role, apc_id].into_iter().enumerate() {
        let p = if id == role {
            &room
                .others
                .iter()
                .find(|m| m.active.actor_id == gunner)
                .unwrap()
                .active
                .player
        } else {
            &room.combat.battle.apcs[0].player
        };
        let [x, y, _] = p.runtime.position();
        let right =
            p.runtime.resources.facing == dnf_game::character::movement::MovementDirection::Right;
        let x = x + if right { 30 } else { -30 };
        let mut modifier = p.skill_environment.modifier.clone();
        let s = &p.runtime.skills.skills[&28];
        let limit = u16::try_from(s.static_data(0, Some(&mut modifier)))?;
        let level = u8::try_from(s.level_data(0, s.level, Some(&mut modifier)))?;
        let robot = [passive_network(party.seat(gunner).unwrap()), 500 + n as u16];
        let team = if id == role {
            0
        } else {
            room.combat.battle.apcs[0].team
        };
        let mut batch = SummonPacket {
            channel: false,
            source: id,
            inherited: 0,
            team,
            monsters: vec![SummonMonster {
                index: 60003,
                level,
                identity: robot,
                direction: right.into(),
                position: [x as i16, y as i16, 0],
                action: 0,
                data: vec![],
                parameters: None,
                factory_argument: 0,
                field_2d50: 0,
            }],
        };
        assert!(!room.receive(gunner, charge(id, 0), &mut local, &assets.pvf)?);
        enter(
            &mut room,
            &mut local,
            &assets,
            gunner,
            id,
            29,
            vec![28, x, y, -1],
        )?;
        // 只有 1Ah 的实际蓄力已到达才有资格生成这个 Ez-8。
        assert!(!room.receive(gunner, batch.message()?, &mut local, &assets.pvf)?);
        assert!(!room.receive(mage, charge(id, 0), &mut local, &assets.pvf)?);
        assert!(!room.receive(gunner, charge(id, limit + 1), &mut local, &assets.pvf)?);
        let elapsed = if id == role { 0 } else { limit };
        assert!(room.receive(gunner, charge(id, elapsed), &mut local, &assets.pvf)?);
        assert!(!room.receive(gunner, charge(id, elapsed), &mut local, &assets.pvf)?);
        // 16h 的直接来源是正在设置机器人的角色。APC 和玩家都用控制席的编号域。
        assert!(!room.receive(mage, batch.message()?, &mut local, &assets.pvf)?);
        batch.monsters[0].identity[0] = passive_network(party.seat(mage).unwrap());
        assert!(!room.receive(gunner, batch.message()?, &mut local, &assets.pvf)?);
        batch.monsters[0].identity = robot;
        assert!(room.receive(gunner, batch.message()?, &mut local, &assets.pvf)?);
        assert!(!room.receive(gunner, batch.message()?, &mut local, &assets.pvf)?);
        batch.monsters[0].identity[1] += 10;
        assert!(!room.receive(gunner, batch.message()?, &mut local, &assets.pvf)?);
        assert_eq!(room.combat.battle.monsters.len(), n + 1);
        let installed = &room.combat.battle.monsters[n];
        assert_eq!(installed.source(), Some(id));
        assert_eq!(installed.team(), team);
        assert_eq!(installed.identity(), robot);
        assert_eq!(installed.info.monster_index, 60003);
        assert_eq!(installed.info.monster_level, level);
    }
    for args in [vec![0, 0, 28, 1000, 500, 2, 4, 4], vec![1]] {
        enter(&mut room, &mut local, &assets, mage, caster, 10, args)?;
    }
    assert!(!room.receive(gunner, empty.clone(), &mut local, &assets.pvf)?);
    assert!(room.receive(mage, empty.clone(), &mut local, &assets.pvf)?);
    assert!(!room.receive(mage, empty, &mut local, &assets.pvf)?);
    Ok(())
}
