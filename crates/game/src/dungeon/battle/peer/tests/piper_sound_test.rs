//! 皮特的无坐标初见台词、普通攻击与死亡语音分别来自三个入口。
use super::*;
use dnf_pvf::character::TextValue;

/// 让实际构造器安装 +2698，控制端和接收端分别触发首次发现目标。
fn piper(id: u16) -> Result<(Room, Battle)> {
    let (room, mut battle) = fixture_for(id)?;
    let m = &mut battle.monsters[0];
    m.info.monster_type = 3;
    m.assign_ai_target(Some(Key::Character([0x111, 11])), 1, false);
    m.advance_ai_sound();
    m.take_speech(|| 99);
    Ok((room, battle))
}

/// 05 先于零 HP 抵达也要停掉循环。后到的频道确认不再停组，也不重播死亡声。
#[test]
fn piper_sound_death() -> Result<()> {
    for id in [1077, 1078, 1096] {
        let (room, mut host) = piper(id)?;
        let (_, mut peer) = piper(id)?;
        let owner = host.monsters[0].identity();
        for battle in [&mut host, &mut peer] {
            assert_eq!(
                battle.take_boss_appear_audio().collect::<Vec<_>>(),
                [(owner, Some("PETER_MEET"))]
            );
            battle.monsters[0].advance_ai_sound();
            assert!(battle.take_boss_appear_audio().next().is_none());
        }
        host.monsters[0].die()?;
        let packet = host.monsters[0].state_packet();
        assert!(peer.monsters[0].receive(&room.collision, ObjectMessage::State(packet))?);
        assert!(peer.monsters[0].hp > 0);
        for battle in [&mut host, &mut peer] {
            assert_eq!(
                battle.take_boss_appear_audio().collect::<Vec<_>>(),
                [(owner, None)]
            );
            let m = &mut battle.monsters[0];
            let x = m.position()[0];
            if id == 1077 {
                assert!(
                    matches!(m.take_speech(|| 14), Some(TextValue::Reference { table: 7, key })
                    if key == "speech_on_situation_1885")
                );
            }
            assert!(m.take_speech(|| 0).is_none());
            assert_eq!(
                battle.take_object_audio(),
                [(owner, x, -1, Some("PETER_DIE"))]
            );
            battle.monsters[0].confirm_death()?;
            battle.monsters[0].confirm_death()?;
            battle.monsters[0].advance_ai_sound();
            assert!(battle.take_boss_appear_audio().next().is_none());
            assert!(battle.take_object_audio().is_empty());
            assert!(battle.monsters[0].take_speech(|| 0).is_none());
        }
    }
    Ok(())
}

/// 首次见敌与死亡同帧时不再提交初见声。注销后同号新实例先停旧声再播放自己的初见声。
#[test]
fn piper_sound_same_frame_and_reuse() -> Result<()> {
    let (_, mut battle) = piper(1077)?;
    battle.monsters[0].confirm_death()?;
    assert!(battle.take_boss_appear_audio().next().is_none());
    assert_eq!(battle.take_object_audio()[0].3, Some("PETER_DIE"));
    let (_, mut battle) = piper(1078)?;
    let id = battle.monsters[0].identity();
    assert_eq!(
        battle.take_boss_appear_audio().next(),
        Some((id, Some("PETER_MEET")))
    );
    let mut gone = battle.monsters.remove(0);
    gone.confirm_death()?;
    battle.retired_audio.capture(&mut gone);
    let (_, mut new) = piper(1096)?;
    battle.monsters.push(new.monsters.remove(0));
    assert_eq!(
        battle.take_boss_appear_audio().collect::<Vec<_>>(),
        [(id, None), (id, Some("PETER_MEET"))]
    );
    Ok(())
}
