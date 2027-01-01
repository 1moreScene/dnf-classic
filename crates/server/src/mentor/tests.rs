//! 直接使用隔离的 MySQL、实际连接队列与正式规则。时间只在测试入口指定，不改正式计时。
use super::*;
use crate::{Resources, db::TestDatabase, stamina};
use dnf_protocol::{
    inventory::ItemList,
    mentor::{Member, parse_notice},
    town::Fatigue,
};
use std::path::PathBuf;

/// 使用和选角相同的客户端归档。
fn pvf() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client/Script.pvf")
}

/// 读取真正的注册结果并保留方向，错误号须与发起者视角相符。
#[test]
fn mentor_restrictions() -> Result<()> {
    let rules = MentorRules::load(&dnf_pvf::Archive::open(pvf(), &Default::default())?)?;
    let fixture = TestDatabase::new()?;
    let db = fixture.connect(&[1, 2, 3, 4, 5, 6, 7, 8, 9])?;
    let p = |id| Participant { id, account: 1 };
    let now = avatar::now()?;
    let boundary = stamina::next_day(now) - 86400;
    let check = |a, b, t| relations::join(&db, &rules, [p(a), p(b)], false, t);
    assert_eq!(check(1, 1, now)?, Err(49));
    assert_eq!(check(1, 2, now)?, Err(44));
    db.execute("UPDATE characters SET level=17 WHERE character_id=1", [])?;
    assert_eq!(check(1, 2, now)?, Err(46));
    db.execute("UPDATE characters SET level=18 WHERE character_id=1", [])?;
    db.execute("UPDATE accounts SET gm_enabled=1", [])?;
    assert_eq!(check(1, 2, now)?, Err(90));
    db.execute("UPDATE accounts SET gm_enabled=0", [])?;
    let invalid = Participant { id: 2, account: 2 };
    assert_eq!(
        relations::join(&db, &rules, [p(1), invalid], true, now)?,
        Err(49)
    );
    assert_eq!(check(2, 1, now)?.unwrap().master, 1);
    assert!(relations::peers(&db, 1)?.is_empty());
    assert_eq!(
        relations::join(&db, &rules, [p(1), p(2)], true, now)?
            .unwrap()
            .master,
        1
    );
    db.execute("UPDATE characters SET level=24 WHERE character_id=3", [])?;
    assert_eq!(check(1, 4, boundary + 86399)?, Err(55));
    assert_eq!(check(2, 3, boundary + 86399)?, Err(55));
    assert_eq!(check(3, 2, boundary + 86400)?, Err(43));
    assert_eq!(check(2, 3, boundary + 86400)?, Err(53));
    assert_eq!(relations::remove(&db, invalid, "角色1")?, None);
    assert_eq!(relations::remove(&db, p(2), "角色1")?, Some(1));
    let deleted = db.query_row(
        "SELECT deleted_at FROM mentor_activity WHERE character_id=2",
        [],
        |r| r.get::<_, i64>(0),
    )?;
    let expires = stamina::next_day(deleted) + 2 * 86400;
    assert_eq!(check(3, 2, expires - 1)?, Err(55));
    assert_eq!(check(2, 3, expires)?.unwrap().master, 3);
    assert_eq!(check(1, 4, boundary + 86400)?.unwrap().master, 1);
    db.execute(
        "INSERT INTO mentor_relations(student_id,mentor_id) VALUES(4,1),(5,1),(6,1),(7,1),(8,1)",
        [],
    )?;
    assert_eq!(check(1, 9, expires)?, Err(52));
    assert_eq!(check(9, 1, expires)?, Err(42));
    db.execute("DELETE FROM mentor_relations WHERE student_id=8", [])?;
    db.execute(
        "INSERT INTO mentor_relations(student_id,mentor_id) VALUES(1,3),(3,9)",
        [],
    )?;
    // 9→3→1 的既有上级链因升级改变高低顺序，试图再接 1→9 必须被拒。
    assert_eq!(check(1, 9, expires)?, Err(50));
    Ok(())
}

/// 同一临时库三个角色复用正式注册目录，两条不同频道的会话持有各自的选角租约。
fn enter(store: &Store, id: i64, channel: u8) -> Result<Session> {
    let mut s = Session::new(id.try_into()?, Default::default());
    s.account = Some(1);
    s.channel = channel;
    s.selected = Some(
        store
            .list(1)?
            .into_iter()
            .find(|r| r.id == id)
            .context("缺少测试角色")?,
    );
    s.town_announced = true;
    s.outbox = Some(Default::default());
    assert!(store.leases.insert(id));
    store.world.register(&s)?;
    s.mentor_online(store)?;
    Ok(s)
}

/// 把真实命令交给预检和应答分派，入城后所有协议消息都应进入有序队列。
fn send(store: &Store, s: &Session, request: Request) -> Result<()> {
    let (opcode, body) = request.command()?;
    let mut direct = Vec::new();
    s.mentor_command(
        store,
        &Frame {
            kind: 1,
            opcode,
            body,
        },
        &mut direct,
    )?;
    assert!(direct.is_empty());
    Ok(())
}

/// 只读当前角色自己的队列，按原协议解析每一条应答或通知。
fn take(s: &Session) -> Result<Vec<Notice>> {
    let mut batch = Vec::new();
    s.outbox
        .as_ref()
        .unwrap()
        .before_guild_command(&mut batch)?;
    batch
        .iter()
        .map(|f| parse_notice(f)?.context("缺少师徒通知"))
        .collect()
}

/// 双向抢占、同源多请求的二次校验、脉搏、返还再登录和断线残留。
#[test]
fn mentor_cross_channel_registry() -> Result<()> {
    let fixture = TestDatabase::new()?;
    let db = fixture.connect(&[1, 2, 3])?;
    db.execute(
        "UPDATE characters SET level=18,used_fatigue=80 WHERE character_id=1",
        [],
    )?;
    db.execute(
        "INSERT INTO character_progress(character_id,gold) VALUES(1,500)",
        [],
    )?;
    let store = Store::open(&fixture.path, &Resources::Files(pvf()))?;
    let master = enter(&store, 1, 1)?;
    let student = enter(&store, 2, 10)?;
    let third = enter(&store, 3, 10)?;
    let request = |id| Request::Enter(format!("角色{id}"));
    send(&store, &master, request(2))?;
    send(&store, &master, request(3))?;
    send(&store, &student, request(1))?;
    send(&store, &third, request(2))?;
    assert!(matches!(
        take(&master)?.as_slice(),
        [
            Notice::Requested { error: 0, .. },
            Notice::Requested { error: 0, .. }
        ]
    ));
    for who in [&student, &third] {
        assert!(matches!(
            take(who)?.as_slice(),
            [
                Notice::Invited { level: 18, .. },
                Notice::Requested { error: 41, .. }
            ]
        ));
    }
    send(&store, &student, Request::Reply(0))?;
    send(&store, &third, Request::Reply(1))?;
    assert!(matches!(
        take(&master)?.as_slice(),
        [
            Notice::Decision {
                decision: 1,
                role: 2,
                ..
            },
            Notice::List { master: None, .. },
            Notice::Requested { error: 55, .. }
        ]
    ));
    assert!(matches!(
        take(&student)?.as_slice(),
        [
            Notice::Reply(Some(MemberInfo { role: 1, .. })),
            Notice::List {
                master: Some(Member {
                    channel: 1,
                    experience: 0,
                    required: 3,
                    ..
                }),
                ..
            }
        ]
    ));
    assert_eq!(take(&third)?, [Notice::Reply(None)]);
    assert_eq!(store.mentor_ids(1)?, [2]);
    // 两个会话各自到期。结算和下一次脉搏同时触发时使用原等级，再从 3 变为 4。
    store.pulse_mentor(1)?;
    store.pulse_mentor(2)?;
    store.pulse_mentor(1)?;
    db.execute("INSERT INTO mentor_contributions VALUES(2,1,1000,100)", [])?;
    store.mentor_updates(2, true, true, false)?;
    assert_eq!(
        take(&master)?,
        [Notice::Reward {
            gold: 19,
            fatigue: 1,
            name: "角色2".into()
        }]
    );
    assert!(master.outbox.as_ref().unwrap().take_mentor_reward());
    let snapshot = store.mentor_updates(1, false, false, true)?;
    assert_eq!(
        ItemList::parse(&snapshot[0].body, false)?.items[0].additional,
        519
    );
    assert_eq!(Fatigue::parse(&snapshot[1].body)?.used, 79);
    assert!(matches!(
        store.mentor_list(2)?,
        Notice::List {
            master: Some(Member {
                intimacy: 2,
                experience: 1,
                required: 3,
                ..
            }),
            ..
        }
    ));
    db.execute("UPDATE mentor_relations SET experience=880", [])?;
    store.pulse_mentor(1)?;
    let total = || {
        db.query_row(
            "SELECT experience FROM mentor_relations WHERE student_id=2",
            [],
            |r| r.get::<_, u32>(0),
        )
    };
    assert_eq!(total()?, 880);
    db.execute("UPDATE mentor_relations SET experience=30", [])?;
    assert!(student.mentor_depart(&store)?);
    store.world.leave(2);
    assert_eq!(
        take(&master)?,
        [Notice::Presence {
            online: false,
            channel: 10,
            role: 2,
            name: "角色2".into()
        }]
    );
    store.pulse_mentor(1)?;
    assert_eq!(total()?, 30);
    let moved = enter(&store, 2, 1)?;
    assert_eq!(
        take(&master)?,
        [Notice::Presence {
            online: true,
            channel: 1,
            role: 2,
            name: "角色2".into()
        }]
    );
    send(&store, &moved, Request::Secede("角色1".into()))?;
    assert!(matches!(
        take(&master)?.as_slice(),
        [Notice::Removed(_), Notice::List { master: None, .. }]
    ));
    assert!(matches!(
        take(&moved)?.as_slice(),
        [Notice::Seceded(Some(_)), Notice::List { master: None, .. }]
    ));
    db.execute("DELETE FROM mentor_activity", [])?;
    send(&store, &master, request(3))?;
    assert!(third.mentor_depart(&store)?);
    store.world.leave(3);
    let next = enter(&store, 3, 10)?;
    send(&store, &next, Request::Reply(1))?;
    assert_eq!(take(&next)?, [Notice::Reply(None)]);
    assert!(store.mentor_ids(1)?.is_empty());
    Ok(())
}

/// 针对同一收件人的多笔奖励仅合并刷新信号，通知顺序和来源必须完整保留。
#[test]
fn mentor_batch_refresh() -> Result<()> {
    let out = Outbox::default();
    let rewards = ["甲", "乙", "丙"].map(|name| Notice::Reward {
        gold: 1,
        fatigue: 0,
        name: name.into(),
    });
    for notice in &rewards {
        out.mentor_reward(&notice.frame()?);
    }
    let mut frames = Vec::new();
    out.before_guild_command(&mut frames)?;
    assert_eq!(frames.len(), rewards.len());
    for (frame, expected) in frames.into_iter().zip(rewards) {
        assert_eq!(parse_notice(&frame)?, Some(expected));
    }
    assert!(out.take_mentor_reward());
    assert!(!out.take_mentor_reward());
    Ok(())
}
