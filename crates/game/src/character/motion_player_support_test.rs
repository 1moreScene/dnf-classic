/// 原4DBD90的较短帧数复制与AD8030越界空层，均经过公共片段和实际角色碰撞消费者。
#[test]
fn noirpera_fighter_equipment_layer_pairing() -> Result<()> {
    use crate::{animation::AnimationClip,character::{StateRequest,state::CharacterState},jobs::player::PlayerCharacter};
    use std::sync::Arc;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf = crate::test_archive()?;
    let evidence: serde_json::Value = serde_json::from_slice(&std::fs::read(
        root.join("docs/pvf-script/evidence/fighter-temporary-equipment.json"),
    )?)?;
    let mut actor = PlayerCharacter::load_job(&pvf, 1, [0.; 3], 0, 0, 60, 2)?;
    actor.install_skills(&pvf, &[[80, 20]])?;
    actor.receive_state(&StateRequest {
        state: CharacterState::JobSpecific(51),
        arguments: vec![],
        priority: 1,
        sent: false,
    })?;
    let prototype = actor
        .runtime
        .resources
        .motions
        .getCurrentAnimation()
        .unwrap()
        .1
        .clip
        .frames[0]
        .clone();
    let key = actor.runtime.resources.motions.getCurrentAnimation().unwrap().0;
    for row in evidence["paired_delays"]
        .as_array()
        .context("missing original paired delays")?
    {
        let a = row["main_count"].as_u64().unwrap() as usize;
        let b = row["layer_count"].as_u64().unwrap() as usize;
        let mut main = AnimationClip {
            frames: vec![prototype.clone(); a],
            looping: false,
        };
        let mut layer = AnimationClip {
            frames: vec![prototype.clone(); b],
            looping: false,
        };
        for (i, f) in main.frames.iter_mut().enumerate() {
            f.delay_ms = 80 + i as i32 * 10;
            f.attack_boxes.clear();
        }
        for (i, f) in layer.frames.iter_mut().enumerate() {
            f.delay_ms = 20 + i as i32;
            f.attack_boxes = vec![[99, 0, 0, 1, 1, 1]];
        }
        let mut paired = layer.clone();
        paired.copy_frame_delays_from(&main);
        assert_eq!(
            paired.frames.iter().map(|f| f.delay_ms).collect::<Vec<_>>(),
            row["delays"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_i64().unwrap() as i32)
                .collect::<Vec<_>>()
        );
        if a == 0 {
            continue;
        }
        actor.runtime.resources.motions.current_mut().unwrap().clip = Arc::new(main);
        actor
            .runtime
            .resources
            .motions
            .install_additional_bodies(key, vec![Arc::new(layer)])?;
        for frame in 0..a {
            actor.runtime.resources.motions.current_mut().unwrap().frame = Some(frame);
            assert_eq!(
                actor.runtime.resources.motions.current_attack_boxes().len(),
                usize::from(frame < b),
                "{row} frame {frame}"
            );
        }
    }
    Ok(())
}
