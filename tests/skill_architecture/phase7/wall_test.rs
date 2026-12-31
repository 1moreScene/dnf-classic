use super::*;
use dnf_protocol::peer::PassiveObjectHeader;

/// 冰墙碎片先于主体抵达、错误席位与重复到达都不能登记，主体取得身份后才允许交付。
#[test]
fn parent_required() -> Result<()> {
    let a = archive()?;
    for weapon in [1, 2] {
        let mut p = cast(&a, 56, weapon, false, 0)?;
        let mut q = cast(&a, 56, weapon, true, 0)?;
        let mut wire = vec![];
        for now in (0..=800).step_by(20) {
            if now != 0 {
                p.update(now, &Default::default(), None)?;
            }
            if p.objects.pending_creations() {
                p.objects.publish_creations(1, &mut wire)?;
            }
            if wire
                .iter()
                .filter(|m| m.opcode == CREATE_PASSIVE_OBJECT)
                .count()
                == 6
            {
                break;
            }
        }
        wire.retain(|m| m.opcode == CREATE_PASSIVE_OBJECT);
        assert_eq!(wire.len(), 6);
        let parent = PassiveObjectHeader::decode(&wire[0].body)?;
        assert_eq!(parent.index, 23021);
        assert!(!q.receive_mage_stationary_body(&wire[1].body, 1, 0)?);
        assert!(q.objects.instances.is_empty());
        for (i, m) in wire.iter().enumerate() {
            let h = PassiveObjectHeader::decode(&m.body)?;
            if i != 0 {
                assert_eq!(h.index, 23022);
                assert_eq!(h.owner, Some(parent.identity));
            }
            assert!(!q.receive_mage_stationary_body(&m.body, 0, 100)?);
            assert!(q.receive_mage_stationary_body(&m.body, 1, 100)?);
            assert!(!q.receive_mage_stationary_body(&m.body, 1, 100)?);
            println!("P7 wall {weapon} {i} {:?}", m.body);
        }
        assert!(!q.objects.pending_creations());
        p.objects.publish_creations(1, &mut wire)?;
        assert_eq!(wire.len(), 6);
        q.leave_room_objects(200)?;
        assert!(!q.receive_mage_stationary_body(&wire[1].body, 1, 210)?);
    }
    Ok(())
}
