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
    let (_, mut actor) = room_fixture_test::setup(assets, 0)?;
    let hp = actor.player.runtime.attributes.integer("[hp max]")?;
    let mp = actor.player.skill_environment.maximum_mp;
    for row in tsv.lines() {
        let fields: Vec<_> = row.split('\t').collect();
        if fields[2] != "恢复" && !fields[2].starts_with("恢复及属性变化") {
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
            if tag == "my status" {
                let rule = item.my_status.unwrap();
                assert_eq!(
                    dnf_pvf::active_status::NAMES[rule.status].trim_matches(['[', ']']),
                    args[0]
                );
                assert_eq!(rule.chance, args[1].parse::<u32>()?);
                assert_eq!(rule.duration_ms, args[2].parse::<i32>()?);
                assert_eq!(rule.level, args[3].parse::<i32>()?);
                assert_eq!(
                    rule.parameter,
                    args.get(4)
                        .map(|v| v.parse::<i32>())
                        .transpose()?
                        .or_else(|| (args[0] == "confuse").then_some(0))
                );
                continue;
            }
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
            if !matches!(tag, "hp recovery" | "mp recovery") {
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
            .use_recovery(&mut actor.player, item, None, &assets.pvf, 0)?;
        if let Some(kind) = status {
            // 47EDBD 是带符号比较。all -1 与指定异常的 -1 判定不同。
            let retained = item.cure.is_some_and(|r| r.status.is_none() && r.level < 1);
            assert_eq!(
                actor.player.runtime.has_active_status(kind),
                retained,
                "{id}"
            );
        }
        actor.effects.advance_restores(&mut actor.player, end)?;
        actor.player.runtime.clear_active_statuses(false)?;
        assert_eq!(
            [actor.player.runtime.hp.value, actor.player.usage.mp.value],
            expected,
            "{id}"
        );
    }
    Ok(())
}

/// 固定系统毫秒并反查 92B830 的种子，让每个边界经过实际随机入口。
fn force_roll(actor: &mut ActiveCharacter, roll: u32) {
    use dnf_game::random::SeededRandom;
    let damage = &mut actor.player.runtime.damage;
    damage.clock = || 0;
    damage.random.borrow_mut().seed = (0..)
        .find(|&seed| SeededRandom { seed }.next_value() % 100 == roll)
        .unwrap();
}

/// 逐件核对百分数两侧的控制端结果。解除冰冻不要求当前存在冰冻，均走原返回分支。
fn check_food(assets: &mut Assets) -> Result<dnf_protocol::peer::ActiveStatusPacket> {
    use ActiveStatus::*;
    let (mut room, mut a) = room_fixture_test::setup(assets, 0)?;
    let mut sleep = None;
    for (id, kind, chance, parameter) in [
        (1013, Poison, 10, Some(90)),
        (1079, Poison, 10, Some(275)),
        (1061, Sleep, 100, None),
        (1080, Confuse, 10, Some(1)),
        (1081, Sleep, 10, None),
        (1090, Stun, 10, None),
        (7194, Stun, 5, None),
        (7422, Stun, 5, None),
    ] {
        let stk = &a.catalog.1.stackables[&id];
        let rule = stk.recovery.as_deref().unwrap().my_status.unwrap();
        if stk.minimum_level > 0 {
            assert!(!stk.usable_in_dungeon(id, stk.minimum_level - 1, 0));
        }
        assert!(stk.usable_in_dungeon(id, stk.minimum_level, 0));
        // 先在与异常同级的使用者身上检查概率，等级差导致时长归零另测。
        a.player.runtime.level = rule.level.try_into()?;
        for roll in [chance - 1, chance].into_iter().filter(|&r| r < 100) {
            a.player.runtime.clear_active_statuses(false)?;
            a.player.runtime.resources.statuses.outgoing.clear();
            force_roll(&mut a, roll);
            room.used_stackable(&mut a, &assets.pvf, id, 100, &mut Default::default())?;
            let r = &a.player.runtime;
            assert_eq!(r.has_active_status(kind), roll < chance, "{id} {roll}");
            let messages = &r.resources.statuses.outgoing;
            assert_eq!(messages.len(), usize::from(roll < chance), "{id}");
            if let Some(message) = messages.first() {
                assert_eq!(message.source, r.network_identity);
                assert_eq!(Some(message.target), r.network_identity);
                assert_eq!(message.level as i32, rule.level);
                assert_eq!(message.status, kind as u8);
                if id == 1061 {
                    sleep = Some(message.clone());
                }
                assert_eq!(
                    message.parameters,
                    parameter.into_iter().collect::<Vec<i16>>()
                );
                assert_eq!(
                    dnf_protocol::peer::ActiveStatusPacket::decode_body(&message.message()?.body)?,
                    *message
                );
            }
        }
    }
    // 25 级睡眠在等级差 -19 时仍有效，-20 时持续时间已归零，不能发送新增状态。
    for level in [44, 45, 50] {
        a.player.runtime.level = level;
        a.player.runtime.clear_active_statuses(false)?;
        a.player.runtime.resources.statuses.outgoing.clear();
        room.used_stackable(&mut a, &assets.pvf, 1061, 100, &mut Default::default())?;
        assert_eq!(a.player.runtime.has_active_status(Sleep), level == 44);
        // 4BF9E0 在 +42C 返回后仍发送 0E，时长归零时对端接收的是等级零的解除。
        let packets = &a.player.runtime.resources.statuses.outgoing;
        assert_eq!(packets.len(), 1);
        assert_eq!(packets[0].status, Sleep as u8);
        assert_eq!(packets[0].level, if level == 44 {25} else {0});
        assert_eq!(packets[0].duration > 0, level == 44);
    }
    for frozen in [true, false] {
        if frozen {
            inflict(&mut a, Freeze, 1)?;
        }
        force_roll(&mut a, 0);
        room.used_stackable(&mut a, &assets.pvf, 1137, 100, &mut Default::default())?;
        assert!(!a.player.runtime.has_active_status(Freeze));
        assert!(!a.player.runtime.has_active_status(Confuse));
    }
    Ok(sleep.expect("缺少睡眠贝肉的控制端状态请求"))
}

/// 物品工厂直接乘 0.3 与乘 30 再乘 0.01 的取整不同，按原始指令的上限 1000 样本检查。
fn check_factory_recovery(assets: &mut Assets) -> Result<()> {
    let (mut room, mut a) = room_fixture_test::setup(assets, 0)?;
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
    for (id, roll, health, mana) in [
        (7102, 0, 500, 300),
        (7185, 50, 0, 400),
        (7185, 51, (hp as f32 * 0.4) as i32, 0),
    ] {
        force_roll(&mut a, roll);
        a.player.runtime.assign_hp(1, true);
        a.player.usage.mp.value = 1;
        let before = a.player.effects.recovery.len();
        room.used_stackable(&mut a, &assets.pvf, id, 100, &mut times)?;
        assert_eq!(
            a.player.effects.recovery.len() - before,
            if id == 7102 { 2 } else { 1 }
        );
        for now in [500, 1000] {
            a.effects.advance_restores(&mut a.player, now)?;
            assert_eq!(a.player.runtime.hp.value, (1 + health * now / 1000).min(hp));
            assert_eq!(a.player.usage.mp.value, 1 + mana * now / 1000);
        }
    }
    // 两份恢复实例从同一时刻开始，一秒后短效结束，长效继续按累计量结算。
    for id in [7175, 7176] {
        a.player.runtime.assign_hp(1, true);
        a.player.usage.mp.value = 1;
        room.used_stackable(&mut a, &assets.pvf, id, 100, &mut times)?;
        for now in [500, 1000, 150000, 300000, 300001] {
            a.effects.advance_restores(&mut a.player, now)?;
            let total = |max: i32| {
                let burst = (max as f32 * 0.2) as i32;
                (1 + burst * now.min(1000) / 1000 + now.min(300000) * 600 / 300000).min(max)
            };
            assert_eq!(a.player.runtime.hp.value, if id == 7175 {total(hp)} else {1});
            assert_eq!(a.player.usage.mp.value, if id == 7176 {total(1000)} else {1});
        }
    }
    for (id, duration) in [(1142, 600000), (2600022, 60000)] {
        let (mut room, mut actor) = room_fixture_test::setup(assets, 0)?;
        room.used_stackable(&mut actor, &assets.pvf, id, 0, &mut times)?;
        for now in [0, duration - 1, duration] {
            actor.effects.buffs.sync(&mut actor.player, &assets.pvf, now)?;
            assert_eq!(actor.player.runtime.resources.motions.damage_type() == 1, now < duration);
        }
    }
    let group = a.catalog.1.stackables[&1032].cool_time;
    assert!(times.cooling(1032, group, 10099));
    assert!(!times.cooling(1032, group, 10100));
    // 6500/6501 与 6516/6517 同为 50%，前者来自工厂并且时长只有后者的十分之一。
    for id in [6500, 6501, 6516, 6517, 6520, 6521, 6522, 6523, 6524, 6525] {
        let stk = &a.catalog.1.stackables[&id];
        assert!(!stk.usable_in_dungeon(id, 60, 0));
        assert!(stk.usable_in_room(id,60,0,Some(true)));
        assert!(stk.usable_in_room(id,60,0,Some(false)));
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

/// 5AAEF0 解除高等级异常和加速。普通消耗只启动组冷却，恶毒药剂抵消四抗直至到期。
#[test]
fn tower_consumable_factory() -> Result<()> {
    use ActiveStatus::{Haste, Poison};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut room, mut a) = room_fixture_test::setup(&mut assets, 0)?;
    let mut times = StackableCoolTimes::default();
    inflict(&mut a, Poison, 55)?;
    inflict(&mut a, Haste, 1)?;
    room.used_stackable(&mut a, &assets.pvf, 6512, 0, &mut times)?;
    assert!(!a.player.runtime.has_active_status(Poison));
    assert!(!a.player.runtime.has_active_status(Haste));
    for id in 6507..=6510 {
        let now = (id as i32 - 6506) * 10000;
        let rule = a.catalog.1.stackables[&id].cool_time;
        assert!(!times.cooling(id, rule, now));
        room.used_stackable(&mut a, &assets.pvf, id, now, &mut times)?;
        assert!(times.cooling(id, rule, now + 9999));
        assert_eq!(a.projection.status_icons(0).count(), 0);
    }
    let tags = &dnf_pvf::character::ATTRIBUTE_TAGS[6..10];
    for name in tags {
        a.player.runtime.attributes.set_base(name, 38)?;
    }
    let now = a.player.runtime.resources.now_ms;
    room.used_stackable(&mut a, &assets.pvf, 6513, 50000, &mut times)?;
    for (dt, expected) in [(29999, 0), (30000, 38)] {
        a.projection.expire_stats(&mut a.player.runtime.attributes, now + dt)?;
        for name in tags {
            assert_eq!(a.player.runtime.attributes.integer(name)?, expected);
        }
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
    let (mut room, mut a) = room_fixture_test::setup(&mut assets, 0)?;
    let tsv = std::fs::read_to_string(root.join("../docs/pvf-script/items/consumables.tsv"))?;
    let expected: std::collections::BTreeSet<u32> = tsv
        .lines()
        .filter_map(|row| {
            let mut fields = row.split('\t');
            let id = fields.next()?.parse().ok()?;
            let scope = fields.nth(1)?;
            (matches!(scope, "特殊状态解除" | "恢复" | "派生恢复" | "派生恢复及属性变化")
                || scope.starts_with("恢复及属性变化"))
            .then_some(id)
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
    let source = room.combat.battle.monsters[0].object_candidate().context("missing monster")?;
    for (id, level) in [(1174, 20), (1175, 40), (1176, 60), (1177, 20), (1178, 40), (1179, 60)] {
        let rule = *a.catalog.1.stackables[&id].recovery.as_deref().unwrap();
        a.player.limit_control(&assets.pvf, 1000, 0)?;
        a.player.runtime.attach_object_appendage(&assets.pvf, source,
            dnf_game::action::Appendage::MindControl([60, 500, 1]), 0)?;
        for basis in [None, Some(0), Some(level + 1), Some(level)] {
            a.effects.use_recovery(&mut a.player, rule, basis, &assets.pvf, 0)?;
            let armed = basis != Some(level);
            assert_eq!(a.player.skill_environment.limit_control_start.is_some(), armed || id < 1177);
            assert_eq!(a.player.runtime.appendages.layers().next().is_some(), armed || id >= 1177);
        }
        a.player.runtime.leave_room_objects(0)?;
    }
    let mut sleep = check_food(&mut assets)?;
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
    // 18h 即使必定触发睡眠，也要等控制端 0E 才安装一次。
    let food = UseItemPacket {
        identity,
        item: 1061,
        time: 50102,
    };
    assert!(room.receive(11, food.message(), &mut a, pvf)?);
    assert!(!room.receive(11, food.message(), &mut a, pvf)?);
    assert!(
        !room.others[0]
            .active
            .player
            .runtime
            .has_active_status(Sleep)
    );
    // 复用同级使用者实际产生的请求，报文内已完成等级换算，接收端不得再算一次。
    sleep.target = identity;
    sleep.source = Some(identity);
    assert!(room.receive(11, sleep.message()?, &mut a, pvf)?);
    let r = &room.others[0].active.player.runtime;
    assert!(r.has_active_status(Sleep));
    assert!(r.resources.statuses.outgoing.is_empty());
    assert!(!a.player.runtime.has_active_status(Sleep));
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
    // 18、15、13、17 分别建立许可、绑定范围对象、附魔和销毁。边界外的一名队友不能获得效果。
    use dnf_protocol::peer::{
        DestroyObjectPacket, HitPacket, ObjectMessage, StationaryObjectPacket, passive_network,
    };
    let local_id = a.player.runtime.network_identity.unwrap();
    let set = |m: &mut ActiveCharacter, x: f32| {
        m.player.runtime.physics.axes[0].position = x;
        m.player.runtime.physics.axes[1].position = 200.;
    };
    set(&mut a, 300.);
    set(&mut room.others[0].active, 451.);
    room.outgoing.clear();
    room.used_stackable(&mut a, pvf, 1017, 90000, &mut times)?;
    assert_eq!(
        room.outgoing.iter().map(|m| m.opcode).collect::<Vec<_>>(),
        [0x18, 0x15, 0x13, 0x17]
    );
    assert_eq!(a.player.runtime.resources.enchantments.len(), 1);
    assert!(
        room.others[0]
            .active
            .player
            .runtime
            .resources
            .enchantments
            .is_empty()
    );
    set(&mut room.others[0].active, 450.);
    room.outgoing.clear();
    room.used_stackable(&mut a, pvf, 1018, 100000, &mut times)?;
    assert_eq!(
        room.outgoing.iter().map(|m| m.opcode).collect::<Vec<_>>(),
        [0x18, 0x15, 0x13, 0x13, 0x17]
    );
    assert_eq!(
        room.others[0]
            .active
            .player
            .runtime
            .resources
            .enchantments
            .len(),
        1
    );
    let mut packet = StationaryObjectPacket::<12>::decode_body(&room.outgoing[1].body)?;
    packet.owner = Some(identity);
    packet.identity = [passive_network(room.others[0].seat), 77];
    packet.position = [450, 200, 0];
    let use_item = UseItemPacket {
        identity,
        item: 1018,
        time: 120000,
    };
    assert!(room.receive(11, use_item.message(), &mut a, pvf)?);
    // 5600 的快捷格 3、4 分别登记火、冰药剂。同一远端席位同时持有玩家和 APC 两张许可。
    let apc_id = [0x111, 30000];
    let values = dnf_pvf::monster::ai::OperatingValues::load(pvf)?;
    let scripts = std::sync::Arc::new(dnf_game::ai_character::Scripts::load(
        pvf, &values, "aicharacter/fighter/eva/eva.aic", 0)?);
    let mut eva = dnf_game::dungeon::battle::Apc::from_scripts(
        pvf, &a.catalog, &a.equipment_rules, scripts.clone(), dnf_protocol::dungeon::MapMonster {
            prefix: 0, list_index: 0, monster_unique_id: apc_id[1], monster_index: 5600,
            monster_level: scripts.character.profile.identity.level, monster_type: 5,
            is_box_monster: 0, box_index: 0,
        }, [450, 200, 0], 100, 0)?;
    eva.master = Some(11);
    room.combat.battle.apcs.push(eva);
    let potion = UseItemPacket { identity: apc_id, item: 1018, time: 100 };
    assert!(!room.receive(12, potion.message(), &mut a, pvf)?);
    assert!(room.receive(11, potion.message(), &mut a, pvf)?);
    assert!(!room.receive(11, potion.message(), &mut a, pvf)?);
    assert_eq!(room.others[0].circles.len(), 2);
    let mut apc_cast = packet.clone();
    apc_cast.owner = Some(apc_id);
    apc_cast.identity[1] = 78;
    assert!(room.receive(11, apc_cast.message(), &mut a, pvf)?);
    let mut apc_hit = HitPacket {
        attacker: apc_cast.identity, target: local_id, contact_x_bits: 0,
        contact_remaining: [0; 5], stuck: false, random_seed: 0,
    };
    assert!(!room.receive(11, ObjectMessage::Hit(apc_hit.clone()).message()?, &mut a, pvf)?);
    apc_hit.target = apc_id;
    assert!(room.receive(11, ObjectMessage::Hit(apc_hit.clone()).message()?, &mut a, pvf)?);
    assert!(!room.receive(11, ObjectMessage::Hit(apc_hit).message()?, &mut a, pvf)?);
    assert!(room.receive(11, DestroyObjectPacket(apc_cast.identity).message(), &mut a, pvf)?);
    assert_eq!(room.others[0].circles.len(), 1);
    let eva = room.combat.battle.apcs.pop().unwrap();
    assert_eq!(eva.player.runtime.resources.enchantments.len(), 1);
    let mut forged = packet.clone();
    forged.data[0] ^= 1;
    assert!(!room.receive(11, forged.message(), &mut a, pvf)?);
    assert!(room.receive(11, packet.message(), &mut a, pvf)?);
    assert!(!room.receive(11, packet.message(), &mut a, pvf)?);
    let hit = ObjectMessage::Hit(HitPacket {
        attacker: packet.identity,
        target: local_id,
        contact_x_bits: 0,
        contact_remaining: [0; 5],
        stuck: false,
        random_seed: 0,
    });
    assert!(room.receive(11, hit.message()?, &mut a, pvf)?);
    assert_eq!(a.player.runtime.resources.enchantments.len(), 1);
    let now = a.player.runtime.resources.now_ms;
    assert_eq!(
        a.player.runtime.resources.enchantments[0].color(now.wrapping_add(250)),
        Some((2, [0, 0, 255, 220]))
    );
    assert!(!room.receive(11, hit.message()?, &mut a, pvf)?);
    assert!(room.receive(
        11,
        DestroyObjectPacket(packet.identity).message(),
        &mut a,
        pvf
    )?);
    assert!(room.others[0].circles.is_empty());
    let attack = a.player.runtime.attributes.integer("[physical attack]")?;
    let party = UseItemPacket {
        identity,
        item: 1028,
        time: 140000,
    };
    assert!(room.receive(11, party.message(), &mut a, pvf)?);
    assert_eq!(
        a.player.runtime.attributes.integer("[physical attack]")?,
        attack + 15
    );
    assert_eq!(room.summons.0.len(), 2);
    assert!(
        room.summons
            .0
            .iter()
            .all(|s| s.owner == identity && !s.in_battle)
    );
    // 两个不同物品的成功和失败由 18h 时间决定。远端仅重放一次，不能本地扣血或加血。
    let now = a.player.runtime.resources.now_ms;
    for (item, time, good) in [(7575, 150070, true), (2600011, 160051, false)] {
        let coin = UseItemPacket { identity, item, time };
        assert!(room.receive(11, coin.message(), &mut a, pvf)?);
        assert!(!room.receive(11, coin.message(), &mut a, pvf)?);
        let member = &mut room.others[0].active;
        let before = member.player.effects.recovery.len();
        let hp = member.player.runtime.hp.value;
        let tick = now + 2000;
        member.effects.advance_fortune_coins(&mut member.player, pvf, tick)?;
        member.effects.advance_restores(&mut member.player, tick + 100)?;
        assert_eq!(member.player.effects.recovery.len(), before + usize::from(good));
        assert_eq!(member.player.runtime.hp.value, hp);
    }
    // 18h 只给使用者登记，接收席不能自行复活、主动创建冲击波或重放迟到的致死 HP。
    let blessing = UseItemPacket { identity, item: 2600020, time: 170_100 };
    assert!(room.receive(11, blessing.message(), &mut a, pvf)?);
    assert!(!room.receive(11, blessing.message(), &mut a, pvf)?);
    assert_eq!(a.effects.holy_blessing_remaining(now), None);
    assert_eq!(room.others[0].active.effects.holy_blessing_remaining(now), Some(1_200_000));
    for state in [0, 2, 2] {
        let frame = Frame {
            kind: 0, opcode: dnf_protocol::dungeon::CHANGE_CHARAC_LIVE, body: vec![11, 0, state],
        };
        room.battle_frame(&mut assets, &frame, 0, &mut a)?;
        assert_eq!(room.others[0].active.player.runtime.hp.dead, state == 0);
    }
    let late = dnf_protocol::peer::HpPacket { identity, requested: 0, decrease: 1 };
    assert!(!room.receive(11, late.message(), &mut a, &assets.pvf)?);
    let member = &room.others[0].active;
    assert_eq!(member.effects.holy_blessing_remaining(now), None);
    let p = &member.player;
    assert_eq!(p.runtime.hp.value, p.runtime.attributes.integer("[hp max]")? / 3);
    assert_eq!(p.usage.mp.value, p.skill_environment.maximum_mp / 3);
    assert!(!p.objects.instances.iter().any(|o| o.definition.index == 48001));
    assert_eq!(room.revivals, 0);
    Ok(())
}

/// 5924D0 与 593650 在阈值、动画末毫秒、第一次回调和再次推进时均不能重复结算。
#[test]
#[ignore]
fn consumable_fortune() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for (id, time, good, rate) in [
        (1047, 1, true, f64::from(0.2_f32)),
        (1047, 2, false, f64::from(0.15_f32)),
        (7575, 70, true, 40. * f64::from(0.01_f32)),
        (7575, 71, false, 10. * f64::from(0.01_f32)),
        (2600011, 50, true, 30. * f64::from(0.01_f32)),
        (2600011, 51, false, 25. * f64::from(0.01_f32)),
    ] {
        let (mut room, mut a) = room_fixture_test::setup(&mut assets, 0)?;
        assets.sprite("Common/Etc/FortuneCoin.img", 0)?;
        assets.sprite("Common/CommonEffect/ThunderBolt1.img", 0)?;
        let max = a.player.runtime.attributes.integer("[hp max]")?;
        let begin = max / 2;
        a.player.runtime.assign_hp(begin, true);
        let now = a.player.runtime.resources.now_ms;
        let path = if good { "common/etc/animation/fortunecoingood.ani" }
                   else { "common/etc/animation/fortunecoinbad.ani" };
        let end = now + assets.game_animation(path)?.duration_ms();
        let mut times = StackableCoolTimes::default();
        room.used_stackable(&mut a, &assets.pvf, id, time, &mut times)?;
        let amount = (f64::from(max) * rate) as i32;
        for tick in [end, end + 1, end + 101, end + 2200] {
            a.effects.advance_fortune_coins(&mut a.player, &assets.pvf, tick)?;
            a.effects.advance_restores(&mut a.player, tick)?;
            let expected = if tick == end || (good && tick == end + 1) { begin }
                else if good { begin + amount } else { begin - amount };
            assert_eq!(a.player.runtime.hp.value, expected, "item {id} time {time} tick {tick}");
        }
    }
    Ok(())
}
