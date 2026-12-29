//! 同版 PVF 和两份实例表，验证 MAP 控制、派生物件及消息边界。
use super::*;
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, MAP_OBJECT_NETWORK, SET_STATE, SetStatePacket, WarningChild,
};

/// 所有测试都从运行时使用的原始 PVF 读取。
fn archive() -> Result<Archive> {
    Ok(Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?)
}

/// 一个独立 MAP 物件，以对应原行注册，按需安装远端控制。
fn field(pvf: &Archive, index: u32, remote: bool) -> Result<ObjectWorld> {
    let mut w = ObjectWorld::default();
    w.install_map_control(Arc::from([]), remote);
    w.create_stationary(
        Arc::new(ObjectDefinition::load(pvf, index)?),
        [300, 190, 0],
        true,
        0,
        0,
        (MAP_OBJECT_NETWORK, Some(8)),
    )?;
    Ok(w)
}

/// 632080 与 632880 分别保存足迹和受体计时。同一受体在两池间往返不重置伤害间隔。
#[test]
fn vehemos_swamp() -> Result<()> {
    let a = archive()?;
    let mut pools = field(&a, 1057, false)?;
    pools.create_stationary(
        pools.instances[0].definition.clone(), [360, 190, 0], true, 0, 0,
        (MAP_OBJECT_NETWORK, Some(9)),
    )?;
    let mut foot = pools.instances[0].footprint();
    let mut contact = FieldContact::default();
    let mut other = FieldContact::default();
    for now in [0, 49, 50, 100, 3000, 3001, 10001] {
        pools.advance(now, [0; 3], true)?;
        assert_eq!(pools.instances.len(), 2);
        foot.position[0] = if (49..100).contains(&now) { 750 } else { 330 };
        contact.scan_swamp(&pools, foot, true, now);
        let changes = |monster| contact.swamp_changes(monster)
            .map(|c| (c.kind, c.value)).collect::<Vec<_>>();
        if now == 50 {
            assert!(changes(false).is_empty());
            assert!(contact.status_changes().is_empty());
        } else {
            assert_eq!(changes(false), [(11, -40.), (8, -40.)]);
            assert_eq!(changes(true), [(11, -20.), (8, -20.)]);
            assert_eq!(contact.status_changes().iter().map(|v| (v.kind, v.percent, v.value))
                .collect::<Vec<_>>(), [(11, true, -40.), (8, true, -40.)]);
        }
        assert!(other.status_changes().is_empty());
        assert!(contact.swamp_request(false, true, 0, now).is_none());
        for (i, pool) in pools.instances.iter().enumerate() {
            assert!(pool.device_attack() && pool.attacks_field_target(0));
            assert!(!pool.attacks_field_target(100) && !pool.map_target());
            assert_eq!(pool.attack_boxes(), [[-63, -15, -11, 121, 30, 27]]);
            assert_eq!(pool.attack.as_ref().unwrap().damage, 100.);
            let timer = pool.field_timer().unwrap();
            if now >= 100 || now == 0 {
                assert_eq!(timer(&mut contact, now), i == 0 && matches!(now, 0 | 3001 | 10001));
            }
            if now == 3000 {
                assert_eq!(timer(&mut other, now), i == 0);
            }
        }
    }
    Ok(())
}

/// 620010 的清表、空中框、落地框和烟雾只读本次实际帧，三种循环各自按末帧延时回绕。
#[test]
fn vehemos_digestive() -> Result<()> {
    use crate::particle_scene::{ParticleScene, Visual};
    let a = archive()?;
    for (index, period) in [(1058, 2700), (1059, 3700), (1060, 4700)] {
        let mut world = field(&a, index, true)?;
        let mut scene = ParticleScene::default();
        for now in [0, 199, 200, 599, 600, 700, 735, 800, 1300, 1399, 1400, 1600, 1700, period-1, period] {
            let o = &mut world.instances[0];
            o.history.objects.insert(3);
            o.history.repeat_times.insert(3, now);
            world.advance(now, [0; 3], true)?;
            scene.advance(&a, &mut world, now)?;
            let o = &world.instances[0];
            assert!(o.device_attack() && o.attacks_field_target(0) && o.attacks_field_target(100));
            assert!(!o.map_target() && o.damage_boxes().is_empty());
            assert_eq!(o.attack.as_ref().unwrap().damage, 20.);
            assert_eq!(o.history.objects.is_empty(), now % period < 200);
            assert_eq!(o.history.repeat_times.is_empty(), now % period < 200);
            assert_eq!(!o.attack_boxes().is_empty(), (600..1700).contains(&now));
            if now == 600 { assert_eq!(o.attack_boxes()[0][2], 248); }
            if now == 700 { assert_eq!(o.attack_boxes()[0][2], 108); }
            if now == 800 { assert_eq!(o.attack_boxes()[0][2], -12); }
            let fresh = scene.particles.iter().filter(|p| p.motion.spawn.at == now).count();
            assert_eq!(fresh, usize::from((700..1400).contains(&now)), "{index} at {now}");
            for p in &scene.particles {
                let [x, y, z] = p.motion.spawn.position;
                assert!((x - 300.).abs() <= 23. && y == 190. && z == 0.);
                assert!(matches!(&p.visual, Visual::Animation(path, _)
                    if path.to_ascii_lowercase().ends_with("vehemosdigestivefume.ani")));
            }
        }
    }
    Ok(())
}

/// 第二脊椎的蛋先受击再破裂。重放状态、移除和创建，核对足迹消失与慢速撤销。
#[test]
fn breakable_starfish_egg() -> Result<()> {
    let a = archive()?;
    let mut host = field(&a, 1024, false)?;
    let mut guest = field(&a, 1024, true)?;
    let mut local = ObjectWorld::default();
    let mut remote = ObjectWorld::default();
    local.install_scene([0x111, 11], false, Arc::from([]));
    remote.install_scene([0x111, 11], true, Arc::from([]));
    let pos = [300, 190, 0];
    let foot = host.instances[0].footprint();
    assert!(host.instances[0].map_target() && !host.instances[0].damage_boxes().is_empty());
    assert_eq!(host.instances[0].hp, Some(300));
    for (now, damage, hp) in [(1, 299, 1), (2, 1, 0)] {
        host.instances[0].damage_contact(None, damage, true, pos, false, now)?;
        host.collect_outputs();
        for m in host.take_messages().into_iter().filter(|m| m.opcode == SET_STATE) {
            guest.receive_object_state(&SetStatePacket::decode_body(&m.body)?, now)?;
        }
        for world in [&host, &guest] {
            assert_eq!(world.instances[0].hp, Some(hp));
            assert_eq!(world.instances[0].map_target(), hp > 0);
        }
    }
    for now in [602, 901, 902] {
        host.advance(now, [0; 3], true)?;
        host.update_devices(&a, 0, &mut local, now)?;
        host.route_map_children(0, &mut local);
        assert_eq!(host.instances[0].dead, now == 902);
        if now == 902 {
            assert!(host.take_messages().iter().any(|p| p.opcode == dnf_protocol::peer::DESTROY_OBJECT));
            guest.receive_destroy([MAP_OBJECT_NETWORK, 8])?;
            guest.route_map_children(0, &mut remote);
        }
    }
    crate::particle_scene::ParticleScene::default().advance(&a, &mut local, 902)?;
    let messages = local.take_messages();
    let msg = messages.iter().find(|m| m.opcode == CREATE_PASSIVE_OBJECT).context("missing pool")?;
    let mut p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
    assert_eq!(p.index, 1031);
    p.position[0] += 1;
    assert!(!remote.awaits_child(&p));
    p.position[0] -= 1;
    assert!(remote.receive_child(&a, &p, 902)?);
    assert!(!remote.receive_child(&a, &p, 902)?);
    for w in [&mut local, &mut remote] {
        let mut contact = FieldContact::default();
        for now in [902, 10901, 10902, 10951] {
            w.advance(now, [0; 3], true)?;
            contact.scan_swamp(w, foot, true, now);
            assert_eq!(contact.status_changes().len(), if now < 10951 {2} else {0});
            assert!(contact.swamp_request(false, true, 0, now).is_none());
        }
        assert_eq!(w.instances[0].width, Some([0, 0]));
    }
    local.advance(13000, [0; 3], true)?;
    assert!(!local.instances.iter().any(|o| !o.dead));
    Ok(())
}

/// 检查每个出生器的延时、首次选择、重复包、占用期间禁生和吸收后重新计时。
#[test]
fn generators() -> Result<()> {
    let a = archive()?;
    for (idx, period, first) in [
        (4600, 15000, 2600),
        (4613, 45000, 0),
        (4650, 5000, 2951),
        (4651, 20000, 2957),
        (4652, 20000, 2954),
    ] {
        let mut host = field(&a, idx, false)?;
        let mut guest = field(&a, idx, true)?;
        let mut local = ObjectWorld::default();
        let mut remote = ObjectWorld::default();
        local.install_scene([0x111, 11], false, Arc::from([]));
        remote.install_scene([0x111, 11], true, Arc::from([]));
        for now in [period - 5000, period - 1, period, period * 2] {
            host.advance(now, [0; 3], true)?;
            host.update_devices(&a, 0, &mut local, now)?;
            host.route_map_children(0, &mut local);
            crate::particle_scene::ParticleScene::default().advance(&a, &mut local, now)?;
            let alerts = host
                .take_messages()
                .into_iter()
                .filter(|m| m.opcode == SET_STATE)
                .collect::<Vec<_>>();
            assert_eq!(
                alerts.len(),
                usize::from(idx >= 4650 && now == period - 5000)
            );
            for m in alerts {
                guest.receive_object_state(&SetStatePacket::decode_body(&m.body)?, now)?;
            }
            let messages = local
                .take_messages()
                .into_iter()
                .filter(|m| m.opcode == CREATE_PASSIVE_OBJECT)
                .collect::<Vec<_>>();
            assert_eq!(messages.len(), usize::from(now == period), "{idx} at {now}");
            for msg in messages {
                let mut p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                if first != 0 {
                    assert_eq!(p.index, first);
                } else {
                    assert_eq!(host.instances[0].fairy_choices()?.len(), 42);
                }
                p.position[0] += 1;
                assert_eq!(
                    guest.receive_factory_child(&a, &p, &mut remote, now)?,
                    Some(false)
                );
                p.position[0] -= 1;
                assert_eq!(
                    guest.receive_factory_child(&a, &p, &mut remote, now)?,
                    Some(true)
                );
                assert_eq!(
                    guest.receive_factory_child(&a, &p, &mut remote, now)?,
                    Some(false)
                );
                assert_eq!(
                    local.instances[0].position(),
                    remote.instances[0].position()
                );
            }
        }
        let o = &mut local.instances[0];
        assert!(o.absorb_fairy(period * 2)?.is_some());
        assert!(o.absorb_fairy(period * 2)?.is_none());
        for now in [period * 2, period * 3 - 1, period * 3] {
            host.update_devices(&a, 0, &mut local, now)?;
            host.route_map_children(0, &mut local);
            assert_eq!(
                local
                    .outputs
                    .iter()
                    .any(|v| matches!(v.3, Command::Create(_))),
                now == period * 3
            );
        }
    }
    Ok(())
}

/// 雪预警的 24 字节声明与第二个 15 必须指向同一坐标，子对象保留场地归属。
#[test]
fn snow_warning() -> Result<()> {
    let a = archive()?;
    for index in [48046, 48047] {
        snow_warning_pair(&a, index)?;
    }
    Ok(())
}

/// 6BCC30 两份管理者的参数和双端回放相同，差异只在每轮抽取的位置数量。
fn snow_warning_pair(a: &Archive, index: u32) -> Result<()> {
    let mut host = field(a, index, false)?;
    let guest = field(a, index, true)?;
    let mut actor = ObjectWorld::default();
    let mut other = ObjectWorld::default();
    actor.install_scene([0x111, 11], false, Arc::from([]));
    other.install_scene([0x111, 11], true, Arc::from([]));
    let o = &mut host.instances[0];
    let mut mob = o.candidate();
    mob.key = Key::Monster([0xf007, 1]);
    mob.kind = Kind::Monster(1);
    mob.alive = true;
    mob.position = [300, 190, 0];
    let mut apc = mob;
    apc.kind = Kind::Apc;
    apc.key = Key::Character([0x111, 29000]);
    apc.position[0] = 450;
    let mut dead = mob;
    dead.alive = false;
    let mut marker = apc;
    marker.key = Key::Summon(2);
    o.scene = Arc::from([mob, marker, apc, dead]);
    let mut targets = choose_snow_targets(&o.scene, None, 4, &mut 0);
    targets.sort();
    assert_eq!(targets, [mob.position, apc.position]);
    o.drop_snow([300, 190, 400]);
    host.route_map_children(0, &mut actor);
    crate::particle_scene::ParticleScene::default().advance(a, &mut actor, 1)?;
    let msg = actor
        .take_messages()
        .into_iter()
        .find(|m| m.opcode == CREATE_PASSIVE_OBJECT)
        .context("missing marker")?;
    let mut p = StationaryObjectPacket::<24>::decode_body(&msg.body)?;
    p.parameter = 1;
    assert!(!guest.receive_snow_warning(a, &p, &mut other, 1)?);
    p.parameter = 2;
    assert!(guest.receive_snow_warning(a, &p, &mut other, 1)?);
    assert!(!guest.receive_snow_warning(a, &p, &mut other, 1)?);
    for now in (41..5000).step_by(40) {
        actor.advance(now, [0; 3], true)?;
        other.advance(now, [0; 3], true)?;
        for m in actor
            .take_messages()
            .into_iter()
            .filter(|m| m.opcode == CREATE_PASSIVE_OBJECT)
        {
            let child = WarningChild::decode(&m.body)?;
            assert!(other.receive_warning_child(&child, now)?);
            assert!(!other.receive_warning_child(&child, now)?);
            for w in [&mut actor, &mut other] {
                let o = w
                    .instances
                    .iter()
                    .find(|o| o.definition.index == 48045)
                    .context("missing snow")?;
                assert_eq!(o.position(), [300, 190, 400]);
                assert!(o.device_attack());
                w.advance(now + 440, [0; 3], true)?;
                // ADB2A0 对未暂停的动画先清帧，下一次 ADA970 才安装帧 1。
                w.advance(now + 441, [0; 3], true)?;
                let o = w
                    .instances
                    .iter()
                    .find(|o| o.definition.index == 48045)
                    .context("snow expired early")?;
                assert_eq!(o.position()[2], 0);
                assert_eq!(o.animation.as_ref().unwrap().frame, Some(1));
                assert_eq!(o.attack_boxes(), vec![[-20, -17, 0, 64, 34, 68]]);
            }
            return Ok(());
        }
    }
    anyhow::bail!("warning never produced child")
}

/// 风向决定宝石左右，原状态一在客端必须造成相同的局部破坏。地刺按受体共享间隔。
#[test]
fn wind_and_needle() -> Result<()> {
    let a = archive()?;
    for id in [269, 1020] {
        let mut host = field(&a, id, false)?;
        let mut guest = field(&a, id, true)?;
        for w in [&mut host, &mut guest] {
            let o = &mut w.instances[0];
            let mut target = o.candidate();
            target.kind = Kind::Character(0);
            target.network = Some([0x111, 11]);
            target.key = Key::Character([0x111, 11]);
            target.position = [if id == 269 { 360 } else { 240 }, 195, 0];
            let mut apc = target;
            apc.kind = Kind::Apc;
            apc.network = Some([0x111, 29000]);
            apc.key = Key::Character(apc.network.unwrap());
            let mut mob = target;
            mob.kind = Kind::Monster(1);
            mob.network = Some([0xf007, 1]);
            mob.key = Key::Monster(mob.network.unwrap());
            let mut marker = apc;
            marker.key = Key::Summon(1);
            marker.network = Some([0x111, 29001]);
            o.scene = Arc::from([target, apc, mob, marker]);
            o.wind_scan(250)?;
            assert!(!o.stage.device.active);
            o.wind_scan(251)?;
            assert!(o.stage.device.active);
            assert!(o.stage.device.targets.contains(&[0x111, 11]));
            assert!(o.stage.device.targets.contains(&[0x111, 29000]));
            assert_eq!(o.stage.device.targets.len(), 2);
        }
        for (n, x) in [270, 270, 330].into_iter().enumerate() {
            host.instances[0].damage_contact_from(None, 500, [x, 190, 0], false, 300)?;
            for m in host
                .take_messages()
                .into_iter()
                .filter(|m| m.opcode == SET_STATE)
            {
                guest.receive_object_state(&SetStatePacket::decode_body(&m.body)?, 300)?;
            }
            for w in [&host, &guest] {
                let o = &w.instances[0];
                assert_eq!(o.stage.device.active, n != 2);
                assert_eq!(o.damage_box_enabled, n != 2);
                assert_eq!(
                    o.stage.field.gems.iter().filter(|v| **v > 0).count(),
                    usize::from(n != 2)
                );
                assert!(!o.dead);
            }
        }
    }
    let mut one = FieldContact::default();
    assert!(one.needle_contact(100));
    assert!(!one.needle_contact(2100));
    assert!(FieldContact::default().needle_contact(2100));
    assert!(one.needle_contact(2101));
    Ok(())
}

/// 用原 OBJ 逐个验证死亡竞赛附加能力、上限和过期，不在测试中替换等级表。
#[test]
fn deathmatch_fairies() -> Result<()> {
    let a = archive()?;
    let rules = crate::combat::damage::DamageRules::load(&a)?;
    for id in 2950..=2959 {
        let def = ObjectDefinition::load(&a, id)?;
        let f = fairy::Fairy::from_index(id).unwrap();
        let fairy::Effect::Deathmatch(index, data) = f.effect(&def.document.int_data)? else {
            panic!()
        };
        let mut effects = crate::character::equipment_effects::EquipmentEffects::default();
        assert!(f.accepts(&effects, 0));
        if id == 2950 {
            assert_eq!(data[0], 30);
            continue;
        }
        for _ in 0..25 {
            effects.deathmatch_changes(index, &data, &rules, 0)?;
        }
        assert_eq!(
            effects.fairy_changes.len(),
            match id {
                2953 | 2954 => 6,
                2958 => 40,
                2959 => 14,
                2957 => 94,
                _ => 20,
            }
        );
        assert!(!f.accepts(&effects, 1));
        // 635F20 上限检查位于占用位写入之前。满层者不能挡住下一名合法角色。
        let mut instance = field(&a, id, false)?;
        let o = &mut instance.instances[0];
        assert!(o.claim_fairy(Kind::Character(0), &effects, 1)?.is_none());
        let other = Default::default();
        assert!(o.claim_fairy(Kind::Apc, &other, 1)?.is_none());
        assert!(o.claim_fairy(Kind::Monster(1), &other, 1)?.is_none());
        assert!(!o.dead && o.attack_enabled);
        assert!(o.claim_fairy(Kind::Character(7), &other, 1)?.is_some());
        assert!(o.dead && !o.attack_enabled);
        assert!(o.claim_fairy(Kind::Character(1), &other, 1)?.is_none());
        assert!(f.accepts(&effects, effects.fairy_changes[0].1));
    }
    Ok(())
}

/// 只在测试声明中将触发率置为必出，核对严格间隔、战斗开关、去重和每轮限额。
#[test]
fn ridge_snow_limits() -> Result<()> {
    let pvf = archive()?;
    for (index, maximum) in [(48046, 3), (48047, 4)] {
        let mut w = field(&pvf, index, false)?;
        let o = &mut w.instances[0];
        assert_eq!(o.definition.document.int_data, [1000, 300, 100, maximum]);
        Arc::get_mut(&mut o.definition).unwrap().document.int_data[1] = 10000;
        let scene = (0..5).map(|n| {
            let mut c = o.candidate();
            c.key = Key::Monster([0xf007, n]);
            c.kind = Kind::Monster(1);
            c.position = [100 + 20 * i32::from(n), 200, 0];
            c.alive = true;
            c
        }).collect::<Vec<_>>();
        w.install_map_control(scene.into(), false);
        let mut actor = ObjectWorld::default();
        for (time, clear, count) in [(1000, false, 0), (1001, true, 0),
                                       (2001, false, 0), (2002, false, maximum)] {
            w.map_cleared = clear;
            w.advance(time, [0; 3], true)?;
            w.update_devices(&pvf, 0, &mut actor, time)?;
            w.route_map_children(0, &mut actor);
            assert_eq!(w.instances[0].stage.hits, count);
        }
        assert_eq!(actor.outputs.len(), maximum as usize);
        w.instances[0].stage.hits = 100;
        w.update_devices(&pvf, 0, &mut actor, 3003)?;
        assert_eq!(w.instances[0].stage.hits, 100);
    }
    Ok(())
}
