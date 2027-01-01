//! 由 tests/mysql_database.py 创建隔离库，调用真实的选角、房间、扣费和成长入口。
use super::*;
use crate::db::params;
use dnf_protocol::{
    dungeon::{self, DieMonster, GetItem, MonsterDied},
    town,
};
use std::path::Path;

/// 使用项目安装的宽屏 PVF 与原词条，不复制地图和怪物定义。
fn resources() -> crate::Resources {
    crate::Resources::Files(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client/Script.pvf"),
    )
}

/// 生成真实背包、技能、疲劳和成长快照，角色距下次升级仅差一点经验。
fn login(store: &mut Store, channel: u8, actor: u16, level: u8, gold: u32) -> Result<()> {
    let id = i64::from(actor);
    store.database.execute(
        "INSERT INTO accounts(account_id,account_name,password) VALUES(?1,?2,'')",
        params![id, format!("war{actor}")],
    )?;
    store.database.execute(
        "INSERT INTO characters(character_id,account_id,slot_index,name,job,level,tutorial_completed)
            VALUES(?1,?1,0,?2,0,?3,1)", params![id,format!("战场{actor}"),level])?;
    let levels = dnf_game::character::experience::ExperienceLevels::load(&store.archive)?;
    let experience = levels.required_for_level(level + 1, 0)? - 1;
    let mut row = store.list(id)?.pop().context("选角失败")?;
    store.load_character_document(row.character.job)?;
    let tx = store.database.unchecked_transaction()?;
    Store::initialize_progress(&tx, &row, &store.character_documents[&row.character.job])?;
    let sp = store.progression.earned_sp(level)?;
    tx.execute("UPDATE character_progress SET gold=?2, experience=?3, revival_coins=1, skill_points=?4, sp_awarded_level=?5 WHERE character_id=?1",
        params![id,gold,experience,sp,level])?;
    tx.commit()?;
    assert!(store.leases.insert(id));
    let (mut frames, _, _, status) =
        store.player_frames(&mut row, actor, crate::stamina::Phase::Login)?;
    frames.push(notification(town::FATIGUE, status.fatigue.body()));
    let data = crate::dungeon::snapshot(actor, &frames, store.equipment_types.clone())?;
    let identity = crate::town_presence::identity(&frames)
        .context("缺少身份")?
        .clone();
    let expected = dnf_game::dungeon::LoadingValues::from_player(&data)?;
    let name = row.character.name.clone();
    store
        .parties
        .by_channel
        .entry(channel)
        .or_default()
        .insert(actor);
    store.parties.online.insert(
        actor,
        Member {
            channel,
            row,
            account: id,
            name,
            data,
            identity,
            expected: Some(expected),
            party: None,
            record: Default::default(),
            growth_pending: false,
            status_pending: None,
            chat_rate: Default::default(),
            stamina: status.stamina,
            assault_hp: None,
            private: false,
            scope: None,
            pvp_channel: false,
            address: None,
            area: town::AreaState {
                actor_id: actor,
                town: crate::INITIAL_TOWN,
                area: 0,
                position: [0, 0],
                direction: 0,
            },
            out: Default::default(),
            solo_observers: None,
        },
    );
    Ok(())
}

/// 使用正式可靠队列取出广播，保留交付顺序。
fn take(store: &Store, actor: u16) -> Result<Vec<Frame>> {
    let mut frames = Vec::new();
    store.parties.online[&actor]
        .out
        .before_guild_command(&mut frames)?;
    Ok(frames)
}

/// 对应连接上报命令，再用同一协议解析器读取。
fn command(store: &mut Store, actor: u16, c: Command, now: Instant) -> Result<u8> {
    store.war_command(actor, Command::parse(&c.frame()?)?, now)
}

/// 从频道实际下发的截止时刻推进，无需降低开战、结算及复活的正式等待时间。
fn tick(store: &mut Store, actor: u16) -> Result<Instant> {
    let key = store.parties.war_room(actor).context("战场未登记")?;
    let at = store.parties.war_rooms[&key]
        .deadline()
        .context("无截止时间")?;
    store.tick_war(actor, at, at)?;
    Ok(at)
}

/// 比较事务后的数据库、频道快照与 37/92，不以窗口文字代替实际入账。
fn progress(store: &Store, id: u16) -> Result<(u8, u32, u16, u32, u16, u32)> {
    store.database.query_row(
        "SELECT level, experience, skill_points, gold, used_fatigue, revival_coins
        FROM characters JOIN character_progress USING(character_id) WHERE character_id=?1",
        [id],
        |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            ))
        },
    )
}

/// 同档频道隔离、掉线、准备取消、费用事务回滚，随后正式开战至结算退席。
#[test]
fn warroom_channel_lifecycle() -> Result<()> {
    let fixture = crate::db::TestDatabase::new()?;
    let mut store = Store::open(&fixture.path, &resources())?;
    let [channel, second, ..] = crate::channel::OPEN;
    let pvf = store.archive.clone();
    let maps = store.maps.clone().unwrap();
    for ch in [channel, second] {
        let frame = store.parties.war_list(ch, &pvf, &maps)?;
        let Notification::Rooms(rooms) = Notification::parse(&frame)? else {
            unreachable!()
        };
        assert_eq!(rooms.len(), 3);
        for (i, room) in rooms.iter().enumerate() {
            assert_eq!(room.room, 1 + i as u16);
            assert_eq!(room.members(), [None; 8]);
            assert_eq!(
                (room.map, room.level_separation),
                (45000 + i as u16, i as u8)
            );
        }
    }
    let key = (channel, 1);
    let fee = store.parties.war_rooms[&key].difficulty.fee;
    assert_eq!(fee, 2500);
    for (ch, actor, level) in [
        (channel, 11, 20),
        (channel, 12, 25),
        (channel, 13, 19),
        (second, 14, 20),
    ] {
        login(&mut store, ch, actor, level, fee * 2)?;
    }
    let now = Instant::now();
    let enter = Command::Enter(key.1);
    assert_ne!(command(&mut store, 11, Command::Enter(2000), now)?, 0);
    assert_ne!(command(&mut store, 13, enter, now)?, 0);
    assert_eq!(command(&mut store, 11, enter, now)?, 0);
    assert_ne!(command(&mut store, 11, enter, now)?, 0);
    assert_ne!(command(&mut store, 11, Command::Seat(1, 0), now)?, 0);
    assert_eq!(command(&mut store, 11, Command::Seat(0, 0), now)?, 0);
    assert_ne!(store.parties.command(11, party::Command::InviteWar(14))?, 0);
    assert!(take(&store, 14)?.is_empty());
    assert_eq!(store.parties.command(11, party::Command::InviteWar(12))?, 0);
    let destination = store.parties.invitations[&(11, 12)].room;
    assert_eq!(destination, Some(InviteRoom::War(channel, 1)));
    assert_ne!(destination, Some(InviteRoom::Pvp(1)));
    assert_ne!(store.parties.command(12, party::Command::AcceptPvp(11))?, 0);
    assert_eq!(store.parties.command(12, party::Command::AcceptWar(11))?, 0);
    let first = store.parties.war_rooms[&key].deadline().unwrap();
    assert!(first.duration_since(now) >= Duration::from_secs(30));
    assert_eq!(
        command(&mut store, 12, Command::Seat(1, war::OPEN), now)?,
        0
    );
    store.tick_war(11, first, first)?;
    assert_eq!(store.parties.war_rooms[&key].info.state, war::WAIT);
    assert_eq!(command(&mut store, 12, Command::Quick, first)?, 0);
    let lock = tick(&mut store, 11)?;
    assert_eq!(store.parties.war_rooms[&key].info.state, war::READY_LOCK);
    assert_eq!(
        store.parties.war_rooms[&key].deadline().unwrap() - lock,
        Duration::from_secs(3)
    );
    assert_ne!(command(&mut store, 11, Command::Seat(0, 2), lock)?, 0);
    let initial = progress(&store, 11)?;
    store.database.execute(
        "UPDATE character_progress SET gold=0 WHERE character_id=12",
        [],
    )?;
    let failed = tick(&mut store, 12)?;
    assert_eq!(progress(&store, 11)?, initial);
    assert_eq!(store.parties.war_room(11), None);
    store.database.execute(
        "UPDATE character_progress SET gold=?1 WHERE character_id=12",
        [fee * 2],
    )?;
    for a in [11, 12] {
        assert_eq!(command(&mut store, a, enter, failed)?, 0);
    }
    tick(&mut store, 11)?;
    let started = tick(&mut store, 12)?;
    store.tick_war(11, started, started)?;
    assert_eq!(store.parties.war_rooms[&key].info.state, war::BATTLE_SPAWN);
    let charged = progress(&store, 11)?;
    assert_eq!((charged.3, charged.4), (fee, 3));
    let frames = take(&store, 11)?;
    let sequence: Vec<_> = frames
        .iter()
        .filter(|f| matches!(f.opcode, 90 | 91))
        .collect();
    assert_eq!(sequence.len(), 2);
    assert_eq!(Notification::parse(sequence[0])?, Notification::Start);
    let Notification::Monsters(limit, rows) = Notification::parse(sequence[1])? else {
        unreachable!()
    };
    assert_eq!(limit, 9);
    assert!(rows.len() > 1);
    let report = |uid| -> Result<Frame> {
        Ok(Frame {
            kind: 1,
            opcode: dungeon::DIE_MONSTER,
            body: DieMonster {
                uid,
                killer: 11,
                values: [0; 4],
                contributions: vec![],
                position: [100; 2],
                random: 0,
            }
            .body()?,
        })
    };
    let valid = report(rows[0].uid)?;
    store.war_play(12, &valid, started)?;
    store.war_play(11, &report(rows[1].uid)?, started)?;
    assert!(take(&store, 11)?.is_empty());
    store.war_play(11, &valid, started)?;
    store.war_play(11, &valid, started)?;
    let frames = take(&store, 11)?;
    let deaths: Vec<_> = frames
        .iter()
        .filter(|f| f.opcode == dungeon::MONSTER_DIED)
        .collect();
    assert_eq!(deaths.len(), 1);
    assert!(
        frames
            .iter()
            .any(|f| matches!(Notification::parse(f), Ok(Notification::Kc(0, 1))))
    );
    let gold = MonsterDied::parse(&deaths[0].body)?
        .drops
        .into_iter()
        .find(|i| i.index == 0)
        .unwrap();
    let pickup = Frame {
        kind: 1,
        opcode: dungeon::GET_ITEM,
        body: GetItem {
            uid: gold.uid,
            kind: 0,
            actor_position: [100; 2],
            item_position: [100; 2],
            random: [0; 2],
        }
        .body(),
    };
    assert_eq!(store.war_play(11, &pickup, started)?, Some(vec![1]));
    assert_ne!(store.war_play(12, &pickup, started)?, Some(vec![1]));
    assert_eq!(progress(&store, 11)?.3, charged.3 + gold.additional);
    for (a, gain) in [(11, Some(war::Gain::Gold(gold.additional))), (12, None)] {
        let n = Notification::GetItem {
            uid: gold.uid,
            actor: 11,
            gain,
        };
        assert!(
            take(&store, a)?
                .iter()
                .any(|f| Notification::parse(f).ok().as_ref() == Some(&n))
        );
    }
    let die = Command::Die(war::OPEN);
    assert_eq!(command(&mut store, 11, die, started)?, 0);
    assert_ne!(command(&mut store, 11, die, started)?, 0);
    assert_eq!(command(&mut store, 12, die, started)?, 0);
    let wiped = store.parties.war_rooms[&key].deadline().unwrap();
    let revive = Frame {
        kind: 1,
        opcode: dungeon::USE_COIN,
        body: 11u16.to_le_bytes().to_vec(),
    };
    assert_eq!(store.war_play(11, &revive, started)?, Some(vec![1, 11, 0]));
    assert_ne!(store.war_play(11, &revive, started)?, Some(vec![1, 11, 0]));
    assert_eq!(progress(&store, 11)?.5, 0);
    assert_eq!(store.parties.war_coin_offer(11, started), Some(false));
    assert_eq!(store.parties.war_coin_offer(13, started), None);
    store.tick_war(11, wiped, wiped)?;
    assert_eq!(store.parties.war_rooms[&key].info.state, war::BATTLE_SPAWN);
    assert_eq!(command(&mut store, 11, die, wiped)?, 0);
    // 用完唯一一枚币后再次阵亡。全灭宽限期内本人可买，恰好到期时已经不能付款。
    let deadline = store.parties.war_rooms[&key].deadline().unwrap();
    assert_eq!(store.parties.war_coin_offer(11, wiped), Some(true));
    assert_eq!(store.parties.war_coin_offer(11, deadline), Some(false));
    let completed = tick(&mut store, 11)?;
    assert_eq!(store.parties.war_coin_offer(11, completed), Some(false));
    let after = progress(&store, 11)?;
    assert_eq!(after.0, initial.0 + 1);
    assert_eq!(after.2, store.progression.earned_sp(after.0)?);
    assert_eq!(progress(&store, 12)?.0, 25);
    store.tick_war(12, completed, completed)?;
    assert_eq!(progress(&store, 11)?, after);
    let result = take(&store, 11)?;
    let order: Vec<_> = result
        .iter()
        .filter(|f| matches!(f.opcode, 92 | 96))
        .map(|f| f.opcode)
        .collect();
    assert_eq!(order, [96, 92]);
    let result = result.iter().find(|f| f.opcode == 92).unwrap();
    let Notification::Result(r) = Notification::parse(result)? else {
        unreachable!()
    };
    assert_eq!(r.sp, u32::from(after.2 - initial.2));
    assert_eq!(
        r.original + r.avatar + r.premium + r.channel + r.member,
        after.1 - initial.1
    );
    tick(&mut store, 12)?;
    assert!(store.parties.war_room(11).is_none());
    assert_eq!(store.parties.war_rooms[&key].info.state, war::WAIT);
    let later = completed + Duration::from_secs(60);
    for actor in [11, 12] {
        assert_eq!(command(&mut store, actor, enter, later)?, 0);
    }
    assert_eq!(command(&mut store, 12, Command::Seat(1, 1), later)?, 0);
    tick(&mut store, 12)?;
    let mut wave = tick(&mut store, 11)?;
    let mut last_uid = rows.last().unwrap().uid;
    let mut starts = 0;
    let _ = take(&store, 12)?;
    for step in 1..=10 {
        let frames = take(&store, 11)?;
        starts += frames.iter().filter(|f| f.opcode == 90).count();
        let plans: Vec<_> = frames.iter().filter(|f| f.opcode == 91).collect();
        assert_eq!(plans.len(), 1);
        assert_eq!(starts, 1);
        let Notification::Monsters(_, enemies) = Notification::parse(plans[0])? else {
            unreachable!()
        };
        assert!(enemies[0].uid > last_uid);
        last_uid = enemies.last().unwrap().uid;
        store.war_play(11, &valid, wave)?;
        assert!(take(&store, 11)?.is_empty());
        if step == 1 {
            // 让祝福在末只退场后一个出怪间隔到期，正好落在休战期间。另一个席位倒地跨波。
            let until = wave
                + Duration::from_millis(enemies.iter().map(|row| u64::from(row.interval)).sum());
            let out = store.parties.online[&12].out.clone();
            store
                .parties
                .war_combat(12)
                .unwrap()
                .schedule_holy_blessing(12, until, Some(&out));
            assert_eq!(command(&mut store, 11, die, wave)?, 0);
        }
        if step == 1 || step == 10 {
            // 逐只按实际间隔报告，可在整波超时前进入休战。
            for enemy in &enemies {
                store.war_play(11, &report(enemy.uid)?, wave)?;
                wave += Duration::from_millis(enemy.interval.into());
            }
        } else {
            let end = tick(&mut store, 11)?;
            assert_eq!(end - wave, Duration::from_millis(1200000));
        }
        assert_ne!(store.war_play(11, &pickup, wave)?, Some(vec![1]));
        if step < 10 {
            assert_eq!(store.parties.war_rooms[&key].info.state, war::BATTLE_PAUSE);
            assert_ne!(command(&mut store, 11, die, wave)?, 0);
            if step == 1 {
                assert!(store.parties.war_combat(12).is_none());
                assert_eq!(store.parties.war_coin_offer(11, wave), Some(false));
                assert!(store.parties.expire_war_blessing(11, wave).is_none());
                assert!(store.parties.expire_war_blessing(12, later).is_none());
                let frame = store.parties.expire_war_blessing(12, wave).unwrap();
                assert_eq!(frame.opcode, dungeon::REVIVAL_CHARAC_TIMEOUT);
                assert!(frame.body.is_empty());
                assert!(store.parties.expire_war_blessing(12, wave).is_none());
            }
            wave = tick(&mut store, 12)?;
            assert_eq!(store.parties.war_rooms[&key].info.state, war::BATTLE_SPAWN);
            if step == 1 {
                assert_eq!(store.parties.war_coin_offer(11, wave), Some(true));
                assert_eq!(store.war_play(12, &revive, wave)?, Some(vec![1, 11, 0]));
                assert_eq!(store.parties.war_coin_offer(11, wave), Some(false));
                assert_eq!(progress(&store, 12)?.5, 0);
                assert_eq!(command(&mut store, 12, die, wave)?, 0);
                assert_eq!(store.parties.war_coin_offer(12, wave), Some(true));
            }
        } else {
            assert_eq!(store.parties.war_rooms[&key].info.state, war::BATTLE_PAUSE);
            let frames = take(&store, 11)?;
            let final_kill = frames
                .iter()
                .rev()
                .find(|f| f.opcode == dungeon::MONSTER_DIED)
                .unwrap();
            let last = MonsterDied::parse(&final_kill.body)?;
            assert_eq!(last.uid, last_uid);
            let mut request = pickup.clone();
            request.body[..2].copy_from_slice(&last.drops[0].uid.to_le_bytes());
            assert_eq!(store.war_play(11, &request, wave)?, Some(vec![1]));
            tick(&mut store, 11)?;
        }
    }
    assert_eq!(store.parties.war_rooms[&key].info.state, war::RESULT);
    assert_eq!(progress(&store, 11)?.4, 6);
    assert_eq!(progress(&store, 12)?.3, 0);
    store.parties.disconnect(12, &mut store.town)?;
    assert_eq!(store.parties.war_rooms[&key].info.state, war::RESULT);
    let third = tick(&mut store, 11)?;
    assert_eq!(store.parties.war_rooms[&key].info.state, war::WAIT);
    // 最低有效席掉线后，保留原席位 1，并由该席继续给同一波的怪物上报死亡。
    for actor in [21, 22, 23, 24] {
        login(&mut store, channel, actor, 30, fee)?;
        assert_eq!(command(&mut store, actor, Command::Quick, third)?, 0);
        assert_eq!(store.parties.war_room(actor), Some(key));
    }
    // 24 在开战前退席。即使曾经占过同房的第 3 席，也不属于本局。
    assert_eq!(
        command(&mut store, 24, Command::Seat(3, war::OPEN), third)?,
        0
    );
    tick(&mut store, 21)?;
    let time = tick(&mut store, 22)?;
    let frames = take(&store, 22)?;
    let plan = frames.iter().find(|f| f.opcode == 91).unwrap();
    let Notification::Monsters(_, enemies) = Notification::parse(plan)? else {
        unreachable!()
    };
    // 三名不同付款者各使用一枚，已离席玩家消耗的次数仍占本场的共同上限。
    for actor in [21u16, 22, 23] {
        assert_eq!(command(&mut store, actor, die, time)?, 0);
        let mut payment = revive.clone();
        payment.body = actor.to_le_bytes().to_vec();
        assert_eq!(
            store.war_play(actor, &payment, time)?,
            Some(vec![1, actor as u8, 0])
        );
    }
    // 23 在怪物倒地动作期间离席。房主稍后才报 42，陌生或准备期退席的角色均不能清怪。
    store.parties.disconnect(23, &mut store.town)?;
    take(&store, 21)?;
    let mut f = report(enemies[0].uid)?;
    let mut replay = DieMonster::parse(&f.body)?;
    for killer in [11, 24] {
        replay.killer = killer;
        f.body = replay.body()?;
        store.war_play(21, &f, time)?;
        assert!(take(&store, 21)?.is_empty());
    }
    replay.killer = 23;
    f.body = replay.body()?;
    store.war_play(21, &f, time)?;
    store.war_play(21, &f, time)?;
    let frames = take(&store, 21)?;
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0].opcode, dungeon::MONSTER_DIED);
    let death = MonsterDied::parse(&frames[0].body)?;
    assert_eq!(death.uid, enemies[0].uid);
    assert!(!death.drops.is_empty());
    // 新控制席可继续清下一只，上一只不能转给新房主计分。
    store.parties.disconnect(21, &mut store.town)?;
    assert_eq!(store.parties.war_rooms[&key].seat(22), Some(1));
    take(&store, 22)?;
    replay.killer = 22;
    f.body = replay.body()?;
    let time = time + Duration::from_millis(enemies[0].interval.into());
    store.war_play(22, &f, time)?;
    assert!(take(&store, 22)?.is_empty());
    replay.uid = enemies[1].uid;
    f.body = replay.body()?;
    store.war_play(22, &f, time)?;
    assert!(
        take(&store, 22)?
            .iter()
            .any(|f| matches!(Notification::parse(f), Ok(Notification::Kc(1, 1))))
    );
    // 95 晚于攻击者离线时仍确认死亡和全灭。不曾参战的席位、重复死亡仍拒绝。
    for seat in [3, 7] {
        assert_ne!(command(&mut store, 22, Command::Die(seat), time)?, 0);
    }
    assert_eq!(command(&mut store, 22, Command::Die(2), time)?, 0);
    assert_eq!(store.parties.war_coin_offer(22, time), Some(false));
    assert_ne!(command(&mut store, 22, Command::Die(2), time)?, 0);
    let frames = take(&store, 22)?;
    assert_eq!(frames.len(), 1);
    assert_eq!(
        Notification::parse(&frames[0])?,
        Notification::Death {
            seat: 1,
            live: 0,
            coin: 0,
            kp: 0,
            attacker: u16::MAX,
        }
    );
    let room = &store.parties.war_rooms[&key];
    assert_eq!(
        room.deadline().unwrap() - time,
        Duration::from_millis(room.difficulty.script.revival_timeout_ms())
    );
    store.parties.disconnect(22, &mut store.town)?;
    assert_eq!(store.parties.war_rooms[&key].info.state, war::WAIT);
    assert!(take(&store, 14)?.is_empty());
    Ok(())
}

/// 不依赖玩家数据库，逐档检查 UID、预算耗尽、在场上限与间隔。实际生成表应能被游戏层完整解析。
#[test]
fn warroom_spawns_all_levels() -> Result<()> {
    use rand::{SeedableRng, rngs::StdRng};
    let pvf = resources().archive()?;
    let maps = dnf_game::dungeon::MapCatalog::load(&pvf)?;
    let mut parties = PartyRegistry::default();
    let ch = crate::channel::OPEN[0];
    let _ = parties.war_list(ch, &pvf, &maps)?;
    for (i, room) in parties.war_rooms.values_mut().enumerate() {
        let d = &room.difficulty;
        assert_eq!(d.fee, [2500, 10000, 30000][i]);
        assert!(d.level.accepts(d.level.minimum) && d.level.accepts(d.level.basis));
        let (waves, next) = d.waves(&mut StdRng::seed_from_u64(i as u64), u16::MAX)?;
        assert_eq!(waves.len(), 10);
        assert_eq!(waves[0][0].uid, spawn::FIRST_UID);
        assert_eq!(waves.last().unwrap().last().unwrap().uid + 1, next);
        for (step, rows) in waves.iter().enumerate() {
            let spent: u32 = rows
                .iter()
                .map(|s| d.rules.spawn_cost[usize::from(s.kind)])
                .sum();
            assert_eq!(spent, d.rules.resource_pool[step + 1]);
        }
        let rows = waves.last().unwrap();
        let limit = d.rules.max_monster;
        let elapsed: u64 = rows.iter().map(|s| u64::from(s.interval)).sum();
        assert!(elapsed <= u64::from(d.rules.battle_spawn_time));
        assert!(rows.windows(2).all(|w| w[0].uid + 1 == w[1].uid));
        for seat in 0..8 {
            let actor = 11 + seat as u16;
            assert_eq!(room.join(actor), Some(seat));
            assert_eq!(room.seat(actor), Some(seat));
        }
        assert_eq!(room.join(33), None);
        assert_eq!(
            room.info.seats.map(|seat| seat.state),
            [1, 2, 1, 2, 1, 2, 1, 2]
        );
        let mut game = maps.war_room(&pvf, room.info.clone())?;
        assert_eq!(game.info.room, 1 + i as u16);
        assert_eq!(game.dungeon, 2000 + i as u16);
        assert_eq!(room.difficulty.dungeon, game.dungeon);
        game.notify(&Notification::Start.frame()?, 0)?;
        game.notify(&Notification::Monsters(limit, rows.clone()).frame()?, 0)?;
        let now = Instant::now();
        let mut spawns = spawn::Spawns::new(rows.clone(), now, limit);
        let t = now + Duration::from_millis(elapsed);
        assert_eq!(spawns.active(rows[0].uid, now), Some(rows[0]));
        assert!(spawns.active(rows[1].uid, now).is_none());
        let blocked = rows[usize::from(limit)];
        assert!(spawns.active(blocked.uid, t).is_none());
        spawns.retire(rows[0].uid, t);
        assert_eq!(spawns.active(blocked.uid, t), Some(blocked));
        assert!(spawns.active(rows[0].uid, t).is_none());
    }
    Ok(())
}
