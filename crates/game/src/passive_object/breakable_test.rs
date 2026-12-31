/// 使用原始建筑目标逐一验证控制端销毁和队员收到重复销毁包都只产生一次任务事件。
#[test]
fn quest_building_destroy() -> Result<()> {
    use dnf_protocol::peer::MAP_OBJECT_NETWORK;
    let pvf = crate::test_archive()?;
    for index in [815,818,819,8333,8500,8824] {
        let template=std::sync::Arc::new(ObjectDefinition::load(&pvf,index)
            .with_context(||format!("quest object {index}"))?);
        for remote in [false,true] {
            let mut world=ObjectWorld::default();
            world.create_stationary(template.clone(),[300,200,0],true,6,0,(MAP_OBJECT_NETWORK,Some(9)))?;
            world.install_map_control(Vec::new().into(),remote);
            let id=world.instances[0].peer_id.context("missing map instance")?;
            for _ in 0..2 {
                if remote {world.receive_destroy(id)?;} else {world.instances[0].destroy()?;}
            }
            world.advance_on_map(1,[0;3],true,None)?;
            world.advance_on_map(2,[0;3],true,None)?;
            assert_eq!(world.destroyed_map_objects,[index]);
        }
    }
    Ok(())
}

/// 校验原始模板表与延迟分支。在警告结束前不可二次消耗耐久或提前创建。
#[test]
fn breakable_warning() -> Result<()> {
    use dnf_protocol::peer::{MAP_OBJECT_NETWORK, SET_STATE};
    let pvf = crate::test_archive()?;
    let mut world = ObjectWorld::default();
    let identity = (MAP_OBJECT_NETWORK, Some(9));
    world.create_stationary(
        ObjectDefinition::load(&pvf, 221)?.into(),
        [180, 60, 0],
        true,
        0,
        0,
        identity,
    )?;
    let o = &mut world.instances[0];
    o.bind_trap(&pvf, 40002, 1)?;
    o.damage(1, true, 1)?;
    let until = o.stage.warning_until.context("missing warning")?;
    assert!(until > 1 && !o.dead && o.damage_boxes().is_empty());
    o.damage(1, true, 1)?;
    let states = world
        .take_messages()
        .into_iter()
        .filter(|p| p.opcode == SET_STATE)
        .map(|p| Ok(SetStatePacket::decode_body(&p.body)?.state))
        .collect::<Result<Vec<_>>>()?;
    assert_eq!(states, [1, 2]);
    assert_eq!(world.take_map_releases().len(), 1);
    world.advance_on_map(until - 1, [0; 3], true, None)?;
    assert_eq!(world.instances.len(), 1);
    assert!(
        !world
            .outputs
            .iter()
            .any(|o| matches!(o.3, Command::Create(_)))
    );
    world.advance_on_map(until, [0; 3], true, None)?;
    assert!(world.instances.is_empty());
    assert!(world.take_map_releases().is_empty());
    let mut actor = ObjectWorld::default();
    actor.install_scene([0x111, 11], false, Arc::from([]));
    world.route_map_children(0, &mut actor);
    crate::particle_scene::ParticleScene::default().advance(&pvf, &mut actor, until)?;
    assert_eq!(actor.instances.len(), 1);
    assert_eq!(actor.instances[0].definition.index, 40002);
    Ok(())
}

/// 固定同一时钟走计次、动作结束、破损、移除和投射物创建，使用原始 OBJ 和 PTL。
#[test]
fn breakable_mechanisms() -> Result<()> {
    use dnf_protocol::peer::MAP_OBJECT_NETWORK;
    let pvf = crate::test_archive()?;
    for index in [
        240, 818, 1026, 1015, 8496, 1036, 1037, 1038, 1039, 1040, 1041, 1042, 1043, 1044, 1045,
        1046, 1047,
    ] {
        let mut world = ObjectWorld::default();
        let definition =
            ObjectDefinition::load(&pvf, index).with_context(|| format!("object {index}"))?;
        world.create_stationary(
            definition.into(),
            [300, 200, 0],
            true,
            6,
            0,
            (MAP_OBJECT_NETWORK, Some(9)),
        )?;
        let o = &mut world.instances[0];
        assert!(!o.damage_boxes().is_empty(), "missing damage boxes {index}");
        match index {
            240 => {
                for n in 1..=6 {
                    assert!(o.map_contact(false, true, 200, n)?);
                    assert_eq!(std::mem::take(&mut o.stage.pending), n == 3);
                    assert_eq!(
                        o.attached.len(),
                        if n < 3 {
                            2
                        } else if n < 6 {
                            1
                        } else {
                            0
                        }
                    );
                }
                assert!(!o.map_target() && !o.dead);
            }
            818 => {
                for n in 1..=6 {
                    o.map_contact(false, true, 200, n)?;
                    assert_eq!(o.dead, n == 6);
                }
                let mut actor = ObjectWorld::default();
                actor.install_scene([0x111, 11], false, Arc::from([]));
                world.route_map_children(0, &mut actor);
                crate::particle_scene::ParticleScene::default().advance(&pvf, &mut actor, 6)?;
                assert_eq!(actor.instances.len(), 5);
                assert!(
                    actor
                        .instances
                        .iter()
                        .all(|o| o.definition.index == 30095 && o.particle.is_some())
                );
            }
            1026 => {
                o.map_contact(false, false, 200, 0)?;
                assert_eq!(o.stage.hits, 0);
                for i in 1..=3 {
                    let now = i * 10000;
                    o.map_contact(false, true, 200, now)?;
                    o.map_contact(false, true, 200, now)?;
                    assert_eq!(o.stage.hits, i);
                    o.animation.as_mut().unwrap().advance(now + 9999)?;
                    o.advance_trap(now + 9999)?;
                    assert_eq!(o.stage.pending, i == 3);
                }
                assert!(!o.map_target());
            }
            _ => {
                let max = o.hp.unwrap();
                assert!(max > 0);
                o.damage(max * 3 / 4, true, 1)?;
                assert!(!o.dead && o.stage.damaged, "{index}");
                o.damage(max, true, 2)?;
                assert!(o.dead && o.stage.pending, "{index}");
            }
        }
    }
    Ok(())
}

/// 图腾的单空格 PTL 在原档未命中，保留创建和审计记录。下一层真实运动文件仍应生效。
#[test]
fn breakable_totem_particle_lookup() -> Result<()> {
    let pvf = crate::test_archive()?;
    for (id, child) in [(8440, 8441), (8442, 8443)] {
        let parent = ObjectDefinition::load(&pvf, id)?;
        assert!(parent.resource_issues.iter().any(|s| s.ends_with("/action/ ")));
        assert!(parent.commands().any(|c| {
            matches!(c, Command::Create(v) if v.index == child && v.particle.is_empty())
        }));
        let (path, doc) = PassiveObjectDocument::load(&pvf, id)?;
        assert!(ObjectDefinition::audit_document(&pvf, id, path, doc).is_err());
    }
    let aura = ObjectDefinition::load(&pvf, 8443)?;
    assert!(aura.commands().any(|c| {
        matches!(c, Command::Create(v) if v.index == 8444 && v.particle.ends_with("totem_time.ptl"))
    }));
    Ok(())
}
