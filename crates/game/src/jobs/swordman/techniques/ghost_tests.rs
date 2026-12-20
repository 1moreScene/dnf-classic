//! 用已觉醒角色、SKL 指令和实际快捷栏检查技能发动，所有道具都来自临时背包。
use super::*;

#[path = "blache_tests.rs"]
mod blache_tests;
#[path = "ghost/keiga_tests.rs"]
mod keiga_tests;

const SKILLS: &[[u8; 2]] = &[
    [5, 8],
    [6, 6],
    [18, 5],
    [25, 6],
    [35, 1],
    [36, 3],
    [41, 5],
    [44, 6],
    [60, 1],
    [75, 2],
    [82, 1],
    [84, 6],
    [87, 1],
    [89, 2],
];

/// 复用角色装载、装备修正和学习后快捷栏。材料使用普通背包中第七十三格。
fn soul(a: &Archive, ids: &[i32]) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 0, [500., 200., 0.], 0, 0, 60, 2)?;
    p.runtime.network_identity = Some([0x111, 22]);
    p.install_skills(a, SKILLS)?;
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 73,
            id: 3037,
            additional: 9998,
            ..Default::default()
        });
    for (slot, id) in ids.iter().enumerate() {
        let entries = &mut p.runtime.skill_input.entries;
        let i = entries
            .iter()
            .position(|e| e == &Some(*id))
            .context("missing skill")?;
        entries.swap(i, slot);
    }
    Ok(p)
}

/// 通知 19 保留面板上的鬼影步、凯贾与第十二个快捷键上的卡洛。完整学习表用于检查指令冲突。
#[test]
fn soulbringer_saved_slots() -> Result<()> {
    use LogicalKey::{Buff, Down, Right, Up};
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let info = dnf_protocol::skill::SkillInfo {
        sp: 0,
        bonus_sp: vec![],
        skills: vec![
            [0, 5, 8],
            [1, 77, 5],
            [2, 60, 1],
            [3, 44, 6],
            [4, 75, 2],
            [5, 87, 1],
            [7, 59, 1],
            [8, 20, 1],
            [48, 48, 1],
            [49, 46, 1],
            [90, 65, 1],
            [132, 29, 1],
            [133, 35, 1],
            [134, 89, 2],
            [135, 28, 1],
            [136, 6, 6],
            [138, 83, 1],
            [139, 80, 1],
            [140, 84, 6],
            [144, 18, 5],
            [145, 25, 6],
            [148, 30, 5],
            [174, 93, 1],
            [176, 170, 1],
            [177, 173, 1],
            [178, 179, 7],
            [179, 181, 2],
            [180, 182, 2],
            [181, 184, 1],
            [182, 187, 1],
            [216, 58, 5],
            [217, 41, 5],
            [218, 169, 1],
            [219, 8, 1],
            [220, 36, 3],
            [221, 82, 1],
        ],
    };
    let levels = info
        .skills
        .iter()
        .map(|&[_, id, level]| [id, level])
        .collect::<Vec<_>>();
    let map = plain();
    for (skill, key) in [(5, 0), (44, 3), (75, 4), (82, 11), (60, 2), (87, 5)] {
        let mut p = soul(&a, &[])?;
        p.install_skills(&a, &levels)?;
        p.runtime.skill_input.install_slots(&info)?;
        let mut dev = crate::input::BindingInputContext::default();
        let mut casts = vec![];
        let mut seen = false;
        let commands = matches!(skill, 60 | 87);
        for now in (10..=6500).step_by(10) {
            let b = &mut p.skill_environment.bindings;
            // 18 为上、下、增益键，84 为下、前、增益键。用首次奔跑的无敌阶段施放鬼影闪。
            for (dir, pressed) in [
                (Up, now == 10),
                (Down, now == 70 || (skill == 87 && now == 2010)),
                (
                    Right,
                    if skill == 87 {
                        now == 2070
                    } else {
                        now == 2010 || (2050..=2540).contains(&now)
                    },
                ),
                (Buff, now == 130 || (skill == 87 && now == 2130)),
            ] {
                dev.primary
                    .set_key(b.keys[&(dir as i32)].key, commands && pressed);
            }
            dev.primary.set_key(
                b.shortcuts[key],
                now == match skill {
                    60 => 2540,
                    87 => 4200,
                    _ => 10,
                },
            );
            let held = b.sample(&mut dev, &mut p.runtime, true);
            p.update(now, &held, Some(&map))?;
            if let Some(q) = p.runtime.pending_request() {
                casts.push((now, q.state, q.arguments.clone()));
            }
            p.apply_local_notifications()?;
            seen |= match skill {
                5 => p.runtime.action.state.job::<State>() == Some(State::HardAttack),
                60 => p
                    .objects
                    .instances
                    .iter()
                    .any(|o| o.definition.index == 20026),
                87 => p
                    .objects
                    .instances
                    .iter()
                    .any(|o| o.definition.index == 20053),
                44 | 75 => p
                    .objects
                    .instances
                    .iter()
                    .any(|o| o.definition.index == if skill == 44 { 20014 } else { 20040 }),
                _ => p.runtime.common_skills.active(skill),
            };
            if seen {
                break;
            }
        }
        assert!(seen, "{skill} {casts:?}");
    }
    Ok(())
}

/// 开放地面让墓碑按原区域随机落地。
fn plain() -> crate::world::CNRDMap {
    crate::world::CNRDMap {
        tiles: vec![vec![[0; 14]; 80]; 30],
        extended_tiles: vec![],
        virtual_movable_area: vec![],
        passive_objects: vec![],
    }
}

/// 单次按下、持续到满蓄和指令发动均走绑定组，检查松键后的实际攻击资料。
#[test]
fn soulbringer_hard_attack() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    for command in [false, true] {
        for (release, pause) in [(20, 0), (800, 0), (800, 350), (800, 25)] {
            let mut p = soul(&a, &[5])?;
            let mut dev = crate::input::BindingInputContext::default();
            let mut phases = BTreeSet::new();
            for now in (10..=2800).step_by(10) {
                let b = &mut p.skill_environment.bindings;
                if command {
                    dev.primary
                        .set_key(b.keys[&(LogicalKey::Up as i32)].key, now < release);
                    dev.primary
                        .set_key(b.keys[&(LogicalKey::Skill as i32)].key, now < release);
                } else {
                    dev.primary.set_key(b.shortcuts[0], now < release);
                }
                let held = b.sample(&mut dev, &mut p.runtime, true);
                p.update(now, &held, None)?;
                if let Some(request) = p.runtime.pending_request()
                    && request.state.job::<State>() == Some(State::HardAttack)
                {
                    phases.insert(request.arguments[0]);
                    if request.arguments[0] == 2 && release == 800 {
                        let first = p.runtime.resources.motions.body_frame_time(
                            ActionMotion::Extra,
                            1,
                            1,
                        )?;
                        assert_eq!(request.arguments[1], release - 10 - first - pause);
                    }
                }
                p.apply_local_notifications()?;
                if now == 200 && pause > 0 {
                    p.runtime.pause_for_hit(pause)?;
                }
            }
            assert_eq!(
                phases,
                if release == 20 || pause == 350 {
                    BTreeSet::from([1, 2])
                } else {
                    BTreeSet::from([1, 2, 3])
                },
                "command={command} release={release} pause={pause}"
            );
            assert_eq!(p.runtime.action.state, Action::Standing);
        }
    }
    Ok(())
}

/// 双端使用相同状态通知，验证物件所属席位、重复身份、材料消耗以及吞噬时刻。
#[test]
fn soulbringer_casts() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let map = plain();
    for (ids, keys, required, cost) in [
        (vec![44], vec![(10, 0)], vec![20014, 20015], 1),
        (vec![75], vec![(10, 0)], vec![20040], 1),
        (
            vec![82],
            vec![(10, 0), (1800, 8), (3100, 0)],
            vec![20045],
            2,
        ),
        (
            vec![84, 18, 60],
            vec![(10, 0), (2100, 1), (4600, 2)],
            vec![20026],
            1,
        ),
        (
            vec![87, 84, 75],
            vec![(10, 0), (200, 1), (2400, 2), (4700, 0)],
            vec![20040, 20053, 20054],
            6,
        ),
    ] {
        let mut p = soul(&a, &ids)?;
        let mut peer = soul(&a, &ids)?;
        peer.runtime.controlling = false;
        peer.objects.remote = true;
        let mut dev = crate::input::BindingInputContext::default();
        let mut seen = BTreeSet::new();
        let mut used = 0;
        let mut casts = vec![];
        let mut motions = BTreeSet::new();
        // 同一批创建消息由两端分别按自身画质播放，不因低档少发水花而少一次命中。
        p.particles.set_effect_rate(2);
        peer.particles.set_effect_rate(1);
        let mut particle_counts = [[0; 3]; 2];
        let mut bubble_max = [0; 2];
        let mut floor = [false; 2];
        let mut receded = [false; 2];
        for now in (10..=if ids[0] == 87 { 18000 } else { 5700 }).step_by(10) {
            let b = &mut p.skill_environment.bindings;
            for (i, key) in b.shortcuts.iter().enumerate().take(6) {
                dev.primary.set_key(*key, keys.contains(&(now, i)));
            }
            dev.primary.set_key(
                b.keys[&(LogicalKey::Attack as i32)].key,
                keys.contains(&(now, 8)),
            );
            dev.primary.set_key(
                b.keys[&(LogicalKey::Right as i32)].key,
                ids[0] == 84 && (now == 4100 || (4120..=4600).contains(&now)),
            );
            let held = b.sample(&mut dev, &mut p.runtime, true);
            p.update(now, &held, Some(&map))?;
            peer.update(now, &BTreeSet::new(), Some(&map))?;
            let request = p.runtime.pending_request().cloned();
            p.apply_local_notifications()?;
            if let Some(q) = request {
                casts.push((now, q.state, q.arguments.clone()));
                peer.receive_state(&q)?;
            }
            if let Some(req) = p.skill_environment.inventory.take_request() {
                for row in req {
                    assert_eq!(row.id, 3037);
                    used += row.amount as i32;
                }
            }
            if let Some((body, _)) = p.runtime.resources.current_motion()
                && body.action == ActionMotion::Extra
            {
                motions.insert(body.index);
            }
            let mut out = vec![];
            p.objects.publish_creations(1, &mut out)?;
            for msg in out
                .iter()
                .filter(|m| m.opcode == dnf_protocol::peer::CREATE_PASSIVE_OBJECT)
            {
                let h = PassiveObjectHeader::decode(&msg.body)?;
                seen.insert(h.index);
                assert!(!peer.receive_mastery_object(&msg.body, 2, now)?);
                assert!(
                    peer.receive_mastery_object(&msg.body, 1, now)?,
                    "{now} {} {casts:?}",
                    h.index
                );
                assert!(!peer.receive_mastery_object(&msg.body, 1, now)?);
            }
            if ids[0] == 87 {
                for (i, side) in [&mut p, &mut peer].into_iter().enumerate() {
                    side.advance_particles(&a)?;
                    for particle in &side.particles.particles {
                        use crate::particle_scene::Visual;
                        if let Visual::Animation(path, _) = &particle.visual {
                            if now == 18000 {
                                assert!(!path.to_ascii_lowercase().contains("/blache/"), "{path}");
                            }
                            if particle.motion.spawn.at == now {
                                let filename =
                                    path.rsplit('/').next().unwrap().to_ascii_lowercase();
                                match filename.as_str() {
                                    "swampsplash.ani" => particle_counts[i][0] += 1,
                                    "splashparticle.ani" => particle_counts[i][1] += 1,
                                    "smokeparticle.ani" => particle_counts[i][2] += 1,
                                    _ => {}
                                }
                            }
                        }
                    }
                    if let Some(o) = side
                        .objects
                        .instances
                        .iter()
                        .find(|o| o.definition.index == 20053 && !o.dead)
                        && o.attached.len() == 9
                    {
                        bubble_max[i] = bubble_max[i].max(o.scene_effects.len());
                        if side.objects.instances.iter().any(|body| {
                            body.definition.index == 20054
                                && body.animation.as_ref().is_some_and(|a| a.frame >= Some(2))
                        }) {
                            assert!(o.scene_effects.is_empty());
                        }
                        assert_eq!(o.attached[0].scale, 1.5);
                        assert_eq!(o.attached[2].offset, [339, 3]);
                        floor[i] |= o.attached.iter().all(|layer| layer.clock.frame == Some(16));
                        receded[i] |= o.attached.iter().all(|layer| layer.clock.frame == Some(17));
                    }
                }
            }
            if ids[0] == 84 && now == 4500 {
                assert!(p.runtime.common_skills.phased, "{casts:?}");
            }
        }
        assert!(
            required.iter().all(|i| seen.contains(i)),
            "{ids:?} {casts:?} {seen:?}"
        );
        assert_eq!(used, cost, "{ids:?} {casts:?}");
        if ids[0] == 82 {
            assert!(
                [68, 70, 71, 72, 73].iter().all(|i| motions.contains(i)),
                "{motions:?} {casts:?}"
            );
        }
        if ids[0] == 87 {
            assert_eq!(bubble_max, [11, 11]);
            assert_eq!(particle_counts[0][..2], [9, 16]);
            assert_eq!(particle_counts[1][..2], [9, 0]);
            assert!(particle_counts.iter().all(|c| c[2] > 0));
            assert_eq!(floor, [true; 2]);
            assert_eq!(receded, [true; 2]);
            for side in [&p, &peer] {
                assert!(
                    !side
                        .objects
                        .instances
                        .iter()
                        .any(|o| matches!(o.definition.index, 20053 | 20054) && !o.dead)
                );
            }
            assert!(!p.runtime.common_skills.active(84));
            assert!(!peer.runtime.common_skills.active(84));
            assert!(!p.objects.instances.iter().any(|o| o.active_field()));
        }
    }
    Ok(())
}

/// 不靠强制切状态，实际验证凯贾的次数、跳跃停止落碑和卡洛空中普通攻击。
#[test]
fn soulbringer_followups() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let map = plain();
    for id in [84, 44, 82] {
        let mut p = soul(&a, &[id])?;
        let mut dev = crate::input::BindingInputContext::default();
        let mut seen = std::collections::BTreeSet::new();
        let mut states = vec![];
        let mut after_cancel = 0;
        for now in (10..=4100).step_by(10) {
            let b = &mut p.skill_environment.bindings;
            dev.primary.set_key(b.shortcuts[0], now == 10);
            dev.primary.set_key(
                b.keys[&(LogicalKey::Jump as i32)].key,
                id == 44 && now == 1500 || id == 82 && now == 1900,
            );
            dev.primary.set_key(
                b.keys[&(LogicalKey::Attack as i32)].key,
                id == 82 && now == 2120,
            );
            let held = b.sample(&mut dev, &mut p.runtime, true);
            p.update(now, &held, Some(&map))?;
            p.apply_local_notifications()?;
            if states.last() != Some(&p.runtime.action.state) {
                states.push(p.runtime.action.state);
            }
            p.skill_environment.inventory.take_request();
            for o in &p.objects.instances {
                seen.insert(o.definition.index);
                if id == 44 && o.definition.index == 20014 && !o.dead && now > 1510 {
                    after_cancel += 1;
                }
            }
            if id == 44 && now == 1600 {
                assert_eq!(p.runtime.action.state, Action::Standing);
            }
        }
        match id {
            84 => {
                assert!(p.runtime.common_skills.active(84));
                assert!(!p.runtime.common_skills.phased);
                let mut atk = p.runtime.resources.motions.attack.clone();
                let rank = p.runtime.skills.skills[&84].level;
                let count = p.runtime.skills.skills[&84].level_data(4, rank, None);
                use crate::combat::character_hit::HitCharacter;
                use crate::character::runtime_resources::ActionOutput;
                assert_eq!(p.runtime.resources.outputs.iter().filter(|event|
                    matches!(event,ActionOutput::StatusLoop(tag,15) if tag=="KEIGA_SHIELD_LOOP")
                ).count(), 1);
                atk.damage = 0.;
                atk.absolute_damage = 0;
                atk.weapon_damage_apply = false;
                p.runtime.common_skills.barrier_hit(&atk, false, 0);
                atk.absolute_damage = 1;
                p.runtime.common_skills.barrier_hit(&atk, true, 0);
                p.runtime.common_skills.barrier_hit(&atk, false, 2);
                for i in 0..count {
                    atk.attack_type = i % 2;
                    let reduction =
                        p.runtime.skills.skills[&84].level_data(atk.attack_type, rank, None);
                    let expected = crate::numeric::truncate_i32(
                        100. * (1. - f64::from(reduction as f32 * 0.01)),
                    );
                    for _ in 0..3 {
                        assert_eq!(p.defense_against(1, &atk)?.damage_percent, expected);
                    }
                    p.receive_hit_appendages(&atk, false)?;
                    assert_eq!(p.runtime.common_skills.active(84), i + 1 < count);
                }
                assert_eq!(p.defense_against(1, &atk)?.damage_percent, 100);
                let breaks = p.objects.effects.iter().filter(|e| e.path.contains("/keiga/break"))
                    .map(|e| e.follow_offset.unwrap()).collect::<Vec<_>>();
                assert_eq!(breaks, [[0,-1,-1],[0,-1,-1],[0,1,1],[0,1,1]]);
                assert!(p.runtime.resources.outputs.iter().any(|event|
                    matches!(event,ActionOutput::StopSoundGroup(15))));
                assert!(p.runtime.resources.outputs.iter().any(|event|
                    matches!(event,ActionOutput::SoundResource(tag) if tag=="TOMBSTONE_DROP")));
            }
            44 => {
                assert!(seen.contains(&20015));
                assert_eq!(after_cancel, 0);
            }
            82 => {
                assert!(seen.contains(&20046), "{states:?} {seen:?}");
                assert_eq!(p.runtime.position()[2], 0);
            }
            _ => unreachable!(),
        }
    }
    Ok(())
}
