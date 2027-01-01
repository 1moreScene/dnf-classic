//! Citris-60 怪物本体、ACT 和原生附层的声音回放。指定动作以隔离 AI 选招。
use super::*;

/// 从同版 MOB 和正式的装备、动作加载器构造怪物，保留房间分配的对象号。
fn spawn(room: &Room, battle: &mut Battle, id: u16) -> Result<()> {
    let (pvf, maps) = antberr_archive();
    let info = MapMonster {
        monster_index: id,
        ..battle.monsters[0].info.clone()
    };
    let data = Template::load(
        pvf,
        &maps.monster_resources.paths,
        &info,
        &maps.monster_tables,
        &maps.monster_resources,
        Origin::Map(room.monster_difficulty, 0),
    )?;
    battle.monsters[0] = Monster::spawn(Arc::new(data), info, [400, 250, 0], true, 0)?;
    battle.monsters[0].set_master(Some(11), 0);
    Ok(())
}

/// 逐项推进 12 个编号的 36 处 ANI 声明、同动作的 4 处 ACT 声音和卡西利亚斯的 9 处原生附层声音。
#[test]
fn registered_frames() -> Result<()> {
    use State::{Attack, Custom, Knockback};
    let (pvf, maps) = antberr_archive();
    let (room, mut battle, _) = placement_with_maps(pvf, maps, 7106, 0, 58)?;
    let player = actor(pvf, 11, [100, 250, 0])?;
    let cases: &[(u16, State, &[&str])] = &[
        (83, Attack(0), &["AUPPER_SWING", "AUPPER_CRASH"]),
        (84, Attack(0), &["ATK_DARKLIGHTNING"]),
        (604, Attack(1), &["AQUARESS_ATK_01"]),
        (607, Attack(0), &["GLARINE_ATK"]),
        (607, Attack(1), &["GLARINE_ATK"]),
        (
            904,
            Attack(5),
            &[
                "ECHEVERRA_READY",
                "ECHEVERRA_READY",
                "ECHEVERRA_LASER",
                "ECHEVERRA_LASER",
            ],
        ),
        (60020, Attack(1), &["AQUARESS_ATK_01"]),
        (60022, Attack(0), &["GLARINE_ATK"]),
        (60022, Attack(1), &["GLARINE_ATK"]),
        (60024, Attack(0), &["R_TSLASH", "CASILLAS_SWORD_PUT"]),
        (60024, Attack(1), &["UPPER_SLASH_01", "CASILLAS_SWORD_PUT"]),
        (60024, Attack(2), &["HADOUKEN", "CASILLAS_SWORD_PUT"]),
        (60024, Custom(5), &["CASILLAS_FLASH", "CASILLAS_FLASH"]),
        (60024, Custom(6), &["KEIGA_ATK"]),
        (60024, Custom(7), &["CASILLAS_ATK", "CASILLAS_SWORD_PUT"]),
        (60030, Knockback(0), &["R_BIRD_CRY_D"]),
        (60030, Knockback(1), &["R_BIRD_CRY_D"]),
        (60030, Attack(0), &["FREET_BITE"]),
        (60030, Attack(1), &["R_BIRD_CRY_E", "THROW_RAT"]),
        (
            60030,
            Attack(2),
            &["FREET_FIREBALL_01", "R_BIRD_CRY_E", "FREET_FIREBALL_02"],
        ),
        (60030, Attack(3), &["R_BIRD_CRY_E"]),
        (
            56103,
            Attack(1),
            &["WATERSOUL_CAST", "AQUARESS_ATK_01", "AQUARESS_ATK_01"],
        ),
        (61524, Knockback(0), &["R_BIRD_CRY_D"]),
        (61524, Knockback(1), &["R_BIRD_CRY_D"]),
        (61524, Attack(0), &["FREET_BITE", "FREET_BITE"]),
        (61524, Attack(1), &["FREET_FIREBALL_02", "R_BIRD_CRY_E"]),
        (61524, Attack(2), &["FREET_FIREBALL_02", "R_BIRD_CRY_E"]),
        (61340, Custom(1), &["CLICK_BUTTON4"; 5]),
    ];
    for &(id, selection, expected) in cases {
        spawn(&room, &mut battle, id).with_context(|| format!("MOB {id}"))?;
        let m = &mut battle.monsters[0];
        let (state, start) = if let Attack(slot) = selection {
            let index = m
                .data
                .attack_slot(slot)
                .with_context(|| format!("{id} attack {slot}"))?;
            (Attack(index), m.prepare_attack_replay(index)?)
        } else {
            (selection, 0)
        };
        m.switch(state, start)?;
        let identity = m.identity();
        let x = m.position()[0];
        // 状态安装时可能另有 MOB 攻击声，与 ANI 和 ACT 帧声明分别核对。
        battle.take_object_audio();
        let mut actual = Vec::new();
        for dt in (0..=8000).step_by(10) {
            let m = &mut battle.monsters[0];
            let frames = m.animation.advance(start + dt)?;
            m.advance_layers(&frames, start + dt)?;
            m.play_frame_sounds(&player);
            m.play_frame_sounds(&player);
            for (owner, position, group, tag) in battle.take_object_audio() {
                assert_eq!((owner, position, group), (identity, x, -1));
                actual.push(tag.unwrap().to_owned());
            }
            if actual.len() >= expected.len() {
                break;
            }
        }
        assert_eq!(actual, expected, "{id} {selection:?}");
    }
    Ok(())
}

/// 同一次推进跨过 ANI 第五帧时不补播。已登记的 ACT 第一帧即使撤下替换文件也不能丢失。
#[test]
fn skipped_ani_and_replaced_act() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    let (room, mut battle, _) = placement_with_maps(pvf, maps, 7106, 0, 58)?;
    let player = actor(pvf, 11, [100, 250, 0])?;
    spawn(&room, &mut battle, 61524)?;
    let m = &mut battle.monsters[0];
    let index = m.data.attack_slot(0).unwrap();
    let id = m.identity();
    let x = m.position()[0];
    m.switch(State::Attack(index), 0)?;
    battle.take_object_audio();
    let m = &mut battle.monsters[0];
    let now = m.animation.GetFrameStartTime(6);
    let entered = m.animation.advance(now)?;
    assert!(entered.contains(&5));
    assert_eq!(m.animation.frame, Some(6));
    m.advance_layers(&entered, now)?;
    m.play_frame_sounds(&player);
    assert_eq!(
        battle.take_object_audio(),
        [(id, x, -1, Some("FREET_BITE"))]
    );
    let m = &mut battle.monsters[0];
    m.switch(State::Waiting, now)?;
    let replacement = Arc::get_mut(&mut m.data)
        .unwrap()
        .skills
        .remove(index)
        .motion;
    m.changed_motion = Some(Arc::new(replacement));
    m.enter_triggers(&[1], now, false)?;
    m.changed_motion = None;
    m.play_frame_sounds(&player);
    assert_eq!(
        battle.take_object_audio(),
        [(id, x, -1, Some("FREET_BITE"))]
    );
    Ok(())
}

/// 05h 只传动作，控制席和观察席分别推进同一怪物。停在同帧不重播，重新起手可以再播。
#[test]
fn peer_state_replay() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    let (room, mut host, group) = placement_with_maps(pvf, maps, 7106, 0, 58)?;
    let (_, mut peer, _) = placement_with_maps(pvf, maps, 7106, 0, 58)?;
    host.install_control(11, Some(group.clone()), 0);
    peer.install_control(22, Some(group), 0);
    let mut a = actor(pvf, 11, [100, 250, 0])?;
    let mut b = actor(pvf, 22, [150, 250, 0])?;
    for battle in [&mut host, &mut peer] {
        spawn(&room, battle, 56103)?;
        battle.monsters[0].next_attack = i32::MAX;
    }
    let id = host.monsters[0].identity();
    for start in [0, 400] {
        let m = &mut host.monsters[0];
        m.switch(State::Attack(m.data.attack_slot(1).unwrap()), start)?;
        assert!(peer.receive_object_at(
            11,
            ObjectMessage::State(m.state_packet()),
            &room.collision,
            Some(start)
        )?);
        for (battle, player) in [(&mut host, &mut a), (&mut peer, &mut b)] {
            let mut actual = Vec::new();
            for now in (start..=start + 350).step_by(10) {
                battle.update(player, &room.collision, now, &[])?;
                let x = battle.monsters[0].position()[0];
                for (owner, position, group, tag) in battle.take_object_audio() {
                    if let Some(tag @ ("AQUARESS_ATK_01" | "WATERSOUL_CAST")) = tag {
                        assert_eq!((owner, position, group), (id, x, -1));
                        actual.push(tag.to_owned());
                    }
                }
            }
            assert_eq!(
                actual,
                ["WATERSOUL_CAST", "AQUARESS_ATK_01", "AQUARESS_ATK_01"]
            );
        }
    }
    Ok(())
}

/// 825180 的普通死亡和召唤退场共用 +6FC。独立图形保留自己的坐标，水精灵第八帧仍可发声。
#[test]
fn higher_spirit_disappearances() -> Result<()> {
    use crate::action::Command;
    let (pvf, maps) = antberr_archive();
    let (room, mut battle, group) = placement_with_maps(pvf, maps, 7106, 0, 58)?;
    battle.install_control(22, Some(group), 0);
    let player = super::summoner::actor(pvf, &[[76, 1], [77, 1], [78, 1], [79, 1]], true)?;
    for id in 604..=607 {
        spawn(&room, &mut battle, id)?;
        assert!(battle.monsters[0].data.spirit_death.is_none());
    }
    let cases: &[(i32, u16, &[i32], &[&str])] = &[
        (78, 60020, &[1], &["AQUARESS_DISAPPEAR", "ASTORM_EXP_WATER"]),
        (76, 60021, &[], &["DMURKER_DISAPPEAR_02"]),
        (77, 60022, &[1, 2], &["GLARINE_DISAPPEAR"]),
        (79, 60023, &[], &["FHULK_DISAPPEAR"]),
    ];
    for &(skill, id, layers, expected) in cases {
        super::summoner_monsters::install(pvf, &room, &mut battle, &player, skill)?;
        let m = battle.monsters.last_mut().unwrap();
        assert_eq!(m.info.monster_index, id);
        if id == 60020 {
            m.hp = 0;
            m.switch(State::Down, 0)?;
        } else {
            m.exit_summon(0)?;
        }
        let effect = m
            .objects
            .effects
            .iter()
            .find(|e| e.path.ends_with("/die.ani"))
            .unwrap();
        assert!(effect.independent && effect.reference.is_some());
        assert_eq!(
            effect.attached.iter().map(|a| a.layer).collect::<Vec<_>>(),
            layers
        );
        let registration = effect.registration as u32;
        let position = effect.position;
        let right = effect.right;
        m.position[0] += 10.;
        let mut actual = Vec::new();
        for now in (0..=1800).step_by(20) {
            m.objects.advance(now, m.position(), false)?;
            m.play_frame_sounds(&player);
            for (object, point, facing, command) in m.objects.outputs.drain(..) {
                if let Command::MotionSound(-1, Some(tag)) = command {
                    assert_eq!((object, point, facing), (registration, position, right));
                    actual.push(tag);
                }
            }
        }
        assert_eq!(actual, expected, "{id}");
        assert!(
            m.objects
                .effects
                .iter()
                .all(|e| e.registration as u32 != registration)
        );
    }
    Ok(())
}
