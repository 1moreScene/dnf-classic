//! 量子爆弹与 FM-92 mk2榴弹的宽屏回放。对每个阶段首次出现的真实绘制位置复查局部重画。
use super::*;

/// 预警及分离层都不算命中阶段。只有切换到正确的攻击 ANI 且攻击框有效时才取关键帧。
pub(super) fn focus(skill: i32, p: &PlayerCharacter) -> bool {
    p.objects.instances.iter().any(|o| {
        o.attack_enabled
            && !o.attack_boxes().is_empty()
            && match (skill, o.definition.index) {
                (45, 22206) => o.animation_path().ends_with("/cloud_dodge.ani"),
                (75, 22261) => o.animation_path().ends_with("/atexpdodge.ani"),
                _ => false,
            }
    })
}

/// 择取首次可见的阶段，各实例共用正式的对象层和图形粒子，不在回放中补放攻击或附层。
pub(super) fn capture(skill: i32, p: &PlayerCharacter, seen: &mut [bool; 4]) -> Option<[i32; 3]> {
    let mut selected = None;
    for o in &p.objects.instances {
        let phase = match (skill, o.definition.index) {
            (45, 48012) => 0,
            (45, 22206) if o.animation_path().ends_with("/cloud_dodge.ani") => 3,
            (45, 22206)
                if o.attached
                    .iter()
                    .any(|a| a.path.ends_with("/middle_exp.ani")) =>
            {
                2
            }
            (45, 22206) => 1,
            (75, 22240 | 22260) if o.received_state == Some(3) => 1,
            (75, 22240 | 22260) => 0,
            (75, 22241 | 22261) if o.received_state == Some(3) => 3,
            (75, 22241 | 22261) => 2,
            _ => continue,
        };
        if !seen[phase] {
            seen[phase] = true;
            selected = Some(o.position());
        }
    }
    selected
}

/// 角色施放期间只能生成一个预警和一枚量子爆弹，或一枚母弹与静态列规定的子弹。
pub(super) fn check(skill: i32, p: &mut PlayerCharacter, census: &Census, seen: [bool; 4]) {
    let (parent, child, n) = match skill {
        45 => (48012, 22206, 1),
        75 => (
            if p.skill_environment.job == 5 {
                22260
            } else {
                22240
            },
            if p.skill_environment.job == 5 {
                22261
            } else {
                22241
            },
            p.runtime.skills.skills[&skill].static_data(4, Some(&mut p.skill_environment.modifier))
                as usize,
        ),
        _ => return,
    };
    assert_eq!(seen, [true; 4], "skill={skill} {:?}", census.ids);
    assert_eq!(census.ids[&parent].len(), 1);
    assert_eq!(census.ids[&child].len(), n);
}

/// 854×480，真实手炮双向起手、控点、下落、中间爆炸、大爆炸和退场。
#[test]
fn at_launcher_render_45() -> Result<()> {
    replay_profile(5, &[(45, false)], None, true)
}

/// 854×480，分别保留发射、分离、交错飞行、触地攻击和退场。
#[test]
fn at_launcher_render_75() -> Result<()> {
    replay_profile(5, &[(75, false)], None, true)
}

/// 用站立角色的真实受击框对齐每个物件本帧的攻击框，验证 13h 只发一次并保留弹体与爆炸的两次命中。
#[test]
fn at_launcher_bomb_contacts() -> Result<()> {
    use crate::actor_hit::{HitTiming, attempt_player_hit};
    use dnf_game::collision::CollisionBox;
    use dnf_protocol::peer::HitPacket;
    let a = dnf_pvf::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for skill in [45, 75] {
        let mut source = PlayerCharacter::load_job(&a, 5, [300., 300., 0.], 3, 0, 60, 2)?;
        let mut target = PlayerCharacter::load_job(&a, 0, [300., 300., 0.], 1, 0, 60, 2)?;
        source.runtime.network_identity = Some([0x111, 11]);
        target.runtime.network_identity = Some([0x111, 22]);
        source.objects.install_scene([0x111, 11], false, [].into());
        source.install_skills(&a, &[[skill, 1]])?;
        source.runtime.skill_input.entries[0] = Some(i32::from(skill));
        source
            .skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 169,
                id: 3037,
                additional: 10,
                ..Default::default()
            });
        target.update(0, &Default::default(), None)?;
        source.update(0, &Default::default(), None)?;
        let damage = target
            .runtime
            .resources
            .motions
            .current_frame()
            .and_then(|f| f.damage_boxes.first())
            .copied()
            .context("no damage box")?;
        let target_box = CollisionBox::from_bounds(damage).in_world(
            [0; 3],
            target.runtime.resources.facing == MovementDirection::Right,
        );
        let mut input = BindingInputContext::default();
        let mut hits = BTreeSet::new();
        let mut last_stuck = -1;
        let mut clock: fn() -> u32 = || 0;
        for now in (1..=4101).step_by(10) {
            input
                .primary
                .set_key(source.skill_environment.bindings.shortcuts[0], now == 1);
            let held =
                source
                    .skill_environment
                    .bindings
                    .sample(&mut input, &mut source.runtime, true);
            source.update(now, &held, None)?;
            source.apply_local_notifications()?;
            source.objects.publish_creations(1, &mut vec![])?;
            let mut objects = std::mem::take(&mut source.objects.instances);
            for o in &mut objects {
                if o.dead || !o.attack_enabled || !matches!(o.definition.index, 22206 | 22261) {
                    continue;
                }
                let Some(bounds) = o.attack_boxes().first().copied() else {
                    continue;
                };
                let phase = (o.local_identity(), o.animation_path().to_owned());
                if hits.contains(&phase) {
                    continue;
                }
                let atk = CollisionBox::from_bounds(bounds).in_world(o.position(), o.motion.right);
                for (i, axis) in target.runtime.physics.axes.iter_mut().enumerate() {
                    axis.position = atk.origin[i] + atk.size[i] * 0.5
                        - target_box.origin[i]
                        - target_box.size[i] * 0.5;
                }
                target.runtime.controlling = false;
                for (controlled, expected) in [(false, false), (true, true), (true, false)] {
                    source.runtime.controlling = controlled;
                    let hit = attempt_player_hit(
                        &mut source,
                        &mut target,
                        Some(o),
                        None,
                        [1, 2],
                        HitTiming {
                            last_hit: None,
                            last_stuck: &mut last_stuck,
                            clock: &mut clock,
                        },
                    )?;
                    assert_eq!(hit.is_some(), expected, "{phase:?} at {now}");
                    if let Some(hit) = hit {
                        let packet = HitPacket::decode_body(&hit.encode_body())?;
                        assert_eq!(packet.attacker, o.local_identity());
                        assert_eq!(packet.target, [0x111, 22]);
                    }
                }
                hits.insert(phase);
            }
            source.objects.instances = objects;
        }
        let n = if skill == 45 {
            2
        } else {
            source.runtime.skills.skills[&75].static_data(4, None) as usize
        };
        assert_eq!(hits.len(), n, "{hits:?}");
    }
    Ok(())
}
