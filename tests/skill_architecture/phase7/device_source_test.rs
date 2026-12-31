use super::*;
use dnf_protocol::peer::{SkillEffectPacket, SkillTargetPacket};

/// 用本地控制实例接收另一端才允许的通知，识别后必须明确拒绝。比较两种身份的筛选面。
#[test]
fn width_and_recipient() -> Result<()> {
    let a = archive()?;
    for (skill, templates) in [
        (103, &[23047u32][..]),
        (104, &[23052][..]),
        (105, &[23054][..]),
        (106, &[23056][..]),
        (109, &[23062, 23063, 23065, 23067][..]),
    ] {
        let mut p = actor(&a, 4, skill, true)?;
        enter(&mut p, skill, if skill == 109 { 0 } else { 1 })?;
        let mut seen = BTreeSet::new();
        for now in (10..=19000).step_by(20) {
            p.update(now, &Default::default(), None)?;
            p.apply_local_notifications()?;
            let mut out = vec![];
            p.objects.publish_creations(1, &mut out)?;
            let instances: Vec<_> = p
                .objects
                .instances
                .iter()
                .filter_map(|o| {
                    let index = o.definition.index;
                    if o.dead || !templates.contains(&index) {
                        return None;
                    }
                    Some((index, o.network_identity()?))
                })
                .collect();
            for (index, identity) in instances {
                if !seen.insert(index) {
                    continue;
                }
                let list = SkillTargetPacket {
                    identity,
                    skill: 0,
                    targets: vec![[0x112, 7]],
                };
                let bytes = list.byte_count_message()?.body;
                let words = list.message()?.body;
                let empty = SkillEffectPacket {
                    identity,
                    skill: 0,
                    data: [],
                }
                .message()
                .body;
                let rate = SkillEffectPacket {
                    identity,
                    skill: 0,
                    data: [50],
                }
                .message()
                .body;
                let speed = SkillEffectPacket {
                    identity,
                    skill: 106,
                    data: [0],
                }
                .message()
                .body;
                let malformed = SkillEffectPacket {
                    identity,
                    skill: 1,
                    data: [2, 0],
                }
                .message()
                .body;
                let mut stale = bytes.clone();
                stale[2] ^= 0x80;
                for apc in [false, true] {
                    let registered = apc && !matches!(index, 23052 | 23067);
                    let selected = [
                        registered || index == 23047,
                        registered || matches!(index, 23063 | 23065),
                        registered || index == 23054,
                        registered || index == 23062,
                        registered || index == 23056,
                        false,
                        false,
                    ];
                    for (i, body) in [&empty, &rate, &bytes, &words, &speed, &malformed, &stale]
                        .iter()
                        .enumerate()
                    {
                        let effect = dnf_protocol::peer::ReadSkillEffect::read_skill_effect(body)?;
                        let result = p.receive_object_effect(effect, 1, now, apc)?;
                        assert_eq!(result, selected[i].then_some(false), "{index} {i} {apc}");
                        println!("P7 claim {index} {apc} {i} {result:?}");
                    }
                }
            }
            if seen.len() == templates.len() {
                break;
            }
        }
        assert_eq!(seen, templates.iter().copied().collect(), "{skill}");
    }
    Ok(())
}
