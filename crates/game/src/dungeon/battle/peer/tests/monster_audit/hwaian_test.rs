//! 霍伊恩的三种火球都使用 [hit info] [burn]。只推进受体来区分持续扣血与后续招式。
use super::*;

/// 从 MOB 的 ACT 第四帧发射。4C1CB4 不立即扣血，5AEF26 在火球注销后继续交付本次伤害。
#[test]
fn monster_hwaian_burn() -> Result<()> {
    let (pvf, maps) = super::super::antberr_archive();
    for id in [56418, 61007] {
        let (room, info, data, pos) = isolated_template(pvf, maps, [1, 10, 0, id, 60, 0])?;
        for slot in 2..=4 {
            for contact in [false, true] {
                let mut battle = Battle::load(pvf, maps, &room, false, 0)?;
                battle
                    .monsters
                    .push(Monster::spawn(data.clone(), info.clone(), pos, true, 0)?);
                battle.install_control(11, None, 0);
                let m = &mut battle.monsters[0];
                m.right = true;
                m.control.target = Some(crate::action::Key::Character([0x111, 11]));
                m.switch(State::Attack(data.attack_slot(slot).unwrap()), 0)?;
                let mut player = actor(pvf, 11, [pos[0] + 30, pos[1], 0])?;
                player.runtime.attributes.set_base("[hp max]", 100_000)?;
                player.runtime.assign_hp(100_000, true);
                player
                    .runtime
                    .attributes
                    .set_base("[stuck resistance]", -100_000)?;
                player.runtime.attack_enabled = false;
                player.runtime.damage.random.borrow_mut().seed = 37;
                player.runtime.hit_enabled = false;
                let mut seen = false;
                let mut hit_at = None;
                let mut removed = false;
                for now in (0..=9000).step_by(10) {
                    // 角色先推进待机动作和受击框。首次命中后暂缓受体时钟，单独观察火球回收。
                    if hit_at.is_none() {
                        player.update(now, &Default::default(), Some(&room.collision))?;
                    }
                    let m = &mut battle.monsters[0];
                    m.state_changed = false;
                    m.next_attack = i32::MAX;
                    m.next_think = i32::MAX;
                    if let Some(o) = m
                        .objects
                        .instances
                        .iter()
                        .find(|o| o.definition.index == 8869)
                    {
                        if !seen {
                            assert_eq!(o.attack.as_ref().unwrap().delayed_hit_hp(), Some(true));
                            seen = true;
                        }
                        if contact && !o.dead {
                            player.runtime.hit_enabled = true;
                            let [x, y, _] = crate::collision::CollisionBox::from_bounds(
                                o.attack_box_slice()[0],
                            )
                            .in_world(o.position(), o.motion.right)
                            .center();
                            player.runtime.physics.axes[0].position = x as f32;
                            player.runtime.physics.axes[1].position = y as f32;
                        }
                    } else if seen {
                        removed = true;
                        break;
                    }
                    player.runtime.resources.now_ms = now;
                    battle.update(&mut player, &room.collision, now, &[])?;
                    if hit_at.is_none() && !player.runtime.damage.delayed.is_empty() {
                        assert_eq!(player.runtime.hp.value, 100_000);
                        assert_eq!(player.runtime.damage.delayed.len(), 1);
                        assert!(player.runtime.damage.delayed[0].hp);
                        hit_at = Some(now);
                    }
                }
                assert!(removed, "{id} 槽 {slot} 接触 {contact}");
                assert_eq!(hit_at.is_some(), contact, "{id} 槽 {slot}");
                if let Some(hit) = hit_at {
                    // 不再推进怪物。第一段在异常灼烧的周期前，第二段交付到原 1000 毫秒。
                    player.update(hit + 500, &Default::default(), Some(&room.collision))?;
                    let middle = player.runtime.hp.value;
                    assert!(middle < 100_000 && !player.runtime.damage.delayed.is_empty());
                    player.update(hit + 1000, &Default::default(), Some(&room.collision))?;
                    assert!(
                        player.runtime.hp.value < middle
                            && player.runtime.damage.delayed.is_empty()
                    );
                }
            }
        }
    }
    Ok(())
}
