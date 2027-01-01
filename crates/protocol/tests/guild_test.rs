//! 账号和公会的协议边界。只通过公开编解码接口构造变长身份。
use anyhow::Result;
use dnf_protocol::{
    Character, blacklist,
    chat::{Channel, Chat, ChatCommand},
    guild::*,
    mail::Mail,
    name_bytes, parse_roster,
    player::{CurrentCharacterInfo, PlayerData, PublicProfile},
    put_string, roster_body,
};

/// D2 BB 可按 UTF-8 读成另一个字符。选角、入城、公会和邮件都必须与好友名册的 GBK 解码一致。
#[test]
fn gbk_identity_round_trip() -> Result<()> {
    assert_eq!(name_bytes("一")?, [0xd2, 0xbb]);
    assert_ne!(std::str::from_utf8(&name_bytes("十一")?)?, "十一");
    for name in ["十一", "跨频道", "Player1"] {
        let row = Character {
            slot: 0,
            name: name.into(),
            job: 0,
            growth: 0,
            level: 1,
            pvp_grade: 0,
            appearance: vec![],
        };
        let roster = roster_body(std::slice::from_ref(&row))?;
        assert_eq!(parse_roster(&roster)?[0], row);
        let town = CurrentCharacterInfo::body(1, &row, &[], 83, 1)?;
        let guild = PublicGuild {
            id: 1,
            name: name.into(),
            ..Default::default()
        };
        let joined = CurrentCharacterInfo::replace_guild(&town, &guild)?;
        let mut profile = None;
        let users = CurrentCharacterInfo::read_users(&joined, |_, p| profile = Some(p.guild))?;
        assert_eq!(users[&1].0.name, name);
        assert_eq!(profile, Some(guild));
        let info = GuildInfo {
            name: name.into(),
            message: name.into(),
            ..Default::default()
        };
        assert_eq!(GuildInfo::parse(&info.body()?)?, info);
        let text = format!("{name}\r\n{name}");
        let page = Mail::page(
            &[Mail {
                id: 17,
                sender: name.into(),
                text: text.clone(),
                ..Default::default()
            }],
            0,
        )?;
        let (_, _, letters) = Mail::read(&page, |_| Ok(false))?;
        assert_eq!(letters[&17].sender, name);
        assert_eq!(letters[&17].text, text);
    }
    Ok(())
}

/// 通知 65 必须自带发送者，既不读取街道的角色号，也不接受截断和尾随正文。
#[test]
fn guild_chat_routing() -> Result<()> {
    let command = Channel::Guild.command(91, "跨频道集合")?;
    let cmd = ChatCommand::parse(&command)?;
    let mut body = cmd.guild_body("会长甲")?;
    let (name, chat) = Chat::guild(&body)?;
    assert_eq!(
        (name.as_str(), chat.text.as_str(), chat.kind, chat.actor_id),
        ("会长甲", "跨频道集合", 6, 0)
    );
    for n in 0..body.len() {
        assert!(Chat::guild(&body[..n]).is_err());
    }
    body.push(0);
    assert!(Chat::guild(&body).is_err());
    for value in ["/解散公会", " /GuildDisband "] {
        let cmd = Channel::Nearby.command(12, value)?;
        assert!(ChatCommand::parse(&cmd)?.disband_guild());
    }
    assert!(!cmd.disband_guild());
    Ok(())
}

/// 同一角色先入会再退会，宠物名、副职业、体力与黑名单点数不得改变。
#[test]
fn guild_public_identity() -> Result<()> {
    let actor = Character {
        slot: 19,
        name: "跨频道".into(),
        job: 0,
        growth: 0,
        level: 60,
        pvp_grade: 0,
        appearance: vec![],
    };
    let profile = PublicProfile {
        expert_job: 2,
        expert_experience: 278,
        creature_name: "波比".into(),
        creature_alive: true,
        creature_item: 41,
        blacklist_points: 103,
        ..Default::default()
    };
    let original = CurrentCharacterInfo::body_with_profile(19, &actor, &[], 83, 1, profile)?;
    let guild = PublicGuild {
        id: 333,
        level: 7,
        name: "新公会".into(),
        power: 3,
    };
    let mut historical = original.clone();
    let at = historical.len() - 11;
    assert_eq!(historical[at..at + 4], [0; 4]);
    historical[at..at + 4].fill(0xff);
    let mut rows = vec![0, 2, 0];
    rows.extend(&historical[3..]);
    rows.extend(20u16.to_le_bytes());
    rows.extend(&historical[5..]);
    let players = CurrentCharacterInfo::characters_with_stamina(&rows)?;
    assert_eq!((players[&19].1, players[&20].1), (83, 83));
    let joined = CurrentCharacterInfo::replace_guild(&historical, &guild)?;
    assert_eq!(joined, CurrentCharacterInfo::replace_guild(&original, &guild)?);
    let mut read = PublicProfile::default();
    let users = CurrentCharacterInfo::read_users(&joined, |_, p| read = p)?;
    assert_eq!(read.guild, guild);
    assert!(!read.join_power);
    assert_eq!(read.creature_name, "波比");
    assert_eq!(
        (
            read.expert_experience,
            read.blacklist_points,
            users[&19].1
        ),
        (278, 103, 83)
    );
    assert_eq!(
        CurrentCharacterInfo::replace_guild(&joined, &Default::default())?,
        original
    );
    assert!(CurrentCharacterInfo::replace_guild(&joined[..joined.len() - 1], &guild).is_err());
    // 424C83..424D13 的两个角色分别有势力和参战状态，异步调整公会等级不抹掉本人标志。
    read.join_power = true;
    let active = CurrentCharacterInfo::body_with_profile(19, &actor, &[], 83, 1, read)?;
    let revised = PublicGuild { level: 8, ..guild.clone() };
    let renewed = CurrentCharacterInfo::replace_guild(&active, &revised)?;
    let mut state = PublicProfile::default();
    CurrentCharacterInfo::read_users(&renewed, |_, profile| state = profile)?;
    assert_eq!(state.guild, revised);
    assert!(state.join_power);
    let neutral = PublicGuild { power: 0, ..revised };
    let left = CurrentCharacterInfo::replace_guild(&renewed, &neutral)?;
    CurrentCharacterInfo::read_users(&left, |_, profile| state = profile)?;
    assert_eq!(state.guild, neutral);
    assert!(!state.join_power);
    assert_eq!(CurrentCharacterInfo::replace_guild(&renewed, &PublicGuild::default())?, original);
    Ok(())
}

/// 只有成功读完整个公告才覆盖资料。解散与离会都能独立清掉基地、职位和公告。
#[test]
fn guild_lifetime() -> Result<()> {
    for (op, body) in [(GUILD_DISMISS, &[][..]), (GUILD_MEMBER_GRADE, &[5][..])] {
        let mut player = PlayerData::default();
        let initial = GuildInfo {
            name: "同盟".into(),
            level: 2,
            agit: true,
            message: "集合".into(),
            ..Default::default()
        };
        player.receive(GUILD_MEMBER_GRADE, &[2])?;
        player.receive(GUILD_INFO, &initial.body()?)?;
        player.receive(GUILD_AGIT_INFO, &[4])?;
        player.receive(GUILD_INFO, &initial.body()?)?;
        assert_eq!(player.guild_agit_stage, Some(4));
        let mut update = vec![];
        put_string(&mut update, &name_bytes("队伍")?);
        let mut bad = update.clone();
        bad.push(0);
        assert!(player.receive(GUILD_MESSAGE, &bad).is_err());
        assert_eq!(player.guild.as_ref().unwrap().message, "集合");
        player.receive(GUILD_MESSAGE, &update)?;
        assert_eq!(player.guild.as_ref().unwrap().message, "队伍");
        player.receive(op, body)?;
        assert!(
            player.guild.is_none()
                && player.guild_grade.is_none()
                && player.guild_agit_stage.is_none()
        );
    }
    Ok(())
}

/// 原日期字段从 1900 年、一月零基开始，条数和姓名都在读取前受限。
#[test]
fn blacklist_records() -> Result<()> {
    let mut body = vec![1, 1];
    put_string(&mut body, &name_bytes("角色甲")?);
    body.extend([126, 11, 31]);
    let rows = blacklist::parse(&body)?.unwrap();
    assert_eq!((rows[0].year, rows[0].month, rows[0].day), (2026, 12, 31));
    assert_eq!(blacklist::parse(&[0, 19])?, Err(19));
    assert!(blacklist::parse(&[1, 11]).is_err());
    body.pop();
    assert!(blacklist::parse(&body).is_err());
    Ok(())
}

/// 见习会员看到同一张公会技能表，转正才得到个人被动，降职和离会不影响个人技能点。
#[test]
fn guild_grade_transitions() -> Result<()> {
    let mut player = PlayerData::default();
    player.skill_info = Some(dnf_protocol::skill::SkillInfo {
        sp: 136,
        skills: vec![[1, 5, 3]],
        ..Default::default()
    });
    let guild = GuildInfo {
        name: "同盟".into(),
        level: 8,
        skills: vec![[200, 2], [201, 1]],
        ..Default::default()
    };
    player.receive(GUILD_MEMBER_GRADE, &[0])?;
    player.receive(GUILD_INFO, &guild.body()?)?;
    for (opcode, grade, count) in [
        (GUILD_MEMBER_GRADE, 0, 1),
        (GUILD_MEMBER_GRADE_CHANGED, 4, 3),
        (GUILD_MEMBER_GRADE, 3, 3),
        (GUILD_MEMBER_GRADE_CHANGED, 0, 1),
        (GUILD_MEMBER_GRADE, 2, 3),
        (GUILD_MEMBER_GRADE, 5, 1),
    ] {
        player.receive(opcode, &[grade])?;
        let info = player.skill_info.as_ref().unwrap();
        assert_eq!(info.sp, 136);
        assert_eq!(info.skills.len(), count);
        assert_eq!(info.skills[0], [1, 5, 3]);
        if grade == 5 {
            assert!(player.guild.is_none());
        } else {
            assert_eq!(player.guild.as_ref().unwrap().skills, guild.skills);
        }
    }
    Ok(())
}

/// 公告可清空，成员备注拒绝空字符串，两个入口都不能截断编码后的汉字。
#[test]
fn guild_text_bounds() -> Result<()> {
    assert_eq!(message_bytes("")?, Vec::<u8>::new());
    assert_eq!(message_bytes(&"名".repeat(50))?.len(), 100);
    assert!(message_bytes(&"名".repeat(51)).is_err());
    assert_eq!(memo_bytes(&"名".repeat(10))?.len(), 20);
    for memo in ["", "甲乙丙丁戊己庚辛壬癸子", "名字\0", "名字\n"] {
        assert!(memo_bytes(memo).is_err());
    }
    Ok(())
}

/// 勋章名次按公会编号覆盖。同分、跨阵营同名次都允许，不能把最后一名等同于表长度。
#[test]
fn guild_ranks_snapshot() -> Result<()> {
    use insignia::{GUILD_RANKS, GuildRanks};
    assert_eq!(GUILD_RANKS, 65530);
    let places = GuildRanks((1..=110).map(|id| (id, if id > 100 { 100 } else { 1 })).collect());
    let body = places.body()?;
    assert_eq!(GuildRanks::parse(&body)?, places);
    assert_eq!(GuildRanks::parse(&[0; 4])?, GuildRanks::default());
    for cut in 0..body.len() {
        assert!(GuildRanks::parse(&body[..cut]).is_err());
    }
    for pair in [(0, 1), (3, 0), (3, 101)] {
        assert!(GuildRanks([pair].into()).body().is_err());
    }
    let mut duplicate = body.clone();
    duplicate[9..13].copy_from_slice(&1u32.to_le_bytes());
    assert!(GuildRanks::parse(&duplicate).is_err());
    let mut extra = body;
    extra.push(0);
    assert!(GuildRanks::parse(&extra).is_err());
    Ok(())
}

/// 他人资料夹带旧的非零值，不能污染胜败、势力、变长签名，也不能再发给下一端。
#[test]
fn inspection_reserved_bytes() -> Result<()> {
    use dnf_protocol::player::{CharacterDetails, CharacterInspection, CharacterStats};
    let info = CharacterInspection {
        details: CharacterDetails {
            actor_id: 237, experience: 1024, stats: CharacterStats::new(vec![0; 83])?,
            equipment: vec![], skills: vec![[8, 4]], creature_level: 8, extensions: [0; 3],
        },
        wins: 9, losses: 12, grade: 2,
        power: power::PowerWarInfo {
            personal_points: 339, guild_points: 21345, signature: vec![2, 3, 4],
            flag: 1, power: 2, agit: true,
        },
    };
    let original = info.body()?;
    let mut old = original.clone();
    let offset = info.details.body()?.len() + 16;
    assert_eq!(old[offset..offset+4], [0; 4]);
    old[offset..offset+4].fill(0xff);
    let read = CharacterInspection::parse(&old)?;
    assert_eq!(read, info);
    assert_eq!(read.body()?, original);
    assert!(CharacterInspection::parse(&old[..old.len()-1]).is_err());
    Ok(())
}
