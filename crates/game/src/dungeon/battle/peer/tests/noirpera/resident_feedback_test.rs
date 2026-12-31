//! 七间常驻房间的真实怪物判交与角色反馈，不用手调命中回调替代生产入口。
use super::*;

/// 原民兵 ANI 实际命中普通/霸体角色，成功与 STUCK 均必须走反馈、原防御清理及效果回收。
#[test]
fn noirpera_resident_monster_hit_feedback() -> Result<()> {
    use crate::character::action_effects::{ARMOR_DAMAGE, ArmorResources};
    use crate::passive_object::EffectClip;
    for right in [false, true] {
        for stuck in [false, true] {
            for armored in [false, true] {
                let (pvf, room, mut battle, _) = placement_fixture(7101, 0, 58)?;
                battle.install_control(11, None, 0);
                let m = &mut battle.monsters[0];
                m.set_master(Some(11), 0);
                m.right = right;
                let [x, y, z] = m.position();
                let mut p = actor(&pvf, 11, [x + if right { 35 } else { -35 }, y, z])?;
                super::prepare_receiver(&mut p)?;
                p.runtime
                    .attributes
                    .set_base("[stuck resistance]", if stuck { 100_000 } else { -100_000 })?;
                // 正式 ActorView 同样使用公共原 ANI/PTL 资源；Game 测试不加载图像绘制器。
                let light = EffectClip::load(&pvf, ARMOR_DAMAGE)?;
                p.effects.body.prepare(
                    Arc::new(ArmorResources::load(&pvf, light.start(0)?.clip)?),
                    p.runtime.height,
                );
                p.runtime
                    .resources
                    .motions
                    .set_damage_type_override(armored.then_some(1), 0)?;
                m.switch(
                    State::Attack(
                        m.data
                            .attack_slot(0)
                            .context("missing original militia attack")?,
                    ),
                    0,
                )?;
                let initial = p.runtime.hp.value;
                let mut at = None;
                for now in (0..=3000).step_by(10) {
                    p.update(now, &Default::default(), Some(&room.collision))?;
                    battle.update(&mut p, &room.collision, now, &[])?;
                    p.advance_particles(&pvf)?;
                    if !battle.effects.is_empty() {
                        at = Some(now);
                        break;
                    }
                }
                let now = at.context("original militia ANI never contacted player")?;
                assert_eq!(
                    p.runtime.hp.value == initial,
                    stuck,
                    "{right} {stuck} {armored}"
                );
                assert_eq!(
                    p.effects.body.light.is_some(),
                    armored,
                    "{right} {stuck} {armored}"
                );
                assert_eq!(
                    !p.particles.particles.is_empty(),
                    armored,
                    "{right} {stuck} {armored}"
                );
                assert!(!p.runtime.defense.super_armor);
                assert!(p.runtime.resources.outputs.iter().any(|o|matches!(o,
            crate::character::runtime_resources::ActionOutput::SoundResource(tag) if !tag.is_empty())));
                p.update(now + 601, &Default::default(), Some(&room.collision))?;
                p.advance_particles(&pvf)?;
                assert!(p.effects.body.light.is_none());
                assert!(p.particles.particles.is_empty());
            }
        }
    }
    Ok(())
}

/// 同版原摆放的自然选招与禁止受击的两向回放另列。实际触碰只跟踪首招及它产生的物件。
#[test]
fn noirpera_room_contact_matrix() -> Result<()> {
    use serde_json::json;
    use std::collections::BTreeSet;
    let (pvf, _, _, _) = placement_fixture(7101, 0, 58)?;
    let maps = MapCatalog::load(&pvf)?;
    let script = dnf_pvf::town::dungeon::DungeonScript::load(&pvf, 1502)?;
    let mut difficulty = MonsterDifficulty::new(&script, 0)?;
    difficulty.dungeon_index = Some(1502);
    let mut output = Vec::new();
    let mut probes = actor(&pvf, 11, [0; 3])?;
    for (map, row) in [
        (7101, 0),
        (7102, 6),
        (7103, 0),
        (7103, 1),
        (7104, 0),
        (7104, 3),
        (7105, 0),
        (7105, 1),
        (7106, 0),
        (7106, 1),
        (7107, 0),
        (60036, 0),
    ] {
        let entry = &maps.maps[&map];
        let id = entry
            .map
            .dungeon
            .placement(row)
            .context("missing placement")?
            .index
            .try_into()?;
        let kind = if map == 7107 { 3 } else { 0 };
        let natural = super::super::monster_audit::inspect(
            &pvf,
            &maps,
            &mut probes,
            [1502, map, row.into(), id, 58, kind],
        )?;
        let (_, mut room, _, _) = placement_fixture(map, row, 58)?;
        room.monster_difficulty = difficulty.clone();
        let MapInfo::Create(info) = &mut room.start.info else {
            unreachable!()
        };
        info.monsters[0].monster_type = kind.try_into()?;
        let original = Battle::load(&pvf, &maps, &room, false, 0)?;
        let mut cases = Vec::new();
        for (i, s) in original.monsters[0].data.skills.iter().enumerate() {
            for right in [false, true] {
                let mut b = Battle::load(&pvf, &maps, &room, false, 0)?;
                b.install_control(11, None, 0);
                let m = &mut b.monsters[0];
                let [x, y, _] = m.position();
                m.right = right;
                m.control.target = Some(crate::action::Key::Character([0x111, 11]));
                m.switch(State::Attack(i), 0)?;
                let mut p = actor(&pvf, 11, [x + if right { 35 } else { -35 }, y, 0])?;
                p.runtime
                    .attributes
                    .set_base("[stuck resistance]", -100000)?;
                super::prepare_receiver(&mut p)?;
                let initial = p.runtime.hp.value;
                let mut objects = BTreeSet::new();
                let mut sounds = BTreeSet::new();
                let mut hp = None;
                let mut feedback = None;
                let mut held = false;
                let mut scene = crate::particle_scene::ParticleScene::default();
                let mut exited = None;
                let mut changed = None;
                for now in (0..=25000).step_by(20) {
                    b.monsters[0].state_changed = false;
                    p.update(now, &Default::default(), Some(&room.collision))?;
                    let c = super::super::candidate_test::character(11, 0, p.runtime.position());
                    p.objects.install_scene([0x111, 11], false, Arc::from([c]));
                    b.monsters[0].next_attack = i32::MAX;
                    b.update(&mut p, &room.collision, now, &[])
                        .with_context(|| format!("{map} {id} slot {} {right} {now}", s.index))?;
                    b.resolve_monster_summons(&pvf, &room.collision, &mut p, &mut scene, now)?;
                    p.advance_particles(&pvf)?;
                    for event in &p.runtime.resources.outputs {
                        if let crate::character::runtime_resources::ActionOutput::SoundResource(t) =
                            event
                        {
                            sounds.insert(t.clone());
                        }
                    }
                    objects.extend(
                        b.monsters[0]
                            .objects
                            .instances
                            .iter()
                            .map(|o| o.definition.index),
                    );
                    held |= b.monster_control([0x111, 11]).held;
                    if p.runtime.hp.value < initial {
                        hp.get_or_insert(now);
                    }
                    if !b.effects.is_empty() {
                        feedback.get_or_insert(now);
                    }
                    if b.monsters[0].state_changed {
                        changed.get_or_insert(now);
                    }
                    if b.monsters[0].state != State::Attack(i) {
                        exited.get_or_insert(now);
                    }
                    if exited.is_some_and(|end| now - end >= 1000) || p.runtime.hp.dead {
                        break;
                    }
                }
                cases.push(json!({"slot":s.index,"right":right,"first_hp_drop_ms":hp,"first_effect_ms":feedback,
                    "first_state_change_ms":changed,"end_hp":p.runtime.hp.value,"held":held,"objects":objects,"sounds":sounds,"exit_ms":exited}));
            }
        }
        assert_eq!(cases.len(), natural["slots"].as_array().unwrap().len() * 2);
        if map == 7101 || map == 7107 {
            let slot = if map == 7101 { 0 } else { 6 };
            let rows = cases
                .iter()
                .filter(|c| c["slot"] == slot)
                .collect::<Vec<_>>();
            assert_eq!(rows.len(), 2);
            for c in rows {
                assert!(!c["first_hp_drop_ms"].is_null(), "{c}");
            }
        }
        output.push(json!({"map":map,"monster":id,"row":row,"combat":cases,"audit":natural}));
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../artifacts/noirpera");
    std::fs::create_dir_all(&root)?;
    std::fs::write(
        root.join("room-contacts.json"),
        serde_json::to_vec_pretty(&output)?,
    )?;
    Ok(())
}

/// 队长第二招在前方 178 处生成血池，脚本按距离和高度选人，离开后限时附加自然消失。
#[test]
fn noirpera_captain_blood_pool() -> Result<()> {
    for right in [false, true] {
        let (pvf, room, mut battle, _) = placement_fixture(7102, 6, 58)?;
        battle.install_control(11, None, 0);
        let m = &mut battle.monsters[0];
        let [x, y, _] = m.position();
        m.right = right;
        let slot = m.data.attack_slot(1).context("队长原槽 1")?;
        m.switch(State::Attack(slot), 0)?;
        let center = [x + if right { 178 } else { -178 }, y, 0];
        let mut p = actor(&pvf, 11, center)?;
        super::prepare_receiver(&mut p)?;
        let mut at = None;
        let mut seen = None;
        for now in (0..=1200).step_by(10) {
            p.update(now, &Default::default(), Some(&room.collision))?;
            let c = super::super::candidate_test::character(11, 0, p.runtime.position());
            p.objects.install_scene([0x111, 11], false, Arc::from([c]));
            battle.monsters[0].next_attack = i32::MAX;
            battle.update(&mut p, &room.collision, now, &[])?;
            if let Some(o) = battle.monsters[0]
                .objects
                .instances
                .iter()
                .find(|o| o.definition.index == 8997)
            {
                seen.get_or_insert(o.position());
            }
            let changes = p
                .runtime
                .appendages
                .timed_changes()
                .map(|c| (c.kind, c.percent, c.value))
                .collect::<Vec<_>>();
            if !changes.is_empty() {
                assert_eq!(changes, [(8, true, -30.), (11, true, -50.)]);
                at = Some(now);
                break;
            }
        }
        assert_eq!(seen, Some(center), "right={right}");
        let at = at.context("血池未向范围内玩家交付属性变化")?;
        let outside = super::super::candidate_test::character(11, 0, [x, y, 0]);
        for (elapsed, count) in [(99, 2), (100, 0)] {
            p.runtime
                .advance_appendages(outside, &[], at + elapsed, &room.collision, &[])?;
            assert_eq!(p.runtime.appendages.timed_changes().count(), count);
        }
    }
    Ok(())
}
