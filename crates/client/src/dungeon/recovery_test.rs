//! 由 Python 启动，使用项目 PVF 和原房间装载，逐项核对可用集合与角色结果。
use super::*;
use dnf_game::character::{
    active_status::{ActiveStatus, ActiveStatusSource},
    attribute_record::AttributeRecord,
    item_cool_time::StackableCoolTimes,
};
use dnf_protocol::{
    dungeon::Notification,
    party::Party,
    peer::UseItemPacket,
    player::{CharacterDetails, CharacterStats, PlayerData},
};

/// 走角色的正式异常安装入口，等级和专有参数分开提供。
fn inflict(a: &mut ActiveCharacter, kind: ActiveStatus, level: i32) -> Result<()> {
    let r = &mut a.player.runtime;
    let args = kind.parameters(&r.resources.statuses.table, level, r.queue.object_flags);
    let source = ActiveStatusSource::character(r)?;
    assert!(r.set_active_status(kind, level, 5000, &args.parameters, source)?);
    Ok(())
}

/// 从独立词法清单读取预期总量，逐件走角色的实际恢复和解除入口，验证上限裁剪。
fn check_all_items(assets: &mut Assets, tsv: &str) -> Result<()> {
    let (_, mut actor) = meteor_test::setup(assets, 0)?;
    let hp = actor.player.runtime.attributes.integer("[hp max]")?;
    let mp = actor.player.skill_environment.maximum_mp;
    for row in tsv.lines() {
        let fields: Vec<_> = row.split('\t').collect();
        if fields[2] != "恢复" {
            continue;
        }
        let id: u32 = fields[0].parse()?;
        let item = *actor.catalog.1.stackables[&id].recovery.as_deref().unwrap();
        assert_eq!(item.minimum_level, fields[5].parse().ok(), "{id}");
        let mut end = 0;
        let mut expected = [1, 1];
        let mut status = None;
        for part in fields[8].split('[').skip(1) {
            let (tag, args) = part.split_once(']').unwrap();
            let args: Vec<_> = args.split_whitespace().collect();
            if tag == "active status recovery" {
                let rule = item.cure.unwrap();
                assert_eq!(rule.party, args[2] == "party", "{id}");
                assert_eq!(rule.level, args[1].parse::<i32>()?, "{id}");
                let name = rule.status.map_or("all", |n| {
                    dnf_pvf::active_status::NAMES[n].trim_matches(['[', ']'])
                });
                assert_eq!(name, args[0], "{id}");
                let kind = ActiveStatus::from_id(
                    rule.status.unwrap_or(ActiveStatus::Poison as usize) as i32,
                )?;
                inflict(&mut actor, kind, 1)?;
                status = Some(kind);
                continue;
            }
            let index = usize::from(tag == "mp recovery");
            let maximum = [hp, mp][index];
            let value: i32 = args[1].parse()?;
            let duration: i32 = args[2].parse()?;
            let total = match args[0] {
                "+" => value,
                "%" => (f64::from(maximum * value) * f64::from(0.01_f32)) as i32,
                _ => panic!("未知单位 {id}"),
            };
            expected[index] = (1 + total).min(maximum);
            end = end.max(duration);
        }
        actor.player.runtime.assign_hp(1, true);
        actor.player.usage.mp.value = 1;
        actor
            .effects
            .use_recovery(&mut actor.player, item, &assets.pvf, 0)?;
        if let Some(kind) = status {
            assert!(!actor.player.runtime.has_active_status(kind), "{id}");
        }
        actor.effects.advance_restores(&mut actor.player, end)?;
        assert_eq!(
            [actor.player.runtime.hp.value, actor.player.usage.mp.value],
            expected,
            "{id}"
        );
    }
    Ok(())
}

/// 物品工厂直接乘 0.3 与乘 30 再乘 0.01 的取整不同，按原始指令的上限 1000 样本检查。
fn check_factory_recovery(assets: &mut Assets) -> Result<()> {
    let (mut room, mut a) = meteor_test::setup(assets, 0)?;
    let hp = a.player.runtime.attributes.integer("[hp max]")?;
    a.player.skill_environment.maximum_mp = 1000;
    let mut times = StackableCoolTimes::default();
    for (id, duration, health, mana) in [(8, 1000, hp * 3 / 10, 300), (1085, 100, 0, 299)] {
        let stk = &a.catalog.1.stackables[&id];
        assert!(!stk.usable_in_dungeon(id, 0, 0));
        assert!(stk.usable_in_dungeon(id, 1, 0));
        a.player.runtime.assign_hp(1, true);
        a.player.usage.mp.value = 1;
        room.used_stackable(&mut a, &assets.pvf, id, 100, &mut times)?;
        for now in [0, duration / 2, duration, duration + 1] {
            a.effects.advance_restores(&mut a.player, now)?;
            let expected = |total| 1 + total * now.min(duration) / duration;
            assert_eq!(a.player.runtime.hp.value, expected(health), "{id} HP {now}");
            assert_eq!(a.player.usage.mp.value, expected(mana), "{id} MP {now}");
        }
    }
    let group = a.catalog.1.stackables[&1032].cool_time;
    assert!(times.cooling(1032, group, 10099));
    assert!(!times.cooling(1032, group, 10100));
    // 6500/6501 与 6516/6517 同为 50%，前者来自工厂并且时长只有后者的十分之一。
    for id in [6500, 6501, 6516, 6517, 6520, 6521, 6522, 6523, 6524, 6525] {
        let stk = &a.catalog.1.stackables[&id];
        assert!(!stk.usable_in_dungeon(id, 60, 0));
        let rule = stk.recovery.as_deref().unwrap();
        let (hp, amount) = rule.amounts().next().unwrap();
        assert_eq!(hp, matches!(id, 6500 | 6516 | 6520..=6522));
        assert_eq!(amount.duration_ms, if id < 6516 { 100 } else { 1000 });
        let value = match id {
            6520 | 6523 => 35,
            6521 | 6524 => 25,
            6522 | 6525 => 10,
            _ => 50,
        };
        assert!(
            matches!(amount.value, dnf_pvf::equipment::RecoveryValue::Percent(v) if v == value)
        );
    }
    Ok(())
}

/// 独立清单与 Rust 注册集合按编号比较，测试结束帧、等级门、组队和重放。
#[test]
#[ignore]
fn consumable_recovery() -> Result<()> {
    use ActiveStatus::*;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut room, mut a) = meteor_test::setup(&mut assets, 0)?;
    let tsv = std::fs::read_to_string(root.join("../docs/pvf-script/items/consumables.tsv"))?;
    let expected: std::collections::BTreeSet<u32> = tsv
        .lines()
        .filter_map(|row| {
            let mut fields = row.split('\t');
            let id = fields.next()?.parse().ok()?;
            matches!(fields.nth(1)?, "恢复" | "派生恢复").then_some(id)
        })
        .collect();
    let actual = a
        .catalog
        .1
        .stackables
        .iter()
        .filter_map(|(&id, s)| {
            s.recovery
                .as_ref()
                .is_some_and(|r| r.allowed_in_normal_dungeon(id, i32::MAX))
                .then_some(id)
        })
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(actual, expected);
    check_all_items(&mut assets, &tsv)?;
    check_factory_recovery(&mut assets)?;
    let mut times = StackableCoolTimes::default();
    let pvf = &assets.pvf;
    a.player.runtime.assign_hp(1, true);
    a.player.usage.mp.value = 1;
    room.used_stackable(&mut a, pvf, 1000, 100, &mut times)?;
    room.used_stackable(&mut a, pvf, 1002, 100, &mut times)?;
    assert!(times.cooling(1001, a.catalog.1.stackables[&1001].cool_time, 10099));
    assert!(!times.cooling(1001, a.catalog.1.stackables[&1001].cool_time, 10100));
    for (now, hp, mp) in [
        (0, 1, 1),
        (500, 26, 61),
        (500, 26, 61),
        (1010, 51, 121),
        (3000, 51, 121),
    ] {
        a.effects.advance_restores(&mut a.player, now)?;
        assert_eq!(
            (a.player.runtime.hp.value, a.player.usage.mp.value),
            (hp, mp)
        );
    }
    inflict(&mut a, Poison, 21)?;
    room.used_stackable(&mut a, pvf, 1150, 10100, &mut times)?;
    assert!(a.player.runtime.has_active_status(Poison));
    room.used_stackable(&mut a, pvf, 1008, 20100, &mut times)?;
    assert!(!a.player.runtime.has_active_status(Poison));
    assert_eq!(
        a.player
            .runtime
            .resources
            .statuses
            .outgoing
            .last()
            .unwrap()
            .level,
        0
    );
    inflict(&mut a, Poison, 55)?;
    inflict(&mut a, Bleeding, 56)?;
    inflict(&mut a, Haste, 1)?;
    room.used_stackable(&mut a, pvf, 7431, 30100, &mut times)?;
    assert!(!a.player.runtime.has_active_status(Poison));
    assert!(a.player.runtime.has_active_status(Bleeding));
    assert!(!a.player.runtime.has_active_status(Haste));
    let hp = a.player.runtime.attributes.integer("[hp max]")?;
    let mp = a.player.skill_environment.maximum_mp;
    a.effects.advance_restores(&mut a.player, 5000)?;
    assert_eq!(a.player.runtime.hp.value, 51 + (hp - 1) / 5);
    assert_eq!(a.player.usage.mp.value, 121 + (mp - 1) / 5);
    room.used_stackable(&mut a, pvf, 1089, 40100, &mut times)?;
    assert!(!a.player.runtime.has_active_status(Bleeding));
    let (_, doc) = dnf_pvf::character::Document::for_job(pvf, 0)?;
    let party = Party {
        id: 1,
        title: 0,
        capacity: 4,
        members: [Some(a.actor_id), Some(11), None, None],
        leader: 0,
    };
    let mut data = PlayerData::default();
    data.details.push(CharacterDetails {
        actor_id: 11,
        experience: 0,
        stats: CharacterStats::new(AttributeRecord::for_level(&doc, 50, 0)?.wire(100))?,
        equipment: vec![],
        skills: vec![],
        creature_level: 0,
        extensions: [0; 3],
    });
    let member = Character {
        slot: 11,
        name: String::new(),
        job: 0,
        growth: 0,
        level: 50,
        pvp_grade: 0,
        appearance: vec![],
    };
    room.install_party(
        &mut assets,
        Some(party),
        a.actor_id,
        &[(11, member)].into(),
        &data,
        0,
    )?;
    room.await_finish()?;
    let pvf = &assets.pvf;
    room.confirm(
        &assets,
        &MapCatalog::load(pvf)?,
        &Notification::FinishLoading.frame()?,
        0,
    )?;
    let identity = room.others[0]
        .active
        .player
        .runtime
        .network_identity
        .unwrap();
    let packet = UseItemPacket {
        identity,
        item: 1010,
        time: 1000,
    };
    inflict(&mut a, Poison, 20)?;
    assert!(!room.receive(12, packet.message(), &mut a, pvf)?);
    assert!(a.player.runtime.has_active_status(Poison));
    assert!(room.receive(11, packet.message(), &mut a, pvf)?);
    assert!(!a.player.runtime.has_active_status(Poison));
    inflict(&mut a, Poison, 20)?;
    assert!(!room.receive(11, packet.message(), &mut a, pvf)?);
    assert!(a.player.runtime.has_active_status(Poison));
    room.used_stackable(&mut a, pvf, 1074, 50100, &mut times)?;
    assert!(!a.player.runtime.has_active_status(Poison));
    assert_eq!(
        room.outgoing.last().unwrap().opcode,
        dnf_protocol::peer::USE_ITEM
    );
    // 同伴使用雷米只回放 HP、MP 两份动画，重复包不追加，资源等 0C/0D 同步。
    let remy = UseItemPacket {
        identity,
        item: 8,
        time: 50101,
    };
    let remote = &mut room.others[0].active.player;
    remote.runtime.assign_hp(1, false);
    remote.usage.mp.value = 1;
    let before = remote.effects.recovery.len();
    assert!(room.receive(11, remy.message(), &mut a, pvf)?);
    assert!(!room.receive(11, remy.message(), &mut a, pvf)?);
    let remote = &mut room.others[0].active;
    assert_eq!(remote.player.effects.recovery.len(), before + 2);
    remote.effects.advance_restores(&mut remote.player, 1000)?;
    assert_eq!(
        (remote.player.runtime.hp.value, remote.player.usage.mp.value),
        (1, 1)
    );
    // 39h 必须紧随同一席位已登记的物品，重复的创建不能生成第二名商人。
    let npc = dnf_protocol::peer::SummonNpcPacket {
        index: 1000,
        uid: 202,
        right: true,
        position: [300, 300, 0],
    };
    assert!(!room.receive(11, npc.message(), &mut a, pvf)?);
    let summon = UseItemPacket {
        identity,
        item: 2600154,
        time: 60100,
    };
    assert!(room.receive(11, summon.message(), &mut a, pvf)?);
    assert!(!room.receive(12, npc.message(), &mut a, pvf)?);
    assert!(room.receive(11, npc.message(), &mut a, pvf)?);
    assert!(!room.receive(11, npc.message(), &mut a, pvf)?);
    assert_eq!(room.npcs.len(), 1);
    // 远端物品使用通知只建立等待中的召唤，不抢先生成战斗对象。
    for (id, time) in [(1015, 70100), (1145, 80100)] {
        let summon = UseItemPacket {
            identity,
            item: id,
            time,
        };
        assert!(room.receive(11, summon.message(), &mut a, pvf)?);
        assert!(!room.receive(11, summon.message(), &mut a, pvf)?);
    }
    assert_eq!(room.summons.0.len(), 2);
    assert!(
        room.summons
            .0
            .iter()
            .all(|s| s.owner == identity && !s.in_battle)
    );
    Ok(())
}
