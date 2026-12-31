use super::*;
use crate::character::equipment_effects::{AuraActor, AuraChanges};
use crate::character::{
    input::LogicalKey,
    state::{CharacterState, JumpPhase},
};
use crate::input::BindingInputContext;

/// 先用真实起跳和普通跳攻产生追加资格。预览不得修改槽、消耗或跳攻次数。
#[test]
fn air_follow_priority() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    for both in [true, false] {
        let mut p = PlayerCharacter::load_job(&a, 0, [300., 230., 0.], 0, 0, 60, 1)?;
        p.install_skills(
            &a,
            if both {
                &[[17, 1], [16, 1]][..]
            } else {
                &[[17, 1]][..]
            },
        )?;
        p.runtime.network_identity = Some([0x111, 23]);
        let mut devices = BindingInputContext::default();
        let (mut attacked, mut found) = (false, false);
        for now in (10..=2000).step_by(10) {
            let b = &mut p.skill_environment.bindings;
            let air = p.runtime.action.state == CharacterState::Jump
                && p.runtime.action.jump_phase == JumpPhase::Airborne;
            let attack = air && !attacked;
            devices
                .primary
                .set_key(b.keys[&(LogicalKey::Jump as i32)].key, now == 10);
            devices
                .primary
                .set_key(b.keys[&(LogicalKey::Attack as i32)].key, attack);
            let keys = b.sample(&mut devices, &mut p.runtime, true);
            p.update(now, &keys, None)?;
            p.apply_local_notifications()?;
            attacked |= attack;
            if p.runtime.action.state == CharacterState::Jump
                && p.runtime.action.jump_phase == JumpPhase::Airborne
                && p.runtime.skills.skills[&17].IsCommandEnable()
            {
                let before = (
                    p.runtime.skill_input.entries.clone(),
                    p.usage.mp.value,
                    p.runtime.action.jump_attack_count,
                );
                for ext in [false, true] {
                    let chosen = p.context_skills(ext).airborne;
                    println!("P7 air {both} {now} {ext} {chosen:?} {}", before.2);
                    assert_eq!(chosen, Some(if both { 16 } else { 17 }));
                }
                assert_eq!(
                    before,
                    (
                        p.runtime.skill_input.entries.clone(),
                        p.usage.mp.value,
                        p.runtime.action.jump_attack_count
                    )
                );
                found = true;
                break;
            }
        }
        assert!(found && attacked);
    }
    Ok(())
}

/// 同一角色先建立范围，再移动、排除、重入和卸技能。用同号上挑取消确认非召唤师不扫描。
#[test]
fn aura_receivers_and_cleanup() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    for (job, grow, id) in [(0, 1, 48), (0, 2, 89), (3, 2, 48), (4, 1, 86)] {
        let mut p = PlayerCharacter::load_job(
            &a,
            job,
            [300., 230., 0.],
            if job == 3 { 4 } else { 0 },
            0,
            60,
            grow,
        )?;
        p.install_skills(&a, &[[id, 1]])?;
        let source = AuraActor {
            identity: [0x111, 23],
            position: [0; 3],
            team: 1,
            excluded: false,
        };
        p.runtime.network_identity = Some(source.identity);
        let active = !(job == 0 && id == 48);
        assert_eq!(p.has_auras(), active, "job={job} id={id}");
        let mut changes = AuraChanges::default();
        let mut affected = false;
        for (now, x, excluded) in [
            (0, 10, false),
            (249, 3000, false),
            (250, 3000, false),
            (500, 0, true),
            (750, 0, false),
        ] {
            let dest = AuraActor {
                identity: [if job == 3 { 0x211 } else { 0x111 }, 24],
                position: [x, 0, 0],
                team: if id == 89 { 2 } else { 1 },
                excluded,
                ..source
            };
            let actors = [source, dest];
            changes.begin(&actors);
            changes.character(source.identity, &p.runtime);
            changes.source(&p.runtime, p.skill_environment.modifier.mode);
            p.advance_skill_auras(now, source, &actors, &mut changes);
            if job == 3 {
                p.advance_summon_aura(now, source, [dest].into_iter(), &mut changes);
            }
            let mut output = vec![];
            changes.append_to(&mut output);
            let rows: Vec<_> = output
                .iter()
                .map(|(k, v)| (*k, v.kind, v.value.to_bits()))
                .collect();
            println!("P7 aura {job} {grow} {id} {now} {rows:?}");
            let applies = rows.iter().any(|v| v.0 == dest.identity);
            if now == 250 {
                assert!(!applies);
            }
            affected |= applies;
        }
        assert_eq!(affected, active, "job={job} id={id}");
        p.leave_room_objects(751)?;
        p.install_skills(&a, &[])?;
        assert!(!p.has_auras());
    }
    Ok(())
}
