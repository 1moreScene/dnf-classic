use super::*;
use crate::physics::round_coordinate;

/// 逐个经过正式装配，直接拿原 ANI 六列坐标检查主体和装备。普通戮蛊与同族无入口的成员保持原大。
#[test]
fn monster_scale_initial() -> Result<()> {
    let (pvf, mut room, battle, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    let mut checked = [0; 3];
    for (id, scale) in [
        (11, 0.8),
        (12, 1.55),
        (13, 0.95),
        (14, 0.8),
        (15, 1.),
        (16, 40. * 0.01),
        (17, 155. * 0.01),
        (53, 1.5),
        (251, 1.5),
        (908, 1.55),
        (1030, 1.3),
        (1083, 80. * 0.01),
        (1084, 1.),
        (1085, 1.5),
        (3001, 1.5),
        (10001, 0.95),
        (42001, 1.1),
        (43002, 1.2),
        (50002, 0.95),
        (50069, 120. * 0.01),
        (50507, 120. * 0.01),
    ] {
        // 战场能力表以地下城登记为键。
        room.monster_difficulty.dungeon_index = matches!(id, 42001 | 43002).then_some(2000);
        let m = native_behavior::native_monster(&pvf, &maps, &room, &battle.monsters[0].info, id)?;
        assert_eq!(m.motion_scale(), scale, "{id} {:?}", m.display().name);
        let scaled = |v: &[i32; 6]| v.map(|x| round_coordinate(x as f32 * scale));
        for motion in std::iter::once(&m.data.idle).chain(m.data.skills.iter().map(|s| &s.motion)) {
            if !motion.body.ends_with(".ani") || motion.command_only {
                continue;
            }
            let read = |path: &str| {
                AnimationClip::from_animation(&Animation::parse_for_playback(&pvf.read(path)?)?)
            };
            let src = read(&motion.body)?;
            assert_eq!(src.frames.len(), motion.body_clip.frames.len());
            for (raw, frame) in src.frames.iter().zip(&motion.body_clip.frames) {
                checked[0] += raw.damage_boxes.len();
                checked[1] += raw.attack_boxes.len();
                assert!(
                    raw.damage_boxes
                        .iter()
                        .map(scaled)
                        .eq(frame.damage_boxes.iter().copied()),
                    "{id}"
                );
                assert!(
                    raw.attack_boxes
                        .iter()
                        .map(scaled)
                        .eq(frame.attack_boxes.iter().copied()),
                    "{id}"
                );
            }
            let layers = motion
                .layers
                .iter()
                .zip(&motion.equipment_slots)
                .filter(|(_, slot)| slot.is_some());
            for ((path, _), (_, boxes)) in layers.zip(&motion.equipment_boxes) {
                let src = read(path)?;
                assert_eq!(src.frames.len(), boxes.len());
                for (raw, frame) in src.frames.iter().zip(boxes) {
                    checked[2] += raw.attack_boxes.len();
                    assert!(
                        raw.attack_boxes
                            .iter()
                            .map(scaled)
                            .eq(frame.iter().copied()),
                        "{id} {path}"
                    );
                }
            }
        }
    }
    assert!(checked.iter().all(|&n| n > 0), "{checked:?}");
    Ok(())
}

/// 同一虚表的召唤物和地图怪按来源区分，仍读各自 MOB 的端点。
#[test]
fn monster_scale_summons() -> Result<()> {
    let (pvf, ..) = fixture()?;
    let paths = Doc::paths(&pvf)?;
    for id in [900, 901, 902, 903, 904, 905, 55025] {
        let (_, mob) = Doc::load(&pvf, &paths, id)?;
        let (mid, end) = match id {
            904 => (140., 160.),
            905 => (100., 100.),
            _ => (115., 130.),
        };
        for (level, expected) in [(0, 1.), (15, mid * 0.01), (30, end * 0.01)] {
            assert_eq!(
                motion_scale::initial(&mob, id, level)?,
                expected,
                "{id} {level}"
            );
        }
    }
    Ok(())
}

/// 两席的可解除附加合计增加才触发，累计五档。等级重读保留已损生命，换动作按新比例重建。
#[test]
fn monster_scale_growth() -> Result<()> {
    let (pvf, room, mut battle, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    let mut local = actor(&pvf, 11, [400, 180, 0])?;
    let mut remote = actor(&pvf, 22, [420, 180, 0])?;
    let monster =
        native_behavior::native_monster(&pvf, &maps, &room, &battle.monsters[0].info, 50001)?;
    let start = monster.info.monster_level;
    battle.monsters = vec![monster];
    battle.monsters[0].hp -= 1;
    local
        .runtime
        .common_skills
        .foreign_changes(1, 10, 0, 10000, vec![]);
    battle.monsters[0].check_growth(&local, &[&remote]);
    assert_eq!(battle.monsters[0].motion_scale(), 1.);
    for i in 1..=6u8 {
        for skill in [11, 12] {
            remote
                .runtime
                .common_skills
                .capped_foreign_changes(2, 0, skill, 0, 10000, vec![]);
        }
        let m = &mut battle.monsters[0];
        m.check_growth(&local, &[&remote]);
        m.check_growth(&local, &[&remote]);
        let now = i32::from(i);
        battle.resolve_growth(&pvf, now)?;
        let m = &mut battle.monsters[0];
        assert_eq!(m.info.monster_level, start + i.min(5));
        assert_eq!(m.hp, m.max_hp() - 1);
        assert_eq!(
            m.motion_scale(),
            [1.1, 1.2, 1.3, 1.4, 1.5, 1.5][usize::from(i - 1)]
        );
        m.switch(State::Waiting, now)?;
        let raw = &m.data.idle.body_clip.frames[0].damage_boxes;
        let scaled = &m.animation.clip.frames[0].damage_boxes;
        assert!(!raw.is_empty());
        assert!(
            raw.iter()
                .map(|b| b.map(|v| round_coordinate(v as f32 * m.motion_scale())))
                .eq(scaled.iter().copied())
        );
        remote.runtime.common_skills.disenchant();
        m.check_growth(&local, &[&remote]);
    }
    Ok(())
}

/// 直接经过原槽换态，分别核对 ETC 附件、独立死亡特效和幼虫的图像覆盖。
#[test]
fn monster_scale_effects() -> Result<()> {
    let (pvf, room, battle, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    let spawn =
        |id| native_behavior::native_monster(&pvf, &maps, &room, &battle.monsters[0].info, id);
    for (id, slot, extra) in [(17, 2, 1), (251, 5, 4)] {
        let mut m = spawn(id)?;
        m.switch(State::Attack(m.data.attack_slot(slot).unwrap()), 0)?;
        let path = &m.data.extra_motion(extra).unwrap().body;
        let (layer, offset) = m
            .attached
            .iter()
            .find(|(a, _)| a.path == *path)
            .context("missing ETC")?;
        assert_eq!(
            (layer.scale, *offset, layer.layer),
            (m.motion_scale(), [0; 2], 100)
        );
    }
    for id in [50069, 50507] {
        let mut m = spawn(id)?;
        m.right = false;
        m.assign_act_hp(0, 0)?;
        let effect = m
            .objects
            .effects
            .iter()
            .find(|a| a.path.ends_with("souleteranimation/die.ani"))
            .context("SoulEter Die")?;
        assert_eq!(
            (effect.position, effect.right, effect.scale),
            (m.position(), false, 120. * 0.01)
        );
    }
    let mut larva = spawn(1083)?;
    let clip = larva.animation.clip.clone();
    for hp in [larva.max_hp() / 2, 1, larva.max_hp()] {
        larva.hp = hp;
        larva.update_health_image_rate();
        let rate = (hp as f32 / larva.max_hp() as f32 * larva.motion_scale())
            .max(larva.data.minimum_image_rate.unwrap());
        assert!((larva.animation.image_rate.unwrap()[0] - rate).abs() < 0.00001);
        assert!(Arc::ptr_eq(&clip, &larva.animation.clip));
    }
    Ok(())
}

/// 6809 的尖叫进入消失；刚好达到阈值时留在地下，超过后出土。两条旋转路径分别核对层、粒子和退出。
#[test]
fn monster_scale_nugol() -> Result<()> {
    let (pvf, room, mut b, group) = placement_fixture(6809, 2, 56)?;
    b.install_control(11, Some(group), 0);
    let mut p = actor(&pvf, 11, [300, 190, 0])?;
    p.runtime.controlling = true;
    p.runtime.hit_enabled = false;
    let m = &mut b.monsters[0];
    assert_eq!(m.info.monster_index, 1085);
    assert_eq!(
        m.data.skills.iter().map(|a| a.index).collect::<Vec<_>>(),
        vec![0, 1, 2, 3, 4]
    );
    let check = |m: &Monster, state: u8, indices: &[usize]| {
        assert_eq!(m.state_packet().state, state);
        assert_eq!(m.attached.len(), indices.len());
        for ((a, offset), &index) in m.attached.iter().zip(indices) {
            assert_eq!(a.path, m.data.extra_motion(index).unwrap().body);
            assert_eq!((a.scale, *offset), (1.5, [0, 0]));
        }
    };
    for (back, slot) in [(true, 9), (false, 8)] {
        let stone = m.nugol_stone(back).unwrap();
        assert_eq!(stone.path, m.data.extra_motion(slot).unwrap().body);
        assert_eq!(stone.scale, 1.5);
    }
    b.siroco_scream(0)?;
    check(&b.monsters[0], 18, &[11, 10]);
    let mut now = 0;
    let tick = |b: &mut Battle, p: &mut PlayerCharacter, now: &mut i32| -> Result<()> {
        *now += 20;
        p.runtime.resources.now_ms = *now;
        b.update(p, &room.collision, *now, &[])?;
        let m = &mut b.monsters[0];
        p.particles.advance_monster_particles(
            &pvf,
            &mut m.objects,
            &mut m.object_particles,
            *now,
        )?;
        Ok(())
    };
    let finish = |b: &mut Battle, p: &mut PlayerCharacter, now: &mut i32| -> Result<()> {
        let state = b.monsters[0].state;
        let start = *now;
        while b.monsters[0].state == state && *now - start < 10000 {
            tick(b, p, now)?;
        }
        assert_ne!(b.monsters[0].state, state);
        Ok(())
    };
    finish(&mut b, &mut p, &mut now)?;
    check(&b.monsters[0], 0, &[]);
    assert!(b.monsters[0].nugol_stone(true).is_none());
    assert!(b.monsters[0].nugol_stone(false).is_none());
    b.monsters[0].nugol.as_mut().unwrap().damage = 15000;
    tick(&mut b, &mut p, &mut now)?;
    check(&b.monsters[0], 0, &[]);
    b.monsters[0].nugol.as_mut().unwrap().damage += 1;
    tick(&mut b, &mut p, &mut now)?;
    check(&b.monsters[0], 17, &[]);
    assert_eq!(
        b.monsters[0].nugol_stone(true).unwrap().clock.frame,
        Some(0)
    );
    finish(&mut b, &mut p, &mut now)?;
    for (slot, out, spin, layer, duration) in [(1, 19, 20, 12, 3000), (2, 23, 24, 13, 7000)] {
        b.monsters[0].switch(State::Attack(slot), now)?;
        check(&b.monsters[0], out, &[]);
        finish(&mut b, &mut p, &mut now)?;
        check(&b.monsters[0], spin, &[layer]);
        assert_eq!(
            b.monsters[0].nugol_stone(false).unwrap().clock.frame,
            Some(4)
        );
        assert!(b.monsters[0].can_reflect_projectile());
        let start = now;
        finish(&mut b, &mut p, &mut now)?;
        assert_eq!(now - start, duration);
        check(&b.monsters[0], 21, &[]);
        assert!(!b.monsters[0].can_reflect_projectile());
        finish(&mut b, &mut p, &mut now)?;
        check(&b.monsters[0], 0, &[]);
    }
    assert!(b.summons.emitted.contains(&30545));
    Ok(())
}

/// 真实控制席在旋转中创建针。接收席拒绝错误坐标、越权和重放，且自身不重复发射。
#[test]
fn monster_scale_nugol_peer() -> Result<()> {
    use dnf_protocol::peer::{ObjectMessage, ParticleMovement, PassiveObjectPacket};
    let (pvf, room, mut host, group) = placement_fixture(6809, 2, 56)?;
    let mut guest = Battle::load(&pvf, &MapCatalog::load(&pvf)?, &room, false, 0)?;
    host.install_control(11, Some(group), 0);
    guest.install_control(22, Some(group), 0);
    let mut player = actor(&pvf, 11, [600, 230, 0])?;
    let other = actor(&pvf, 22, [600, 250, 0])?;
    // 7EAD05→5009D0→507B40 的首次模式 15 会请求待机，先完成这轮，再独立验证旋转发针。
    player.runtime.resources.now_ms=334;
    host.update(&mut player,&room.collision,334,&[&other])?;
    assert_eq!(host.monsters[0].native_ai_mode.mode,15);
    host.monsters[0].switch(State::Attack(1), 334)?;
    let mut seen = 0;
    for now in (334..=4834).step_by(20) {
        player.runtime.resources.now_ms = now;
        host.update(&mut player, &room.collision, now, &[&other])?;
        let mut messages = vec![];
        host.collect_peer([0x111, 11], [0; 2], now, &mut messages)?;
        for msg in messages {
            if msg.opcode == 5 {
                if let Some(ObjectMessage::State(packet)) =
                    ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| guest.motion(id))?
                {
                    guest.monsters[0].last = Some(now);
                    assert!(guest.receive_object(
                        11,
                        ObjectMessage::State(packet),
                        &room.collision
                    )?);
                }
            } else if msg.opcode == 0x15
                && let Ok(mut packet) =
                    PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)
                && packet.index == 30545
            {
                assert_eq!(packet.motion.position[2], 135);
                assert!(!guest.receive_native_throw(22, &packet, &room.collision, now)?);
                packet.motion.position[2] += 1;
                assert!(!guest.receive_native_throw(11, &packet, &room.collision, now)?);
                packet.motion.position[2] -= 1;
                assert!(guest.receive_native_throw(11, &packet, &room.collision, now)?);
                assert!(!guest.receive_native_throw(11, &packet, &room.collision, now)?);
                seen += 1;
            }
        }
        if seen > 0 {
            break;
        }
    }
    assert!(seen > 0);
    assert!(guest.summons.emitted.is_empty());
    Ok(())
}

/// 7EDB51 生命跨过首个阈值，原槽四只吐一次。接着由实际生成的幼虫触发吞食和恢复。
#[test]
fn monster_scale_nugol_eat() -> Result<()> {
    let (pvf, room, mut b, _) = placement_fixture(6809, 2, 56)?;
    b.install_control(11, None, 0);
    let mut p = actor(&pvf, 11, [600, 230, 0])?;
    p.runtime.hit_enabled = false;
    // 让生命跨过阈值发生在 7EAD11 首次切入模式 15 之后，避免入场待机中断吞食。
    p.runtime.resources.now_ms=334;
    b.update(&mut p,&room.collision,334,&[])?;
    assert_eq!(b.monsters[0].native_ai_mode.mode,15);
    let hp = b.monsters[0].max_hp() * 79 / 100;
    b.monsters[0].hp = hp;
    let mut count = 0;
    let mut ate = false;
    for now in (354..=9354).step_by(20) {
        p.runtime.resources.now_ms = now;
        b.update(&mut p, &room.collision, now, &[])?;
        b.resolve_act_summons(&pvf, &room.collision, &mut p, now)?;
        count = count.max(
            b.monsters
                .iter()
                .filter(|m| m.info.monster_index == 1083)
                .count(),
        );
        ate |= b.monsters[0].state == State::Custom(8);
        if ate && b.monsters[0].hp > hp && b.monsters[0].state != State::Custom(8) {
            break;
        }
    }
    assert_eq!(count, 3);
    assert!(ate && b.monsters[0].hp > hp);
    Ok(())
}

/// 15h 的无寿命球和定点激光使用同一个口部偏移，接收席按原 OBJ 分别建立飞行与两层横向光束。
#[test]
fn monster_scale_nugol_ball_and_laser() -> Result<()> {
    use dnf_protocol::peer::{
        ObjectMessage, ParticleMovement, PassiveObjectPacket, StationaryObjectPacket,
    };
    let (pvf, room, _, group) = placement_fixture(6809, 2, 56)?;
    let maps = MapCatalog::load(&pvf)?;
    for (slot, right) in [(0, true), (0, false), (3, true), (3, false)] {
        let mut host = Battle::load(&pvf, &maps, &room, false, 0)?;
        let mut guest = Battle::load(&pvf, &maps, &room, false, 0)?;
        host.install_control(11, Some(group), 0);
        guest.install_control(22, Some(group), 0);
        let mut player = actor(&pvf, 11, [600, 230, 0])?;
        let other = actor(&pvf, 22, [600, 250, 0])?;
        let king = &mut host.monsters[0];
        king.right = right;
        king.switch(State::Attack(slot), 0)?;
        let [x, y, z] = king.position();
        let id = king.identity();
        let mut seen = 0;
        let duration = king.animation.scaled_duration_ms();
        for now in (0..duration).step_by(20) {
            player.runtime.resources.now_ms = now;
            host.update(&mut player, &room.collision, now, &[&other])?;
            let mut messages = vec![];
            host.collect_peer([0x111, 11], [0; 2], now, &mut messages)?;
            for msg in messages {
                // 04 传递朝向，05 只有状态和攻击槽。按发包顺序处理后才核对 15h 的口部坐标。
                if matches!(msg.opcode, 4 | 5) {
                    if let Some(obj) =
                        ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| guest.motion(id))?
                        && obj.identity() == id
                    {
                        guest.monsters[0].last = Some(now);
                        assert!(guest.receive_object(11, obj, &room.collision)?);
                    }
                    continue;
                }
                if msg.opcode != 0x15 {
                    continue;
                }
                assert_eq!(guest.monsters[0].right, right);
                assert_eq!(guest.monsters[0].state, State::Attack(slot));
                if slot == 3 {
                    let mut packet = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                    assert_eq!((packet.index, packet.parameter), (30546, 30));
                    assert_eq!(
                        packet.position.map(i32::from),
                        [x + if right { 190 } else { -190 }, y, z + 127]
                    );
                    packet.parameter += 1;
                    assert!(!guest.receive_laser(11, &packet, &room.collision, now)?);
                    packet.parameter -= 1;
                    assert!(guest.receive_laser(11, &packet, &room.collision, now)?);
                    assert!(!guest.receive_laser(11, &packet, &room.collision, now)?);
                    for b in [&host, &guest] {
                        let objects = &b.monsters[0].objects.instances;
                        assert_eq!(objects.len(), 1);
                        let o = &objects[0];
                        assert_eq!(o.object_layers().len(), 1);
                        let offsets = o
                            .laser_segments()
                            .map(|(offset, layer)| {
                                assert_eq!(layer.scale, 1.);
                                offset
                            })
                            .collect::<Vec<_>>();
                        assert_eq!(offsets.len(), 60);
                        for (j, offset) in offsets.iter().enumerate() {
                            assert_eq!(
                                *offset,
                                [(j as i32 / 2) * if right { 100 } else { -100 }, 0]
                            );
                        }
                    }
                    seen += 1;
                    continue;
                }
                let mut packet =
                    PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)?;
                assert_eq!(packet.index, 30544);
                assert_eq!(
                    packet.motion.position,
                    [x + if right { 190 } else { -190 }, y, z + 127]
                );
                assert_eq!((packet.motion.gravity, packet.motion.life), (1000, 0));
                packet.motion.right = !right;
                packet.motion.position[0] = x + if right { -190 } else { 190 };
                assert!(!guest.receive_native_throw(11, &packet, &room.collision, now)?);
                packet.motion.right = right;
                packet.motion.position[0] = x + if right { 190 } else { -190 };
                assert!(guest.receive_native_throw(11, &packet, &room.collision, now)?);
                assert!(!guest.receive_native_throw(11, &packet, &room.collision, now)?);
                for b in [&host, &guest] {
                    let o = &b.monsters[0].objects.instances[0];
                    assert_eq!((o.received_state, o.body_scale()), (Some(2), 1.));
                }
                seen += 1;
            }
        }
        assert_eq!(seen, 1);
    }
    Ok(())
}
