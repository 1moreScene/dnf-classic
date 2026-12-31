//! 同一场景内三个不同职业受体的范围投影、下栏与武器附加。
use super::*;
use crate::{attack::AttackInfo, character::equipment_effects::AuraActor};

/// 使用原图和三个独立角色，检查同队受体、不同队受体、离开与换房。
#[test]
fn exorcist_field_party_aura() -> Result<()> {
    let (pvf, _, mut battle, _) = fixture()?;
    let position = [500, 300, 0];
    let mut caster = PlayerCharacter::load_job(&pvf, 4, position.map(|v| v as f32), 0, 0, 60, 3)?;
    let mut friend = actor(&pvf, 22, position)?;
    let mut enemy = actor(&pvf, 33, position)?;
    caster.runtime.network_identity = Some([0x111, 11]);
    caster.runtime.controlling = true;
    caster.install_skills(&pvf, &[[39, 1], [69, 1], [70, 1]])?;
    caster.objects.install_scene([0x111, 11], false, [].into());
    for id in [39, 69, 70] {
        caster.priest_actions.exorcist.as_mut().unwrap().fields.cast(
            &mut caster.runtime,
            &mut caster.skill_environment,
            &mut caster.objects,
            id,
        )?;
    }
    let mut actors = [11, 22, 33].map(|id| AuraActor {
        identity: [0x111, id],
        position,
        team: u16::from(id == 33),
        excluded: false,
    });
    for time in (0..=1600).step_by(20) {
        caster.objects.advance(time, position, true)?;
        let rows = battle.object_aura_changes(
            time,
            &actors,
            [&mut caster, &mut friend, &mut enemy].into_iter(),
        );
        if time != 1600 {
            continue;
        }
        for point in actors {
            let mut display = battle
                .aura_status_changes(Some(point.identity), time)
                .map(|(row, _)| row.kind)
                .collect::<Vec<_>>();
            let mut changes = rows
                .iter()
                .filter_map(|(id, row)| (*id == point.identity).then_some(row.kind))
                .collect::<Vec<_>>();
            changes.sort();
            display.sort();
            assert_eq!(display, changes);
            assert_eq!(
                changes,
                if point.team == 0 {
                    [8, 11, 29]
                } else {
                    [8, 11, 33]
                }
            );
        }
    }
    for p in [&caster, &friend, &enemy] {
        let ally = p.runtime.network_identity != Some([0x111, 33]);
        assert_eq!(p.runtime.has_baekho(), ally);
        for applies in [false, true] {
            let mut atk = AttackInfo {
                weapon_damage_apply: applies,
                ..Default::default()
            };
            for e in &p.runtime.resources.enchantments {
                e.install(&mut atk, 1600);
            }
            assert_eq!(atk.elemental_properties.contains(&3), ally && applies);
        }
    }
    actors[1].position[0] += 1200;
    let changes = battle.object_aura_changes(
        2000,
        &actors,
        [&mut caster, &mut friend, &mut enemy].into_iter(),
    );
    assert!(!changes.iter().any(|(id, _)| *id == actors[1].identity));
    assert!(!friend.runtime.has_baekho() && caster.runtime.has_baekho());
    caster.objects.reset_for_room();
    assert!(
        battle
            .object_aura_changes(
                2010,
                &actors,
                [&mut caster, &mut friend, &mut enemy].into_iter()
            )
            .is_empty()
    );
    assert!(!caster.runtime.has_baekho());
    Ok(())
}

/// 洛兰实际怪物使用脚本受击资格和地图。只有怪物控制席写状态九，回收玄武后解除并清掉减防。
#[test]
fn exorcist_field_hyunmoo_monster() -> Result<()> {
    use crate::action::{Candidate, Key, Kind};
    let (a, room, mut b, party) = fixture()?;
    b.install_control(11, Some(party), 0);
    let owner = [0x111, 22];
    let mut p = PlayerCharacter::load_job(&a, 4, [320., 100., 0.], 0, 0, 60, 3)?;
    p.runtime.network_identity = Some(owner);
    p.runtime.controlling = true;
    p.runtime.resources.facing = MovementDirection::Right;
    p.install_skills(&a, &[[69, 1]])?;
    p.objects.install_scene(owner, false, [].into());
    p.priest_actions.exorcist.as_mut().unwrap().fields.cast(
        &mut p.runtime,
        &mut p.skill_environment,
        &mut p.objects,
        69,
    )?;
    let m = &mut b.monsters[0];
    m.set_master(Some(11), 0);
    m.position = p.objects.instances[0].position().map(|v| v as f32);
    m.animation.advance(0)?;
    let id = m.identity();
    let monster = m.object_candidate().context("missing goblin")?;
    let actor = Candidate {
        key: Key::Character(owner),
        network: Some(owner),
        kind: Kind::Character(4),
        team: Some(0),
        position: p.runtime.position(),
        level: 60,
        ..monster
    };
    p.objects
        .install_scene(owner, false, [actor, monster].into());
    let mut now = 0;
    while now < 3500 {
        b.install_hyunmoo_targets(&mut [&mut p], &room.collision);
        p.objects.advance(now, p.runtime.position(), true)?;
        if p.objects.instances[0].received_state == Some(4) {
            break;
        }
        now += 20;
    }
    let o = &mut p.objects.instances[0];
    assert_eq!(o.received_state, Some(4));
    o.record_monster_hit(id);
    o.hit_result(now, false)?;
    b.install_hyunmoo_targets(&mut [&mut p], &room.collision);
    let binding = p.body_hold(id);
    let pose = binding.flatten().context("missing monster position")?;
    let m = &mut b.monsters[0];
    m.sync_wave_hold(binding, &room.collision, now, false)?;
    m.sync_hold(now, false)?;
    assert_ne!(m.state, State::Held);
    m.sync_wave_hold(binding, &room.collision, now, true)?;
    m.sync_hold(now, true)?;
    assert_eq!(m.state, State::Held);
    assert_eq!(m.position(), pose.position);
    let actors = [
        AuraActor {
            identity: owner,
            position: p.runtime.position(),
            team: 0,
            excluded: false,
        },
        AuraActor {
            identity: id,
            position: m.position(),
            team: m.team(),
            excluded: false,
        },
    ];
    let changes = b.object_aura_changes(now, &actors, std::iter::once(&mut p));
    assert_eq!(
        changes
            .iter()
            .filter(|(i, c)| *i == id && matches!(c.kind, 5 | 32) && c.value < 0.)
            .count(),
        2
    );
    p.objects.reset_for_room();
    let m = &mut b.monsters[0];
    m.sync_wave_hold(p.body_hold(id), &room.collision, now + 20, true)?;
    m.sync_hold(now + 20, true)?;
    assert_eq!(m.state, State::Waiting);
    assert_eq!(m.position(), pose.position);
    assert!(
        b.object_aura_changes(now + 20, &actors, std::iter::once(&mut p))
            .is_empty()
    );
    Ok(())
}
