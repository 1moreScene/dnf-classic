//! 独立构造同版师徒报文，检查同号通知、截断、角色名边界及进度。
use anyhow::Result;
use dnf_protocol::{
    Frame,
    chat::{Channel, Chat, ChatCommand},
    mentor::*,
    read_command, write_command,
};

/// 命令 79 至 82 共用频道封包。包含 GBK/UTF-8 都合法的原始名字、零决定和空命令。
#[test]
fn mentor_requests() -> Result<()> {
    for request in [
        Request::Enter("小师父".into()),
        Request::Secede("徒儿".into()),
        Request::List,
        Request::Reply(0),
        Request::Reply(1),
        Request::Reply(2),
        Request::Reply(3),
        Request::Reply(4),
    ] {
        let (op, body) = request.command()?;
        let mut bytes = vec![];
        write_command(&mut bytes, op, 301, &body)?;
        let (frame, seq) = read_command(&mut &bytes[..])?;
        assert_eq!(seq, 301);
        assert_eq!(Request::parse(frame.opcode, &frame.body)?, request);
        let mut malformed = frame.body;
        malformed.push(1);
        assert!(Request::parse(op, &malformed).is_err());
        for i in 0..body.len() {
            assert!(Request::parse(op, &body[..i]).is_err());
        }
    }
    assert!(Request::Enter("甲".repeat(15)).command().is_err());
    assert!(Request::Enter("甲\0乙".into()).command().is_err());
    assert!(Request::parse(80, &[5]).is_err());
    assert!(Request::parse(82, &[0]).is_err());
    assert!(Request::parse(79, &[1, 0, 0, 0, 0]).is_err());
    assert!(Request::parse(81, &[1, 0, 0, 0, 0xff]).is_err());
    Ok(())
}

/// 名册空师父仍保留十六字节，十名徒弟为上界。每条应答和通知截断或粘连都应报错。
#[test]
fn mentor_notices() -> Result<()> {
    let name = "甲".to_owned();
    let member = Member {
        name: name.clone(),
        channel: 10,
        level: 18,
        blocks_owner: false,
        intimacy: 2,
        experience: 3,
        required: 3,
    };
    let students = (0..10)
        .map(|i| Member {
            name: format!("弟{i}"),
            level: 2,
            channel: OFFLINE,
            ..member.clone()
        })
        .collect::<Vec<_>>();
    let mut too_many = students.clone();
    too_many.push(member.clone());
    assert!(
        Notice::List {
            master: None,
            students: too_many
        }
        .frame()
        .is_err()
    );
    let empty = Notice::List {
        master: None,
        students: vec![],
    };
    assert_eq!(empty.frame()?.body, [&[1, 255][..], &[0; 16]].concat());
    assert_eq!(
        parse_notice(&Frame {
            kind: 0,
            opcode: 75,
            body: vec![]
        })?,
        Some(empty.clone())
    );
    let mut notices = vec![
        empty,
        Notice::List {
            master: Some(member),
            students,
        },
        Notice::Requested {
            name: name.clone(),
            error: 0,
        },
        Notice::Requested {
            name: name.clone(),
            error: 55,
        },
        Notice::Reply(None),
        Notice::Reply(Some(MemberInfo {
            role: 0,
            level: 18,
            name: name.clone(),
        })),
        Notice::Reply(Some(MemberInfo {
            role: 1,
            level: 18,
            name: name.clone(),
        })),
        Notice::Invited {
            name: name.clone(),
            level: 18,
        },
        Notice::Removed(name.clone()),
        Notice::Seceded(None),
        Notice::Seceded(Some(name.clone())),
        Notice::Reward {
            gold: 9999,
            fatigue: 0,
            name: name.clone(),
        },
        Notice::Reward {
            gold: 0,
            fatigue: 10,
            name: name.clone(),
        },
        Notice::Presence {
            online: false,
            channel: 10,
            role: 2,
            name: name.clone(),
        },
        Notice::Presence {
            online: true,
            channel: 1,
            role: 1,
            name: name.clone(),
        },
    ];
    for decision in 1..=4 {
        notices.push(Notice::Decision {
            decision,
            role: if decision == 1 { 2 } else { 0 },
            level: 15,
            name: name.clone(),
        });
    }
    for n in notices {
        let mut f = n.frame()?;
        assert_eq!(parse_notice(&f)?, Some(n));
        f.kind ^= 1;
        assert_eq!(parse_notice(&f)?, None);
        f.kind ^= 1;
        f.body.push(0);
        assert!(parse_notice(&f).is_err());
        f.body.pop();
        while f.body.pop().is_some() {
            assert!(parse_notice(&f).is_err());
        }
    }
    Ok(())
}

/// 命令 17 的师徒正文不附收件人，通知 65 由服务端补名字，不能混进公会或私聊。
#[test]
fn mentor_chat() -> Result<()> {
    let bytes = Channel::Mentor.command(203, "师徒")?;
    assert_eq!(&bytes[..11], &[8, 203, 0, 0, 0, 0, 0, 4, 0, 0, 0]);
    let command = ChatCommand::parse(&bytes)?;
    assert!(command.guild_body("甲").is_err());
    let mut body = command.group_body("甲")?;
    let (name, chat) = Chat::group(&body)?;
    assert_eq!(
        (name.as_str(), chat.kind, chat.actor_id, chat.text.as_str()),
        ("甲", 8, 0, "师徒")
    );
    assert!(Chat::guild(&body).is_err() && Chat::whisper(&body).is_err());
    for i in 0..body.len() {
        assert!(Chat::group(&body[..i]).is_err());
    }
    body[1] = 1;
    assert!(Chat::group(&body).is_err());
    Ok(())
}
