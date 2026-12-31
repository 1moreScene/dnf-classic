//! 南门天堂炮和眩击枪杰娜的实际选招、受击反应、投射物和二次攻击。
use super::*;

/// 由普通 MAP 摆放创建怪物，每个样例重新初始化冷却和随机序列。
fn south(map: u16, row: u8) -> Result<(&'static Archive, Room, Battle)> {
    let (pvf, maps) = antberr_archive();
    let (room, mut battle, _) = placement_with_maps(pvf, maps, map, row, 60)?;
    battle.install_control(11, None, 0);
    Ok((pvf, room, battle))
}

/// 准确区分近、中、远程的 X 范围、炮击后的后坐动作和受击冲刺。
#[test]
fn antberr_decisions() -> Result<()> {
    for (map, row, dx, cooling, expected) in [
        (10018, 0, 250, None, Some(0)),
        (10018, 0, 45, Some(0), Some(1)),
        (10018, 0, 120, Some(0), None),
        (10037, 3, 130, None, Some(1)),
        (10037, 3, 160, None, Some(0)),
        (10037, 3, 200, Some(0), Some(3)),
        (10037, 3, 320, None, Some(2)),
        (10037, 3, 400, None, None),
    ] {
        let (_, _, mut b) = south(map, row)?;
        let m = &mut b.monsters[0];
        let [x, y, _] = m.position();
        m.right = true;
        if let Some(i) = cooling {
            let slot = m.data.attack_slot(i).unwrap();
            m.attack_timers[slot].start(m.data.skills[slot].cooltime, 4900);
        }
        let choice = m
            .decide_attack([x + dx, y, 0], 0, 5000, || 0, |_, _| 0)
            .map(|s| m.data.skills[s].index);
        assert_eq!(choice, expected, "{map} x={dx} cd={cooling:?}");
    }
    let (_, _, mut b) = south(10037, 3)?;
    let m = &mut b.monsters[0];
    let at = m.position();
    assert!(m.hit_event(at, 0, ai::Event::Hit(false), 5000, || 0, |_| false)?);
    assert!(matches!(m.state,State::Attack(slot) if m.data.skills[slot].index==4));
    Ok(())
}

/// 同一发炮弹或手雷仅能产生一次爆炸，飞刀按三个和五个实际实例计数。分别回放两朝向。
#[test]
fn antberr_projectiles() -> Result<()> {
    for (map, row, slot, source, count, final_id) in [
        (10018, 0, 0, 8044, 1, 8846),
        (10037, 3, 0, 8401, 3, 8401),
        (10037, 3, 2, 8401, 5, 8401),
        (10037, 3, 3, 8336, 1, 8337),
    ] {
        for right in [false, true] {
            let (pvf, room, mut b) = south(map, row)?;
            let m = &mut b.monsters[0];
            let [x, y, _] = m.position();
            let mut p = actor(pvf, 11, [x + if right { 90 } else { -90 }, y, 0])?;
            let target = super::candidate_test::character(11, 0, p.runtime.position());
            p.runtime.hit_enabled = false;
            p.objects.install_scene(
                p.runtime.network_identity.unwrap(),
                false,
                Arc::from([target]),
            );
            m.set_master(Some(11), 0);
            m.control.target = Some(target.key);
            m.next_think = 20000;
            m.right = right;
            m.switch(State::Attack(m.data.attack_slot(slot).unwrap()), 0)?;
            let mut seen = BTreeMap::new();
            let mut attack = false;
            let mut particles = crate::particle_scene::ParticleScene::default();
            for now in (0..=4500).step_by(10) {
                p.runtime.resources.now_ms = now;
                b.update(&mut p, &room.collision, now, &[])?;
                b.resolve_monster_summons(pvf, &room.collision, &mut p, &mut particles, now)?;
                let m = &mut b.monsters[0];
                p.particles.advance_monster_particles(
                    pvf,
                    &mut m.objects,
                    &mut m.object_particles,
                    now,
                )?;
                for o in &m.objects.instances {
                    seen.entry(o.id)
                        .or_insert((o.definition.index, o.position(), now));
                    if o.definition.index == final_id {
                        assert!(
                            o.attack.is_some()
                                && !o.target_controlled_field()
                                && o.map_source_level.is_none(),
                            "{map} slot={slot} OBJ {final_id} ATK={} 地图判定={} 来源等级={:?}",
                            o.attack.is_some(),
                            o.target_controlled_field(),
                            o.map_source_level
                        );
                        attack |= o
                            .animation
                            .as_ref()
                            .and_then(|a| a.current_frame())
                            .is_some_and(|f| !f.attack_boxes.is_empty());
                    }
                }
                b.finish_solo_frame()?;
                if attack
                    && seen.values().filter(|v| v.0 == source).count() >= count
                    && !matches!(b.monsters[0].state, State::Attack(_))
                {
                    break;
                }
            }
            assert_eq!(
                seen.values().filter(|v| v.0 == source).count(),
                count,
                "{map} slot={slot} right={right} {seen:?}"
            );
            assert_eq!(
                seen.values().filter(|v| v.0 == final_id).count(),
                count,
                "{map} slot={slot} right={right} {seen:?}"
            );
            if source == 8336 {
                let (_, start, fired) = seen.values().find(|v| v.0 == source).unwrap();
                let (_, end, blast) = seen.values().find(|v| v.0 == final_id).unwrap();
                // 无接触时由 time + 300 触发。保留 Z，沿跳刀 PTL 每秒飞行 400 像素。
                assert_eq!(blast - fired, 300, "{seen:?}");
                assert_eq!(end[2], start[2]);
                assert_eq!(end[0] - start[0], if right { 120 } else { -120 });
            }
            assert!(attack, "{map} slot={slot} right={right} {seen:?}");
        }
    }
    Ok(())
}

/// 杰娜槽一每个有效帧重置命中记录，停帧时不可重复，保留同一动作的光效和异常槽。
#[test]
fn antberr_stun_gun() -> Result<()> {
    let (pvf, room, mut battle) = south(10037, 3)?;
    let m = &mut battle.monsters[0];
    let [x, y, _] = m.position();
    let mut p = actor(pvf, 11, [x + 70, y, 0])?;
    p.runtime.hit_enabled = false;
    m.set_master(Some(11), 0);
    m.right = true;
    m.next_think = 20000;
    m.probe_attack(1, 0)?;
    // Attack2.act 还声明了帧 6，二进制 Attack2.ani 实际只有 6 帧。
    assert_eq!(m.animation.clip.frames.len(), 6);
    let mut seen = std::collections::BTreeSet::new();
    let mut spark = false;
    let mut active = std::collections::BTreeSet::new();
    for now in (0..=3000).step_by(5) {
        p.runtime.resources.now_ms = now;
        battle.update(&mut p, &room.collision, now, &[])?;
        let m = &mut battle.monsters[0];
        let State::Attack(slot) = m.state else {
            break;
        };
        let skill = &m.data.skills[slot];
        spark |= m
            .attached
            .iter()
            .any(|(a, _)| a.path.to_ascii_lowercase().ends_with("/spark.ani"));
        if let Some(f) = m.animation.frame {
            if let Some(exec) = m.act_movement.as_ref().filter(|e| e.evaluated) {
                seen.extend(exec.resets.iter().copied());
            } else if skill.motion.resets.contains(&f) {
                seen.insert(f);
            }
            if let Some(attack) = skill.active_attack(m.attack_body(), m.act_movement.as_deref(), f)
                && !m.animation.clip.frames[f].attack_boxes.is_empty()
            {
                assert_eq!(attack.active_status[0].duration, 3000);
                assert_eq!(attack.active_status[1].duration, 5000);
                assert_eq!(attack.active_status[1].parameters, [50]);
                active.insert(f);
            }
        }
        battle.finish_solo_frame()?;
    }
    assert_eq!(seen, (0..6).collect());
    assert_eq!(active, (2..6).collect());
    assert!(spark, "缺少电击附层");
    Ok(())
}

/// 天堂炮的末动作只有视觉与震屏。进入死亡时创建一次，重复结算不能重复发射碎片。
#[test]
fn antberr_cannon_death() -> Result<()> {
    use crate::action::Command;
    use crate::particle_scene::{ParticleRandom, Visual};
    let (pvf, room, mut b) = south(10018, 0)?;
    let mut p = actor(pvf, 11, [410, 284, 0])?;
    let mut effects = crate::particle_scene::ParticleScene::default();
    b.update(&mut p, &room.collision, 0, &[])?;
    // destroy.ptl 随机决定碎片的出生高度。固定回放时钟，避免首帧所有碎片都已落地回收。
    let random = ParticleRandom {
        clock: || 0,
        ..Default::default()
    };
    p.particles.configure(p.particles.frame(), &random);
    let m = &mut b.monsters[0];
    m.set_master(Some(11), 0);
    m.apply_damage(
        m.hp,
        Some(11),
        &AttackInfo::default(),
        MovementDirection::Left,
        0,
        0,
    )?;
    for _ in 0..2 {
        b.resolve_monster_summons(pvf, &room.collision, &mut p, &mut effects, 0)?;
        let m = &mut b.monsters[0];
        m.objects.collect_outputs();
        let mut pooled = m
            .objects
            .instances
            .iter()
            .filter(|o| o.definition.is_pooled());
        let o = pooled.next().context("天堂炮缺少末动作")?;
        assert!(pooled.next().is_none());
        assert_eq!(o.object_layers().len(), 2);
        assert!(o.attack.is_none());
        assert_eq!(
            m.objects
                .outputs
                .iter()
                .filter(|c| matches!(&c.3, Command::Sound(tag) if tag=="BOMB_05"))
                .count(),
            1
        );
        assert_eq!(
            m.objects
                .outputs
                .iter()
                .filter(|c| matches!(c.3, Command::Shake([1, 200])))
                .count(),
            1
        );
        p.particles
            .advance_monster_particles(pvf, &mut m.objects, &mut m.object_particles, 0)?;
        p.particles.advance_instances(&mut p.objects, 0)?;
    }
    let debris = p.particles.particles.iter().filter(|g| matches!(&g.visual, Visual::Animation(path,_) if path.contains("/cannon/animation/debris"))).count();
    assert!(debris > 0 && debris <= 10, "炮台碎片数量 {debris}");
    Ok(())
}
