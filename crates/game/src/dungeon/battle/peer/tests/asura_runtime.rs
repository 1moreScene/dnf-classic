//! 目标控制者对杀意波动结算连续 HP 变化，另一个席位只保留计时和粒子。
use super::*;
use crate::character::equipment_effects::AuraActor;

/// 实际怪物、角色和属性投影经房间扫描与恢复队列，不直接模拟扣血。
#[test]
fn damage_aura_owner() -> Result<()> {
    let (pvf, room, mut host, group) = fixture()?;
    let mut guest = Battle::load(&pvf, &MapCatalog::load(&pvf)?, &room, false, 0)?;
    host.install_control(11, Some(group), 0);
    guest.install_control(22, Some(group), 0);
    for (battle, controller) in [(&mut host, true), (&mut guest, false)] {
        let identity = [0x111, 22];
        let mut p = PlayerCharacter::load_job(&pvf, 0, [180., 60., 0.], 1, 0, 60, 4)?;
        p.runtime.network_identity = Some(identity);
        p.install_skills(&pvf, &[[52, 1]])?;
        p.receive_state(&crate::character::StateRequest {
            state: crate::character::state::CharacterState::Buff,
            arguments: vec![52],
            priority: 1,
            sent: true,
        })?;
        for now in (10..=1000).step_by(10) {
            p.update(now, &Default::default(), None)?;
            p.apply_local_notifications()?;
        }
        assert!(p.has_damage_aura());
        p.runtime.controlling = !controller;
        let m = &mut battle.monsters[0];
        m.position = [210., 60., 0.];
        m.set_master(Some(11), 0);
        m.animation.advance(0)?;
        let initial = m.hp;
        let height = m.hit_height();
        let half_width = m.idle_half_width().context("missing goblin frame")?;
        assert!(height > 0 && half_width > 0);
        p.particles.set_effect_rate(2);
        for now in [1000, 1250, 1500] {
            let mut actors = vec![AuraActor {
                identity,
                team: 0,
                position: p.runtime.position(),
                excluded: false,
            }];
            battle.append_aura_actors(&mut actors);
            let changes = battle.object_aura_changes(now, &actors, std::iter::once(&mut p));
            assert_eq!(
                changes
                    .iter()
                    .filter(|(id, c)| *id == identity && matches!(c.kind, 15 | 16))
                    .count(),
                2
            );
            battle.advance_damage_auras(now, &actors, std::iter::once(&mut p))?;
            let m = &mut battle.monsters[0];
            if now > 1000 && m.hp > 0 {
                assert!(m.sync.delayed.iter().any(|(_, owner)| *owner == Some(22)));
            }
            m.advance_resources(now, controller)?;
        }
        let m = &mut battle.monsters[0];
        assert_eq!(m.hp < initial, controller);
        // 5AF5C6..5AF650 两端都发射目标粒子，PTL 中间轴保持原值。
        assert!(p.particles.particles.iter().any(|q| {
            q.document.area == [2 * half_width, 10, height]
        }));
        if m.hp == 0 {
            assert_eq!(m.killer, Some(22));
        }
        assert!(m.sync.delayed.is_empty());
    }
    Ok(())
}
