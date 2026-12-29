//! 分别核对房间重叠选择、到期帧、施法者与目标倍率和首次更新读级别。
use super::*;
use crate::{
    character::{active_status::ActiveStatus, equipment_effects::object_distance},
    jobs::player::PlayerCharacter,
    skill::{SkillDataSource, SkillModification, SkillSource},
};

/// 用工程的同版技能表和物件定义。房间内的不同施法者可拥有相同物件编号。
fn setup() -> Result<(Archive, PlayerCharacter)> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let mut p = PlayerCharacter::load_job(&a, 0, [0.; 3], 0, 0, 60, 2)?;
    p.runtime.network_identity = Some([0x111, 1]);
    p.install_skills(&a, &[[25, 1], [36, 1], [41, 1], [75, 1], [89, 1]])?;
    Ok((a, p))
}

/// 登记站在同一地面坐标的施法者、同队角色、怪物和敌方目标。
fn point(id: u16, team: u16) -> AuraActor {
    AuraActor {
        identity: [0x111, id],
        team,
        position: [0; 3],
        excluded: false,
    }
}

/// 保持原有投影顺序，区分普通变化和百分比变化。
fn project(changes: &mut AuraChanges) -> Vec<(Identity, i32, f32)> {
    let mut output = vec![];
    changes.append_to(&mut output);
    output
        .into_iter()
        .map(|(id, c)| (id, c.kind, c.value))
        .collect()
}

/// 两个施法者先后进入同一目标，第二帧颠倒遍历顺序。旧来源离场前不得把同一组拆开。
#[test]
fn soulbringer_fields_overlap() -> Result<()> {
    let (a, mut weak) = setup()?;
    let mut strong = PlayerCharacter::load_job(&a, 0, [0.; 3], 0, 0, 60, 2)?;
    strong.runtime.network_identity = Some([0x111, 2]);
    let target = point(3, 1);
    let def = Arc::new(ObjectDefinition::load(&a, 20013)?);
    for (p, magnitude) in [(&mut weak, 3), (&mut strong, 7)] {
        p.objects.create(def.clone(), [0.; 3], true, 0)?;
        p.objects.instances[0].install_khazan(
            250,
            magnitude,
            magnitude * 100,
            20000,
            &p.runtime.attributes,
            3,
        )?;
    }
    let mut fields = AuraChanges::default();
    let mut scan = |now, order: [&mut PlayerCharacter; 2]| {
        fields.begin(&[target]);
        for p in order {
            fields.source(&p.runtime, 3);
            p.objects.scan_object_auras(now, 0, &[target], &mut fields);
        }
        project(&mut fields)
    };
    let old = [(target.identity, 26, -3.), (target.identity, 32, -300.)];
    assert_eq!(scan(0, [&mut weak, &mut strong]), old);
    assert_eq!(scan(250, [&mut strong, &mut weak]), old);
    weak.objects.instances[0].motion.position[0] = 251.;
    assert_eq!(scan(499, [&mut strong, &mut weak]), old);
    assert_eq!(
        scan(500, [&mut weak, &mut strong]),
        [(target.identity, 26, -7.), (target.identity, 32, -700.)]
    );
    // 强阵随对象销毁。下一帧弱阵刚好扫描，不能被已过期的来源推迟一个周期。
    weak.objects.instances[0].motion.position[0] = 0.;
    strong.objects.instances.clear();
    assert_eq!(scan(750, [&mut weak, &mut strong]), old);
    weak.objects.instances.clear();
    assert!(scan(751, [&mut weak, &mut strong]).is_empty());
    Ok(())
}

/// 退出距离、对象销毁和来源销毁是三种不同事件。后两者在无扫描的帧立即撤销已装属性。
#[test]
fn soulbringer_fields_removal() -> Result<()> {
    let (a, mut p) = setup()?;
    p.objects.create(
        Arc::new(ObjectDefinition::load(&a, 20011)?),
        [0.; 3],
        true,
        0,
    )?;
    p.objects.instances[0].install_khazan(250, 7, 10, 20000, &p.runtime.attributes, 3)?;
    let mut fields = AuraChanges::default();
    let mut target = point(2, 0);
    for (now, present, count) in [
        (0, true, 2),
        (1, true, 2),
        (2, false, 0),
        (3, true, 0),
        (100, true, 2),
    ] {
        target.position[0] = if now == 1 { 251 } else { 0 };
        let actors = if present {
            std::slice::from_ref(&target)
        } else {
            &[]
        };
        fields.begin(actors);
        fields.source(&p.runtime, 3);
        p.objects.scan_object_auras(now, 0, actors, &mut fields);
        assert_eq!(project(&mut fields).len(), count);
    }
    Ok(())
}

/// 恐惧光环的新暗抗幅度等于旧值时保留先进入者，即使装备给另一人的攻速列加了数值。
#[test]
fn soulbringer_fields_dark_aura() -> Result<()> {
    let (a, mut first) = setup()?;
    let mut second = PlayerCharacter::load_job(&a, 0, [0.; 3], 0, 0, 60, 2)?;
    second.runtime.network_identity = Some([0x111, 2]);
    second.install_skills(&a, &[[89, 1]])?;
    second.skill_environment.modifier.slots[0]
        .equipment
        .push(SkillModification {
            job: 0,
            mode: 14,
            source: SkillDataSource::LevelInfo,
            skill: 89,
            index: 1,
            operation: 0,
            amount: 10,
        });
    let actors = [point(1, 0), point(2, 0), point(3, 1)];
    let mut fields = AuraChanges::default();
    for now in [0, 249, 250, 500] {
        fields.begin(&actors);
        let mut order = [(&mut first, actors[0]), (&mut second, actors[1])];
        if now > 0 && now < 500 {
            order.reverse();
        }
        for (p, mut at) in order {
            if now == 500 && at.identity == actors[0].identity {
                at.position[0] = 301;
            }
            fields.source(&p.runtime, 3);
            p.advance_skill_auras(now, at, &actors, &mut fields);
        }
        assert_eq!(
            project(&mut fields),
            [
                (actors[2].identity, 22, -4.),
                (actors[2].identity, 10, if now == 500 { -3. } else { -2. }),
            ]
        );
    }
    Ok(())
}

/// 场景倍率在来源乘后截断，目标除后卡赞保留单精度，普戾蒙截断到整数。模式四只跳过卡赞。
#[test]
fn soulbringer_fields_scaling() -> Result<()> {
    let (a, mut p) = setup()?;
    let mut target = PlayerCharacter::load_job(&a, 0, [0.; 3], 0, 0, 60, 2)?;
    let mut rates = [1.; 13];
    (rates[1], rates[3], rates[5]) = (1.5, 1.25, 1.75);
    p.runtime.attributes.pvp = Some(rates);
    (rates[1], rates[3], rates[5]) = (7., 2., 4.);
    target.runtime.attributes.pvp = Some(rates);
    for (mode, index, expected) in [
        (3, 20011, [(0, 6.5), (1, 4.75)]),
        (4, 20011, [(0, 11.), (1, 11.)]),
        (4, 20013, [(26, -11.), (32, -2.)]),
    ] {
        let actor = point(3, u16::from(index == 20013));
        let mut world = ObjectWorld::default();
        world.create(
            Arc::new(ObjectDefinition::load(&a, index)?),
            [0.; 3],
            true,
            0,
        )?;
        world.instances[0].install_khazan(250, 11, 11, 20000, &p.runtime.attributes, mode)?;
        let mut fields = AuraChanges::default();
        fields.begin(&[actor]);
        fields.character(actor.identity, &target.runtime);
        fields.source(&p.runtime, mode);
        world.scan_object_auras(0, 0, &[actor], &mut fields);
        assert_eq!(
            project(&mut fields),
            expected.map(|(k, v)| (actor.identity, k, v))
        );
    }
    Ok(())
}

/// 混乱时同队怪物进入敌方筛选，角色不变。卡赞仍直接比较队号。
#[test]
fn soulbringer_fields_confusion() -> Result<()> {
    let (a, mut p) = setup()?;
    let me = point(1, 0);
    let ally = point(2, 0);
    let mob = AuraActor {
        identity: [0x211, 1],
        ..ally
    };
    let actors = [me, ally, mob];
    assert!(p.runtime.set_active_status(
        ActiveStatus::Confuse,
        1,
        1000,
        &[1],
        Default::default()
    )?);
    let mut fields = AuraChanges::default();
    fields.begin(&actors);
    fields.character(me.identity, &p.runtime);
    fields.character(ally.identity, &p.runtime);
    fields.source(&p.runtime, 3);
    assert!(fields.enemy(me, mob));
    assert!(!fields.enemy(me, ally));
    for index in [20011, 20013] {
        p.objects.create(
            Arc::new(ObjectDefinition::load(&a, index)?),
            [0.; 3],
            true,
            0,
        )?;
        p.objects.instances.last_mut().unwrap().install_khazan(
            250,
            3,
            1290,
            20000,
            &p.runtime.attributes,
            3,
        )?;
    }
    p.objects.scan_object_auras(0, 0, &actors, &mut fields);
    p.advance_skill_auras(0, me, &actors, &mut fields);
    let output = project(&mut fields);
    assert_eq!(output.iter().filter(|(_, kind, _)| *kind == 0).count(), 3);
    for k in [22, 26] {
        assert_eq!(
            output
                .iter()
                .filter(|(_, kind, _)| *kind == k)
                .map(|v| v.0)
                .collect::<Vec<_>>(),
            [mob.identity]
        );
    }
    fields.source(&p.runtime, 6);
    assert!(!fields.enemy(me, AuraActor { team: 1, ..ally }));
    Ok(())
}

/// 消失段保留整段时长和攻击权，萨亚只在首次更新读百分比，罗刹到期帧先退出。
#[test]
fn soulbringer_fields_dismiss() -> Result<()> {
    let (a, mut p) = setup()?;
    for index in [20011, 20012, 20013, 20040] {
        p.objects.create(
            Arc::new(ObjectDefinition::load(&a, index)?),
            [0.; 3],
            true,
            0,
        )?;
        let o = p.objects.instances.last_mut().unwrap();
        match index {
            20012 => o.install_saya(250, 70, 1000, 2100)?,
            20040 => o.install_rasa_field(2100, 1., 1000)?,
            _ => o.install_khazan(250, 3, 1290, 2100, &p.runtime.attributes, 3)?,
        }
    }
    p.runtime.skills.skills.get_mut(&36).unwrap().level = 2;
    let cues = ["GHOST_KAJAN", "GHOST_SAYA", "GHOST_BREMEN"];
    let cue = |output: &ObjectOutput| matches!(&output.3, Command::Sound(s) if cues.contains(&s.as_str()));
    assert!(
        p.objects
            .instances
            .iter()
            .all(|o| !o.outputs.iter().any(cue))
    );
    for now in [0, 1040, 1700, 1950, 2000, 2100, 2269, 2270] {
        p.objects.advance_with_source(
            now,
            [0; 3],
            true,
            None,
            Some(SkillSource {
                skills: &p.runtime.skills,
                modifier: &mut p.skill_environment.modifier,
            }),
        )?;
        assert_eq!(
            p.objects.outputs.iter().filter(|entry| cue(entry)).count(),
            3
        );
        p.runtime.skills.skills.get_mut(&36).unwrap().level = 1;
        if now == 2270 {
            assert!(p.objects.instances.iter().all(|o| o.dead));
            continue;
        }
        assert_eq!(p.objects.instances.len(), 4);
        for o in &mut p.objects.instances {
            if now == 1950 {
                o.dismiss_field(now);
            }
            assert!(!o.dead);
            match o.definition.index {
                20012 => {
                    assert_eq!(o.attack.as_ref().unwrap().damage_bonus, 5);
                    if now == 2000 {
                        assert!(o.area_contact([0; 3], false).is_some());
                    }
                }
                20040 => assert_eq!(o.rasa_warning_due(now), matches!(now, 1040 | 2000)),
                _ => assert!(o.khazan.as_ref().unwrap().effects.is_some()),
            }
        }
    }
    Ok(())
}

/// 半径比较与原整数距离在纵深、负值、回绕和小数边界上一致。
#[test]
fn soulbringer_fields_distance() {
    for x in [-65536, -46341, -300, -1, 0, 233, 250, 300, 46340, 65536] {
        for y in -100..=100 {
            let point = [x, y, 70];
            let distance = object_distance([0; 3], point);
            for radius in [0, 1, 233, 250, 300, 46340, i32::MAX] {
                assert_eq!(
                    object_in_range([0; 3], point, radius),
                    (0..=radius).contains(&distance)
                );
            }
        }
    }
}

/// 用同一受益人核查 640C1A 与 640D0C 的属性和状态栏入口，包含非扫描帧、离开、场地清理。
#[test]
fn status_icon_khazan_recipient() -> Result<()> {
    let (a, mut owner) = setup()?;
    let (_, target) = setup()?;
    for (index, team) in [(20011, 0), (20013, 1)] {
        let mut at = point(2, team);
        let mut fields = AuraChanges::default();
        owner.objects.instances.clear();
        owner.objects.create(Arc::new(ObjectDefinition::load(&a, index)?), [0.; 3], true, 0)?;
        owner.objects.instances[0].install_khazan(250, 3, 7, 20000, &owner.runtime.attributes, 3)?;
        for now in [0, 1, 250, 500] {
            at.position[0] = if now == 250 { 500 } else { 0 };
            fields.begin(&[at]);
            fields.character(at.identity, &target.runtime);
            fields.source(&owner.runtime, 3);
            owner.objects.scan_object_auras(now, 0, &[at], &mut fields);
            let applied = project(&mut fields);
            assert_eq!(applied.len(), if now == 250 { 0 } else { 2 });
            let registered = fields.status_changes(Some(at.identity), now).map(|(c, ms)| (c.kind, ms)).collect::<Vec<_>>();
            if index == 20011 && now != 250 {
                assert_eq!(registered, [(0, 0), (1, 0)]);
            } else {
                assert!(registered.is_empty());
            }
            assert!(fields.status_changes(owner.runtime.network_identity, now).next().is_none());
            assert!(fields.status_changes(None, now).next().is_none());
        }
        fields.clear_installed();
        assert!(fields.status_changes(Some(at.identity), 500).next().is_none());
    }
    Ok(())
}
