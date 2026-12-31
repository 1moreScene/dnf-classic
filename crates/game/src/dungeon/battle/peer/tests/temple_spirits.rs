//! 3022 的两只召唤精灵及相同模板的地图来源对照。
use super::*;
use crate::character::{active_status::ActiveStatus, state::CharacterState};

/// 真实 0A 施法、48024 和退出回调，只保留按顺序登记的精灵。
fn cast(index: u16, count: usize) -> Result<(Archive, Room, Battle)> {
    let (pvf, room, mut host, _) = super::temple::bosses()?;
    let mut player = actor(&pvf, 11, [480, 220, 0])?;
    let boss = usize::from(index == 603);
    let owner = host.monsters[boss].identity();
    for n in 0..count {
        let begin = 2000 + n as i32 * 3000;
        let caster = &mut host.monsters[boss];
        caster.switch(State::Ritual(Ritual::Summon), begin - 1000)?;
        caster.switch(State::Waiting, begin)?;
        host.resolve_zealots(&pvf, &room.collision, &mut player, begin)?;
        for now in (begin..=begin + 2000).step_by(20) {
            host.resolve_act_summons(&pvf, &room.collision, &mut player, now)?;
            if host
                .monsters
                .iter()
                .filter(|m| m.info.monster_index == index)
                .count()
                > n
            {
                break;
            }
        }
    }
    host.monsters.retain(|m| m.info.monster_index == index);
    assert_eq!(host.monsters.len(), count);
    assert!(host.monsters.iter().all(|m| m.source() == Some(owner)));
    Ok((pvf, room, host))
}

/// 单个领主精灵用于动作、正式命中和受击测试。
fn summoned(index: u16) -> Result<(Archive, Room, Battle)> {
    cast(index, 1)
}

/// 51F297 的接收者是已登记实例，82C430 进场两次与 8241A0 退出一次并不对称。
#[test]
fn temple_spirit_group() -> Result<()> {
    for id in [602, 603] {
        let (pvf, room, mut b) = cast(id, 2)?;
        let mut player = actor(&pvf, 11, [480, 300, 0])?;
        let mut scene = crate::particle_scene::ParticleScene::default();
        assert_eq!(b.monsters[0].native.spirit_bonus, 10);
        assert_eq!(b.monsters[1].native.spirit_bonus, 0);
        let stats = |m: &Monster| [0, 1, 11].map(|kind| m.equipment_value(kind, 1000));
        // 46F2F0 将 1.02 存为单精度，乘千后向零截断为 1019。
        assert_eq!(
            stats(&b.monsters[0]),
            if id == 603 {
                [1010, 1010, 1019]
            } else {
                [1000; 3]
            }
        );
        b.monsters[1].confirm_death()?;
        for now in [8000, 8010] {
            player.runtime.resources.now_ms = now;
            b.update(&mut player, &room.collision, now, &[])?;
            b.resolve_monster_summons(&pvf, &room.collision, &mut player, &mut scene, now)?;
            assert_eq!(
                b.monsters[0].native.spirit_bonus,
                if id == 602 { 5 } else { 0 }
            );
            assert_eq!(stats(&b.monsters[0]), [1000; 3]);
        }
    }
    Ok(())
}

/// 82C430、82C5C0 使用原 EQU，攻击的准备与发声门槛独立，死亡图形脱离主体。
#[test]
fn temple_spirit_layers() -> Result<()> {
    for (id, glow, sound, death) in [
        (602, "magedarkglow", "DARKSOUL", "DARKSOUL_DIE"),
        (603, "magelightglow", "LIGHTSOUL", "LIGHTSOUL_DMG"),
    ] {
        let (_, _, mut host) = summoned(id)?;
        let m = &mut host.monsters[0];
        assert!(
            m.layers().iter().any(|s| s.contains(glow)),
            "{:?}",
            m.layers()
        );
        m.advance_lower_spirit();
        m.advance_lower_spirit();
        let audio = m.object_audio().collect::<Vec<_>>();
        assert_eq!(audio.len(), 2);
        assert_eq!(audio[0].0, 16);
        assert_eq!(audio[0].1.unwrap(), format!("{sound}_01_LOOP"));
        assert_eq!(audio[1].1.unwrap(), format!("{sound}_CREATE"));
        for (slot, threshold) in [(0, 2), (1, if id == 602 { 3 } else { 4 })] {
            let start = 4010 + slot as i32 * 10000;
            m.switch(State::Attack(slot), start)?;
            assert!(
                m.layers()
                    .iter()
                    .any(|s| s.ends_with(&format!("{glow}/attack{}.ani", slot + 1))),
                "{:?}",
                m.layers()
            );
            let flash = m
                .attached
                .iter()
                .any(|(a, _)| a.layer == 100 && a.path.ends_with("attack2effect.ani"));
            assert_eq!(flash, id == 603 && slot == 1);
            let ready = m.object_audio().collect::<Vec<_>>();
            assert_eq!(ready.len(), 1);
            assert_eq!(
                ready[0].1.unwrap(),
                format!("{sound}_ATK_{}_READY", slot + 1)
            );
            for now in (start..start + 10000).step_by(5) {
                m.animation.advance(now)?;
                m.advance_lower_spirit();
                if m.animation.frame.is_some_and(|f| f >= threshold) {
                    break;
                }
                assert!(m.object_audio().next().is_none());
            }
            m.advance_lower_spirit();
            let body = m.object_audio().collect::<Vec<_>>();
            assert_eq!(body.len(), 1, "{id} {slot} {:?}", m.animation.frame);
            assert_eq!(body[0].1.unwrap(), format!("{sound}_ATK_{}", slot + 1));
        }
        m.die()?;
        assert_eq!(m.alpha(), 0);
        let fx = m.objects.effects.last().unwrap();
        assert!(fx.independent && fx.path.ends_with("animation/die.ani"));
        assert_eq!((fx.position, fx.right), (m.position(), m.right));
        assert_eq!(fx.attached.len(), usize::from(id == 603));
        if id == 603 {
            assert_eq!(fx.attached[0].layer, 100);
        }
        m.confirm_death()?;
        assert_eq!(
            m.object_audio().collect::<Vec<_>>(),
            [(-1, Some(death)), (16, None)]
        );
        assert!(m.object_audio().next().is_none());
    }
    let (_, _, b, _) = placement_fixture(7001, 4, 47)?;
    assert!(
        b.monsters[0]
            .layers()
            .iter()
            .any(|s| s.contains("light1glow"))
    );
    Ok(())
}

/// 本体 +268 到 +424、0E。以已有 13 的 STUCK 位隔离本次受击反应，使用原 ATK 判破招和背击。
#[test]
fn temple_spirit_contact() -> Result<()> {
    for (id, kind, level) in [
        (602, ActiveStatus::Curse, 47),
        (603, ActiveStatus::Stun, 44),
    ] {
        let (pvf, _, mut host) = summoned(id)?;
        let m = &mut host.monsters[0];
        let attack = m.data.skills[0].attack.as_ref().unwrap();
        for (gate, controller) in [(false, true), (true, false), (true, true)] {
            let mut player = actor(&pvf, 11, [480, 220, 0])?;
            player.runtime.controlling = controller;
            player.runtime.resources.facing = facing(true);
            if id == 602 && gate {
                player.runtime.action.state = CharacterState::NormalAttack;
            }
            let bounds = CollisionBox::from_bounds([480, 220, 0, 5, 3, 21]);
            let packet = crate::global::network::SendHitObjectPacket(
                &mut player,
                m.identity(),
                [0x111, 11],
                bounds,
                true,
            );
            player.runtime.damage.random.borrow_mut().seed = (0..)
                .find(|&seed| crate::random::room_random(seed, 0, 10000) == 0)
                .unwrap();
            let contact = Contact {
                bounds,
                direction: facing(id != 603 || !gate),
                facing: facing(false),
                custom: None,
            };
            Monster::strike_packet(
                (&m.data, MONSTER, 0.),
                &m.attack_values(),
                (m.identity(), m.identity()),
                m.position(),
                &mut vec![],
                &mut player,
                &host.rules,
                attack,
                0,
                contact,
                &mut host.effects,
                Some(&packet),
                None,
            )?;
            let statuses = &player.runtime.resources.statuses;
            assert_eq!(
                statuses.has(kind),
                gate && controller,
                "{id} {gate} {controller}"
            );
            if gate && controller {
                let state = &statuses.get(kind).instances[0];
                assert_eq!(
                    (state.level, state.source.identity),
                    (level, Some(m.identity()))
                );
                assert!(
                    statuses
                        .outgoing
                        .iter()
                        .any(|p| p.status == kind as u8 && p.level == level as u16)
                );
            }
        }
    }
    Ok(())
}

/// 使用实际地图碰撞处理 824970，恰好相同的 X 取负方向，召唤高度保留。
#[test]
fn temple_spirit_warp() -> Result<()> {
    let (_, room, mut host) = summoned(603)?;
    let m = &mut host.monsters[0];
    let origin = [480, 300, 0];
    for (x, sample, wanted) in [(479, 9, 530), (480, 0, 430), (481, 10, 481)] {
        m.position = [x as f32, 300., 40.];
        m.wisp_hit(false, origin, || panic!());
        m.wisp_hit(true, origin, || sample);
        m.apply_wisp_warp(&room.collision);
        assert_eq!(m.position(), [wanted, 300, 40]);
    }
    // MAP 3022 的 (530,220) 不通行，4A646A 按 5 个像素逐行修正。
    m.position = [479., 300., 40.];
    m.wisp_hit(true, [480, 220, 0], || 0);
    m.apply_wisp_warp(&room.collision);
    assert_eq!(m.position(), [530, 255, 40]);
    // 603 使用 +210 的浮空类型，瞬移不能额外生成抛射轴。
    assert!(!m.advance_launch(&room.collision, 1)?);
    assert_eq!(m.position(), [530, 255, 40]);
    Ok(())
}

/// 与 CNAdor2 共用法师实际草人，精灵通过 824F40 自然发现和吞食。
#[test]
fn temple_spirit_decoy() -> Result<()> {
    for row in [602, 603] {
        let (pvf, room, mut b) = summoned(row)?;
        let (mut p, _, packet) = super::noirpera::ador_decoy::decoy(&pvf, 11, 0)?;
        let start = b.monsters[0].created;
        b.install_control(11, None, start);
        // 602 从召唤高度自然落地后再挪到草人旁，603 保留自身的浮空高度。
        let monster = &mut b.monsters[0];
        assert!(!monster.advance_launch(&room.collision, 1000)?);
        monster.set_attack_position([520, 300, monster.position()[2]]);
        let mut phases = vec![];
        for now in (start + 10..start + 2500).step_by(10) {
            p.update(now, &Default::default(), Some(&room.collision))?;
            b.monsters[0].next_attack = i32::MAX;
            b.update(&mut p, &room.collision, now, &[])?;
            let state = b.monsters[0].state_packet().state;
            if matches!(state, 17 | 18) && !phases.contains(&state) {
                phases.push(state);
            }
            if state == 18 {
                break;
            }
        }
        let m = &b.monsters[0];
        assert_eq!(
            phases,
            [17, 18],
            "{row} {:?} {:?} {:?} {:?}",
            m.position(),
            m.state,
            m.control.target,
            m.ador.decoy.target
        );
        assert!(
            m.attack_body()
                .body
                .to_ascii_lowercase()
                .ends_with("eatdecoy.ani")
        );
        assert_eq!(b.monsters[0].changes.len(), 1);
        assert!(
            p.objects
                .instances
                .iter()
                .filter(|o| o.network_identity() == Some(packet.identity))
                .all(|o| o.dead)
        );
    }
    Ok(())
}
