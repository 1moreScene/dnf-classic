//! 原版固定声音槽的回放。指定动作隔离 AI 选择，05 由另一实例接收。
use super::*;
use crate::action::Key;

#[path = "piper_sound_test.rs"]
mod piper_sound;

/// 复用房间规则与同版 MOB 装载器，替换单条地图放置的怪物编号。
fn fixture_for(id: u16) -> Result<(Room, Battle)> {
    let (pvf, maps) = antberr_archive();
    let (room, mut battle, _) = placement_with_maps(pvf, maps, 6203, 2, 52)?;
    let info = MapMonster {
        monster_index: id,
        ..battle.monsters[0].info.clone()
    };
    let template = Template::load(
        pvf,
        &maps.monster_resources.paths,
        &info,
        &maps.monster_tables,
        &maps.monster_resources,
        Origin::Map(room.monster_difficulty, 0),
    )?;
    let mut m = Monster::spawn(Arc::new(template), info, [400, 250, 0], true, 0)?;
    m.set_master(Some(11), 0);
    battle.monsters[0] = m;
    Ok((room, battle))
}

/// 84A0BB 只提交一次延迟音。同帧受击与死亡按 +504、+1FF4、停组顺序领取。
#[test]
fn goblin_entry_damage_and_death() -> Result<()> {
    let (_, mut battle) = fixture_for(1)?;
    let m = &mut battle.monsters[0];
    let id = m.identity();
    let x = m.position()[0];
    assert_eq!(m.take_entry_sound(), Some((0, "R_GOBLIN_TALK", 5000)));
    assert!(m.take_entry_sound().is_none());
    m.queue_damage_sound(&AttackInfo::default());
    battle.monsters[0].confirm_death()?;
    battle.monsters[0].confirm_death()?;
    assert_eq!(
        battle.take_object_audio(),
        [
            (id, x, -1, Some("R_GOBLIN_DMG")),
            (id, x, -1, Some("R_GOBLIN_DIE")),
            (id, x, 0, None),
        ]
    );
    assert!(battle.take_object_audio().is_empty());
    assert!(battle.monsters[0].take_entry_sound().is_none());
    Ok(())
}

/// 8754E0 派生构造、50B54C 首次见敌、87511E 状态安装和 875828 非 STUCK 命中分开断言。
#[test]
fn dog_attack_and_contact() -> Result<()> {
    for id in [1073, 1074, 1075, 1076, 55006] {
        let (room, mut host) = fixture_for(id)?;
        let (_, mut peer) = fixture_for(id)?;
        for m in [&mut host.monsters[0], &mut peer.monsters[0]] {
            assert_eq!(
                m.object_audio().collect::<Vec<_>>(),
                [(-1, Some("DOG_MINDCONTROL"))]
            );
            assert_eq!(m.data.reaction.damage_sound.as_deref(), Some("R_DOG_DMG"));
            m.advance_ai_sound();
            assert!(m.object_audio().next().is_none());
            m.assign_ai_target(Some(Key::Character([0x111, 11])), 1, false);
            m.advance_ai_sound();
            m.advance_ai_sound();
            assert_eq!(
                m.object_audio().collect::<Vec<_>>(),
                [(-1, Some("R_DOG_MEET"))]
            );
        }
        for slot in [0, 1] {
            let m = &mut host.monsters[0];
            m.switch(
                State::Attack(m.data.attack_slot(slot).unwrap()),
                2 + slot as i32,
            )?;
            assert!(
                peer.monsters[0]
                    .receive(&room.collision, ObjectMessage::State(m.state_packet()))?
            );
            for m in [&mut host.monsters[0], &mut peer.monsters[0]] {
                m.body_contact_sound(true);
                let tags = m.object_audio().collect::<Vec<_>>();
                if slot == 0 {
                    assert_eq!(tags, [(-1, Some("R_KATANAA"))]);
                } else {
                    assert_eq!(tags, [(-1, Some("R_DOG_ATK_V")), (-1, Some("DOG_BITE"))]);
                }
                m.body_contact_sound(false);
                assert_eq!(
                    m.object_audio().next(),
                    (slot == 0).then_some((-1, Some("DOG_HIT")))
                );
            }
        }
        host.monsters[0].die()?;
        assert_eq!(
            host.monsters[0].object_audio().next(),
            Some((-1, Some("R_DOG_DIE")))
        );
    }
    Ok(())
}

/// 7FC74B 的计时不占用人偶师悬浮组。状态 0 切换站立与移动也不会重新计时。
#[test]
fn timed_ambient_and_boss() -> Result<()> {
    let (_, mut battle) = fixture_for(37)?;
    let m = &mut battle.monsters[0];
    m.switch(State::Waiting, 0)?;
    assert!(
        m.object_audio()
            .any(|(_, tag)| tag == Some("DOLL_FLOAT_LOOP"))
    );
    m.advance_ambient_sound(4999);
    assert!(m.object_audio().next().is_none());
    m.switch(State::Moving, 5000)?;
    m.advance_ambient_sound(9999);
    m.advance_ambient_sound(9999);
    m.advance_ambient_sound(14998);
    assert_eq!(
        m.object_audio().collect::<Vec<_>>(),
        [(-1, Some("R_DOLL_AMB"))]
    );
    m.advance_ambient_sound(30000);
    assert_eq!(
        m.object_audio().collect::<Vec<_>>(),
        [(-1, Some("R_DOLL_AMB"))]
    );
    for kind in [3, 8] {
        let (_, mut battle) = fixture_for(1073)?;
        let m = &mut battle.monsters[0];
        m.info.monster_type = kind;
        m.assign_ai_target(Some(Key::Character([0x111, 11])), 1, false);
        m.advance_ai_sound();
        m.advance_ai_sound();
        assert!(!m.object_audio().any(|(_, tag)| tag == Some("R_DOG_MEET")));
        let id = m.identity();
        assert_eq!(
            battle.take_boss_appear_audio().collect::<Vec<_>>(),
            [(id, Some("R_DOG_MEET"))]
        );
    }
    Ok(())
}

/// 8101C1、8101DF 覆写驱逐者专属声音，82AFCE 的光精灵死亡声保留原版交叉赋值。
#[test]
fn derived_slots() -> Result<()> {
    for (id, expected) in [
        (701, "AMOR_HIT"),
        (50066, "R_DEFEN_GUARD_DMG"),
        (60109, "R_DEFEN_GUARD_DMG"),
        (1030, "COLDBOY_DMG"),
        (1043, "R_B_RELIGION_DMG"),
        (603, "LIGHTSOUL_DIE"),
        (600, "WATERSOUL_DMG"),
    ] {
        let (_, battle) = fixture_for(id)?;
        assert_eq!(
            battle.monsters[0].data.reaction.damage_sound.as_deref(),
            Some(expected),
            "{id}"
        );
    }
    assert_eq!(
        ai_sound::soldier_sounds(50066),
        (Some("R_DEFEN_GUARD_ALIVE"), Some("R_DEFEN_GUARD_AMB"))
    );
    Ok(())
}

/// 在混音前注销时保留原对象坐标、身份、受击声音与当前帧的声音，重复领取不再发送。
#[test]
fn retired_object_audio() -> Result<()> {
    let (_, mut battle) = fixture_for(1)?;
    let mut m = battle.monsters.remove(0);
    let id = m.identity();
    let x = m.position()[0];
    m.queue_damage_sound(&AttackInfo::default());
    m.ai_sound.play("THROW_STONE");
    battle.retired_audio.capture(&mut m);
    drop(m);
    assert_eq!(
        battle.take_object_audio(),
        [
            (id, x, -1, Some("R_GOBLIN_DMG")),
            (id, x, -1, Some("THROW_STONE")),
        ]
    );
    assert!(battle.take_object_audio().is_empty());
    Ok(())
}

/// 派生精灵仍进 8272D0 和 82B270，复用循环、出生和原槽零的准备声。
#[test]
fn inherited_spirit_audio() -> Result<()> {
    for (id, voice) in [
        (50098, "DARKSOUL"),
        (50069, "FIRESOUL"),
        (50507, "FIRESOUL"),
    ] {
        let (_, mut battle) = fixture_for(id)?;
        let m = &mut battle.monsters[0];
        m.advance_lower_spirit();
        m.advance_lower_spirit();
        let sounds = m.object_audio().collect::<Vec<_>>();
        assert_eq!(
            sounds,
            [
                (16, Some(format!("{voice}_01_LOOP").as_str())),
                (-1, Some(format!("{voice}_CREATE").as_str())),
            ]
        );
        let slot = m.data.attack_slot(0).context("精灵原槽零")?;
        m.switch(State::Attack(slot), 10)?;
        assert_eq!(
            m.object_audio()
                .filter(|v| v.1 == Some(format!("{voice}_ATK_1_READY").as_str()))
                .count(),
            1
        );
    }
    Ok(())
}
