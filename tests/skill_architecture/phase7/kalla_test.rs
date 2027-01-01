use super::*;
use dnf_protocol::peer::SetStatePacket;

/// 在发射帧排入相同主人、其他主人及非法退出参数，实际 15h 只允许超前一次。
#[test]
fn shadows_before_exit() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let map = CNRDMap {
        original_gate_cells: Default::default(),
        tiles: vec![vec![[0; 14]; 80]; 30],
        extended_tiles: vec![],
        virtual_movable_area: vec![],
        passive_objects: vec![],
    };
    for (airborne, object_id, exit, args, expected) in [
        (false, 22, Action::Standing, vec![], true),
        (false, 23, Action::Standing, vec![], false),
        (false, 22, Action::Standing, vec![1], false),
        (false, 22, Action::Jump, vec![1, 0, 0], false),
        (true, 22, Action::Jump, vec![1, 0, 0], true),
        (true, 22, Action::Jump, vec![2, 0, 0], true),
        (true, 22, Action::Jump, vec![2, 0, 1], false),
        (true, 22, Action::Jump, vec![0, 0, 0], false),
        (true, 23, Action::Jump, vec![1, 0, 0], false),
        (true, 22, Action::Standing, vec![], false),
    ] {
        let mut p = caster(&a, true)?;
        let mut dev = BindingInputContext::default();
        let mut created = false;
        for now in (10..=5000).step_by(10) {
            let jumping = p.runtime.action.state == Action::Jump
                && p.runtime.action.jump_phase == JumpPhase::Airborne;
            let b = &mut p.skill_environment.bindings;
            dev.primary.set_key(b.shortcuts[0], now == 10);
            dev.primary.set_key(
                b.keys[&(LogicalKey::Jump as i32)].key,
                airborne && now == 1900,
            );
            dev.primary.set_key(
                b.keys[&(LogicalKey::Attack as i32)].key,
                if airborne { jumping } else { now >= 1900 },
            );
            let held = b.sample(&mut dev, &mut p.runtime, true);
            p.update(now, &held, Some(&map))?;
            p.apply_notifications(None)?;
            p.skill_environment.inventory.take_request();
            if !p.objects.pending_creations() {
                continue;
            }
            let previous = SetStatePacket {
                network_id: 0x111,
                object_id,
                state: exit.native_code().try_into()?,
                arguments: args.clone(),
            };
            let mut out = vec![ObjectMessage::State(previous).message()?];
            p.objects.publish_creations(1, &mut out)?;
            let Some(pos) = out.iter().position(|m| m.opcode == CREATE_PASSIVE_OBJECT) else {
                continue;
            };
            let h = PassiveObjectHeader::decode(&out[pos].body)?;
            if !matches!(h.index, 20045 | 20046) {
                continue;
            }
            assert_eq!(h.index, if airborne { 20046 } else { 20045 });
            assert_eq!(pos == 0, expected);
            p.objects.publish_creations(1, &mut out)?;
            assert_eq!(out.len(), 2);
            println!(
                "P7 shadow {now} {} {object_id} {exit:?} {args:?} {pos}",
                h.index
            );
            created = true;
            break;
        }
        assert!(created, "{airborne:?} {args:?}");
    }
    Ok(())
}
