//! 6B3D80 在落地后按武器生成同队受体的属性，HUD 和属性结算必须同进同退。
use super::*;
use crate::character::equipment_effects::AuraActor;
use crate::passive_object::ObjectDefinition;
use std::sync::Arc;

/// 用一级五列和 24002 原物件检查启用时刻、范围边界、团队选择与收回。
#[test]
fn status_audit_priest_driver() -> Result<()> {
    let (pvf, _, mut battle, _) = fixture()?;
    let pos = [300, 300, 0];
    let mut priest = PlayerCharacter::load_job(&pvf, 4, pos.map(|p| p as f32), 0, 0, 60, 2)?;
    priest.runtime.network_identity = Some([0x111, 11]);
    priest.install_skills(&pvf, &[[13, 1]])?;
    let mut friend = actor(&pvf, 22, pos)?;
    let mut enemy = actor(&pvf, 33, pos)?;
    let mut actors = [11, 22, 33].map(|id| AuraActor {
        identity: [0x111, id],
        position: pos,
        team: u16::from(id == 33),
        excluded: false,
    });
    let def = Arc::new(ObjectDefinition::load(&pvf, 24002)?);
    for (weapon, (kind, value)) in [(15, 5.), (0, 25.), (10, 30.), (11, 30.), (33, -3.)]
        .into_iter()
        .enumerate()
    {
        let skill = &priest.runtime.skills.skills[&13];
        let raw = skill.level_data(weapon as i32, skill.level, None) as u16;
        let [lo, hi] = raw.to_le_bytes();
        let [a, b] = (skill.static_data(4, None) as u16).to_le_bytes();
        let now = weapon as i32 * 2000;
        let id = priest.objects.create_at_level(
            def.clone(),
            pos.map(|p| p as f32),
            true,
            now,
            skill.static_data(3, None),
        )?;
        let slot = priest
            .objects
            .instances
            .iter()
            .position(|o| o.id == id)
            .unwrap();
        priest.objects.instances[slot].install_driver([0, weapon as u8, lo, hi, a, b])?;
        for (delta, phase, dx, count) in [
            (0, 2, 400, 0),
            (1, 3, 400, 2),
            (250, 3, 401, 2),
            (251, 3, 401, 1),
            (501, 3, 400, 2),
            (502, 4, 400, 0),
        ] {
            let time = now + delta;
            actors[1].position[0] = pos[0] + dx;
            if delta == 1 || phase == 4 {
                priest.objects.instances[slot].receive_action_state(phase, time)?;
            }
            let changes = battle.object_aura_changes(
                time,
                &actors,
                [&mut priest, &mut friend, &mut enemy].into_iter(),
            );
            assert_eq!(changes.len(), count, "weapon={weapon}, delta={delta}");
            for (i, actor) in actors.iter().enumerate() {
                let display = battle
                    .aura_status_changes(Some(actor.identity), time)
                    .map(|(c, t)| (c.kind, c.value, c.percent, t))
                    .collect::<Vec<_>>();
                let applied = changes
                    .iter()
                    .filter(|(id, _)| *id == actor.identity)
                    .map(|(_, c)| (c.kind, c.value, c.percent, 0))
                    .collect::<Vec<_>>();
                assert_eq!(display, applied);
                assert_eq!(
                    display,
                    vec![(kind, value, false, 0); usize::from(i < count)]
                );
            }
            assert_eq!(battle.aura_status_changes(None, time).count(), 0);
        }
    }
    Ok(())
}
