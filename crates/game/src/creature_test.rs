use super::*;

/// 玛巴斯在普通和终结两条边界使用独立门槛。未达学习等级仍可使用普通技能。
#[test]
fn creature_charge_and_scaling() -> Result<()> {
    let a = crate::test_archive()?;
    let m = CreatureSkillInfo::load(&a, 16)?.unwrap();
    let mut bonus = ArtifactBonuses::default();
    let times = recovery(&m, 0, &bonus);
    assert_eq!(times, [6500, 120000]);
    assert_eq!(ready(&m, 25, 6499, times), None);
    assert_eq!(ready(&m, 25, 6500, times), Some(0));
    assert_eq!(ready(&m, 25, 126499, times), Some(0));
    assert_eq!(ready(&m, 25, 126500, times), Some(1));
    assert_eq!(ready(&m, 24, 126500, times), Some(0));
    assert_eq!(skill_value(&m, 1, 0, 25, 25), Some(10));
    assert_eq!(skill_value(&m, 1, 0, 50, 60), Some(20));
    assert_eq!(skill_mp(&a, &m, 1, 50, 60, &bonus)?, 59);
    bonus.skill_consume_mp_rate = -10.;
    bonus.skill_charge_time_rate = -10.;
    bonus.skill_over_charge_time_rate = -15.;
    assert_eq!(skill_mp(&a, &m, 1, 50, 60, &bonus)?, 53);
    assert_eq!(recovery(&m, -20, &bonus), [4550, 78000]);
    Ok(())
}

/// 使用原哥布林种类检查人数、单次生成、淡出、持续和恢复。
#[test]
fn creature_transformation() -> Result<()> {
    let a = crate::test_archive()?;
    let m = CreatureSkillInfo::load(&a, 33)?.unwrap();
    assert_eq!(ready(&m, 50, 61000, m.recovery), Some(0));
    for n in 1..=4 {
        let mut form = Transformation::start(33, &m, n, 0).unwrap();
        assert_eq!(form.monster, 61716 + (n as u32 - 1) * 2);
        assert_eq!(form.advance(0), (255, false));
        assert_eq!(form.advance(500), (127, true));
        assert_eq!(form.advance(1000), (0, false));
        assert_eq!(form.advance(32000), (0, false));
        assert_eq!(form.advance(33000), (255, false));
        assert!(form.ended(33000));
    }
    Ok(())
}

/// 左右追随使用公共轴速度，施放时不再漂移，浮空速度不触发跑步。
#[test]
fn creature_follow() -> Result<()> {
    let mut info = CreatureSkillInfo {
        direction_correct: true,
        ..Default::default()
    };
    let owner = [200, 100, 0];
    let mut pet = Follow::new(owner, true, 0, 0);
    pet.advance(owner, true, &info, 200, false)?;
    assert_eq!(pet.motion, 2);
    assert!(!pet.right);
    pet.advance(owner, true, &info, 400, false)?;
    assert_eq!(pet.position(), [170, 100, 0]);
    assert_eq!(pet.motion, 1);
    pet.advance(owner, false, &info, 500, true)?;
    assert_eq!(pet.position(), [170, 100, 0]);
    info.floating_height = 20;
    pet.advance(owner, false, &info, 600, false)?;
    assert_eq!(pet.motion, 0);
    assert!(pet.right);
    Ok(())
}

/// 验证控制端 PTL、子弹进入原生销毁逻辑以及 60005、60007 对宠物等级与装备攻击的继承。
#[test]
fn creature_bomb_child_attack() -> Result<()> {
    let a = crate::test_archive()?;
    for (species, child) in [(16, 60005), (17, 60007)] {
        let m = CreatureSkillInfo::load(&a, species)?.unwrap();
        let source = Attack {
            level: 30,
            owner_level: 50,
            bonuses: ArtifactBonuses {
                magical_attack: 32,
                ..Default::default()
            },
        };
        let mut world = crate::passive_object::ObjectWorld::default();
        Volley::load(&a, &m, species, 0, source, true, 0)?
            .unwrap()
            .fire(&mut world, &a, [0x81, 9], None, [250, 200, 0], true, 0)?;
        assert_eq!(world.instances.len(), 1);
        assert_eq!(world.instances[0].position()[2], 20);
        let mut found = false;
        for now in (10..3000).step_by(10) {
            world.advance(now, [250, 200, 0], true)?;
            if let Some(o) = world.instances.iter().find(|o| o.definition.index == child) {
                let c = o.creature.context("lost creature attack")?;
                assert_eq!(c.level, 30);
                assert_eq!(c.owner_level, 50);
                assert_eq!(c.bonuses.magical_attack, 32);
                found = true;
                break;
            }
        }
        assert!(found, "missing creature child {child}");
    }
    Ok(())
}

/// 按控制端 15h 实际字节重放，验证两只螳螂各自的等级低位、同一侧重放和 PTL 参数匹配。
#[test]
fn creature_peer_objects() -> Result<()> {
    use crate::passive_object::ObjectWorld;
    use dnf_protocol::peer::{
        CREATURE_NETWORK, ParticleMovement, PassiveObjectPacket, StationaryObjectPacket,
        passive_network,
    };
    let a = crate::test_archive()?;
    let mut local = ObjectWorld::default();
    let mut remote = ObjectWorld::default();
    let owner = [CREATURE_NETWORK, 9];
    let network = passive_network(1);
    local.install_scene([0x111, 9], false, Default::default());
    remote.install_scene([0x111, 9], true, Default::default());
    let source = Attack {
        level: 30,
        owner_level: 60,
        bonuses: ArtifactBonuses {
            physical_attack: 8,
            ..Default::default()
        },
    };
    MantisPair::new(source).create(
        &mut local,
        &a,
        owner,
        Some(network),
        [320, 200, 1],
        false,
        0,
    )?;
    let mut pair = MantisPair::new(source);
    let messages = local.take_messages();
    assert_eq!(messages.len(), 2);
    for (i, m) in messages.iter().enumerate() {
        let p = StationaryObjectPacket::<0>::decode_body(&m.body)?;
        assert_eq!(p.owner, Some(owner));
        assert_eq!(p.parameter, (8 * 256 + 40) * 2 + i as i32);
        assert!(pair.receive(&mut remote, &a, &p, 0)?);
        let mut repeat = p.clone();
        repeat.identity[1] += 100;
        assert!(!pair.receive(&mut remote, &a, &repeat, 0)?);
    }
    assert_eq!(remote.instances.len(), 2);
    assert!(remote.take_messages().is_empty());
    let info = CreatureSkillInfo::load(&a, 15)?.unwrap();
    let make = || Volley::load(&a, &info, 15, 0, source, false, 0);
    make()?.unwrap().fire(
        &mut local,
        &a,
        owner,
        Some(network),
        [310, 200, 1],
        false,
        100,
    )?;
    let mut replay = make()?.unwrap();
    let messages = local.take_messages();
    assert_eq!(messages.len(), 2);
    for m in messages {
        let p = PassiveObjectPacket::<ParticleMovement>::decode_particle(&m.body)?;
        assert_eq!(p.owner, owner);
        let mut bad = p.clone();
        bad.parameter += 1;
        assert!(!replay.receive(&mut remote, &a, &bad, 100)?);
        assert!(replay.receive(&mut remote, &a, &p, 100)?);
        assert!(!replay.receive(&mut remote, &a, &p, 100)?);
    }
    assert_eq!(remote.instances.len(), 4);
    assert!(
        remote
            .instances
            .iter()
            .all(|o| o.creature.is_some_and(|c| c.bonuses.physical_attack == 8))
    );
    assert!(remote.take_messages().is_empty());
    Ok(())
}
