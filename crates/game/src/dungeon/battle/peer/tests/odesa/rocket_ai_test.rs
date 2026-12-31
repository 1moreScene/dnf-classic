//! 火箭侠的实战选招。受击后由攻击树决定起手，ACT 负责后续移动、射击和转移。
use super::*;

/// 以一次战斗扣血进入相应阶段，保持角色相对横距，观察首个攻击及其全部连续动作。
#[test]
fn odesa_rocket_ai() -> Result<()> {
    for (damage_percent, distance, expected, bullet, count) in [
        (40, 180, &[13usize, 1, 15, 2, 16, 3, 14, 0][..], 8170, 8),
        (40, 310, &[11][..], 8171, 8),
        (70, 300, &[10][..], 8169, 1),
    ] {
        let (pvf, room, mut battle) = super::super::fortress_ai::room(60, 11123, &[3], 0)?;
        battle.install_control(11, None, 0);
        let m = &mut battle.monsters[0];
        assert_eq!(m.info.monster_index, 61708);
        let [x, y, _] = m.position();
        let mut player = actor(pvf, 11, [x - distance, y, 0])?;
        player.runtime.hit_enabled = false;
        player.runtime.damage.random.borrow_mut().seed = 17;
        let mut states = Vec::new();
        let mut shots = std::collections::BTreeSet::new();
        let mut scene = crate::particle_scene::ParticleScene::default();
        for now in (0..=20000).step_by(20) {
            let m = &mut battle.monsters[0];
            if now == 20 {
                m.apply_damage(
                    m.max_hp() * damage_percent / 100,
                    Some(11),
                    &AttackInfo::default(),
                    MovementDirection::Right,
                    0,
                    now,
                )?;
            }
            let [x, y, _] = m.position();
            let pos =
                super::super::fortress_ai::place_player(&room, &mut player, [x - distance, y])?;
            player.runtime.resources.now_ms = now;
            let candidate = super::super::candidate_test::character(11, 0, pos);
            player
                .objects
                .install_scene([0x111, 11], false, Arc::from([candidate]));
            battle.update(&mut player, &room.collision, now, &[])?;
            battle.resolve_monster_summons(pvf, &room.collision, &mut player, &mut scene, now)?;
            let m = &battle.monsters[0];
            for o in &m.objects.instances {
                if o.definition.index == bullet {
                    shots.insert(o.id);
                }
            }
            if let State::Attack(slot) = m.state {
                let index = m.data.skills[slot].index;
                if states.last() != Some(&index) {
                    states.push(index);
                }
            } else if !states.is_empty() {
                break;
            }
            battle.finish_solo_frame()?;
        }
        eprintln!(
            "61708 扣血 {damage_percent}% 距离 {distance} 选招 {states:?} 物件 {bullet} × {}",
            shots.len()
        );
        assert_eq!(states, expected, "扣血 {damage_percent}% 距离 {distance}");
        assert_eq!(shots.len(), count, "物件 {bullet}");
    }
    Ok(())
}
