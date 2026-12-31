//! 4242C1 区分本人和其他角色，428C40 对当前角色提交独立的技能表。
use dnf_protocol::{
    USERINFO,
    player::{CharacterDetails, CharacterStats, PlayerData},
    skill::{Learned, SKILL_INFO, SkillInfo},
};

/// 生成单个已学技能的角色详情，刻意使用有别于本机技能表的等级。
fn details(actor_id: u16, level: u8) -> CharacterDetails {
    CharacterDetails {
        actor_id,
        experience: 15,
        stats: CharacterStats::new(vec![0; 83]).unwrap(),
        equipment: vec![],
        skills: vec![[14, level]],
        creature_level: 0,
        extensions: [0; 3],
    }
}

/// 详情与技能表两种抵达顺序，以及升级、归零后再次收到旧详情。远端自己的等级仍由详情提供。
#[test]
fn skill_info_local_and_peer() {
    let info = SkillInfo {
        skills: vec![[1, 14, 4]],
        ..Default::default()
    };
    for early in [false, true] {
        let mut data = PlayerData {
            actor_id: Some(11),
            ..Default::default()
        };
        let mut mixed = details(22, 2).body().unwrap();
        mixed[1] = 2;
        mixed.extend_from_slice(&details(11, 3).body().unwrap()[3..]);
        if early {
            assert!(data.receive(USERINFO, &mixed).unwrap());
        }
        assert!(data.receive(SKILL_INFO, &info.body().unwrap()).unwrap());
        if !early {
            assert!(data.receive(USERINFO, &mixed).unwrap());
        }
        assert_eq!(data.local_details().unwrap().skills, [[14, 4]]);
        assert_eq!(data.details[0].skills, [[14, 2]]);
        Learned {
            id: 14,
            slot: 1,
            level: 5,
            sp: 0,
        }
        .install(&mut data)
        .unwrap();
        let mut stale = details(11, 3);
        stale.experience += 1;
        assert!(data.receive(USERINFO, &stale.body().unwrap()).unwrap());
        assert_eq!(data.local_details().unwrap().skills, [[14, 5]]);
        assert_eq!(data.local_details().unwrap().experience, stale.experience);
        assert!(
            !data
                .receive(USERINFO, &details(22, 7).body().unwrap())
                .unwrap()
        );
        assert_eq!(data.details[0].skills, [[14, 7]]);
        assert!(
            data.receive(SKILL_INFO, &SkillInfo::default().body().unwrap())
                .unwrap()
        );
        assert!(data.receive(USERINFO, &mixed).unwrap());
        assert!(data.local_details().unwrap().skills.is_empty());
        // 已有本机技能表时也必须完整验证详情，不能直接跳过重复技能或截断的快照。
        assert!(data.receive(USERINFO, &mixed[..mixed.len() - 1]).is_err());
        let mut bad = stale.body().unwrap();
        let count = bad.len() - 7;
        bad[count] = 2;
        bad.splice(count + 3..count + 3, [14, 6]);
        assert!(data.receive(USERINFO, &bad).is_err());
        assert!(data.local_details().unwrap().skills.is_empty());
    }
}

/// 逐字节检查公会技能到保留栏位的换算，特别覆盖普通栏末尾和扩展快捷栏首位。
#[test]
fn guild_skill_ids_and_reserved_slots() {
    use dnf_protocol::skill::{guild_skill_slot, is_guild_skill, movable_slot};
    for n in u8::MIN..=u8::MAX {
        let expected = match n {
            200..=211 => Some(n + 4),
            _ => None,
        };
        assert_eq!(is_guild_skill(n), expected.is_some());
        assert_eq!(guild_skill_slot(n), expected);
        assert_eq!(movable_slot(n), matches!(n, 0..=203 | 216..=221));
    }
}
