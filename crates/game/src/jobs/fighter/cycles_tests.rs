//! 在实际角色私有调度所属模块内验证原周期，不放宽生产字段可见性。
use super::*;
use crate::jobs::fighter::FighterState;

/// 真实对象的周期重启、末轮反应、历史清空与控制端状态向量逐项对照原更新分支。
#[test]
fn noirpera_fighter_whirl_native_cycles() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf = Archive::open(
        root.join("dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let evidence: serde_json::Value = serde_json::from_slice(&std::fs::read(
        root.join("docs/pvf-script/evidence/fighter-whirl.json"),
    )?)?;
    let mut p = PlayerCharacter::load_job(&pvf, 1, [300., 200., 0.], 0, 0, 60, 2)?;
    for row in evidence["updates"]
        .as_array()
        .context("missing WhirlwindKick native update")?
    {
        p.runtime.controlling = true;
        p.runtime.physics.locally_controlled = true;
        p.receive_state(&StateRequest {
            state: CharacterState::Standing,
            arguments: vec![],
            priority: 0,
            sent: false,
        })?;
        p.install_skills(&pvf, &[[58, row["level"].as_u64().unwrap() as u8]])?;
        let base = p.runtime.resources.now_ms.wrapping_add(1);
        p.runtime.resources.now_ms = base;
        p.runtime.resources.attributes.attack_speed = row["speed"].as_i64().unwrap() as i32;
        p.receive_state(&StateRequest {
            state: CharacterState::for_job(FighterState::WhirlwindKick),
            arguments: vec![],
            priority: 1,
            sent: false,
        })?;
        p.runtime.controlling = row["controls"].as_bool().unwrap();
        p.runtime.queue.clear();
        for sample in row["samples"].as_array().unwrap() {
            let r = &mut p.runtime;
            r.resources.now_ms = base.wrapping_add(sample["now"].as_i64().unwrap() as i32);
            r.resources.motions.hit_history.objects.insert(99);
            p.fighter.as_mut().unwrap().advance_periodic(
                r,
                &mut p.effects,
                crate::character::actions::CommonCommandMatches {
                    attack: false, skill:false, dash: [false; 2], jump: sample["jump"].as_bool().unwrap(),
                },
                &mut p.skill_environment.modifier,
            )?;
            assert_eq!(
                r.resources.motions.hit_history.objects.is_empty(),
                sample["clears"].as_i64().unwrap() > 0,
                "{sample}"
            );
            assert_eq!(
                r.resources.motions.attack.damage_reaction,
                sample["reaction"].as_i64().unwrap() as i32,
                "{sample}"
            );
            let states = sample["states"].as_array().unwrap();
            assert_eq!(r.queue.pending.is_some(), !states.is_empty(), "{sample}");
            if let Some(state) = r.queue.pending.take() {
                assert_eq!(state.state, CharacterState::Jump);
                assert_eq!(state.arguments, [1, 0, 50]);
            }
        }
    }
    Ok(())
}
