//! 标记球、跟随和献祭复用正常的 05、15、角色附加与怪物退场路径。
use super::summoner::{actor, press};
use super::*;
use crate::{
    action::Key,
    character::{StateRequest, movement::MovementDirection},
};
use dnf_protocol::peer::{ParticleMovement, PassiveObjectPacket, StationaryObjectPacket};

/// 使用独立执行 7407DD 的八项入参，确保观察端和发动端读取相同的状态。
fn cast(p: &mut PlayerCharacter, id: i32) -> Result<()> {
    let proof: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../../../../../docs/pvf-script/evidence/summoner-support.json"
    ))?;
    let row = proof["casts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["skill"] == id && r["prepare"] == 0 && r["state"] == 0)
        .context("missing native cast")?;
    let args = serde_json::from_value::<Vec<i32>>(row["output"]["arguments"].clone())?;
    for arguments in [args, vec![1, 0]] {
        p.receive_state(&StateRequest {
            state: CharacterState::Casting,
            arguments,
            priority: 1,
            sent: true,
        })?;
    }
    Ok(())
}

/// 73ED0C 的开关只在回站立时结算，第二段是显式关闭。
fn follow(p: &mut PlayerCharacter, open: bool) -> Result<()> {
    for (state, arguments) in [
        (CharacterState::Buff, vec![30, i32::from(open)]),
        (CharacterState::Standing, vec![]),
    ] {
        p.receive_state(&StateRequest {
            state,
            arguments,
            priority: 1,
            sent: true,
        })?;
    }
    Ok(())
}

/// 快捷键进入技能使用与设置状态，含狂化的无色小晶块检查。
#[test]
fn summoner_support_inputs() -> Result<()> {
    let (pvf, _, _, _) = placement_fixture(7106, 0, 60)?;
    for id in [30, 49, 50, 81] {
        let mut p = actor(&pvf, &[[id as u8, 1]], false)?;
        let before = p.usage.mp.value;
        press(&mut p, id)?;
        let q = p
            .runtime
            .pending_request()
            .with_context(|| format!("missing request for {id}"))?;
        if id == 30 {
            assert_eq!(q.arguments, [30, 1]);
        } else {
            assert_eq!(q.state, CharacterState::Casting);
            assert_eq!(q.arguments[2], id);
            assert_eq!(q.arguments.len(), 8);
        }
        assert!(p.usage.mp.value < before, "skill {id}");
        let items = p.skill_environment.inventory.take_request();
        if matches!(id, 49 | 81) {
            let stack = &items.context("missing cube request")?[0];
            assert_eq!(
                (stack.id, stack.amount),
                (3037, if id == 49 { 1 } else { 2 })
            );
        } else {
            assert!(items.is_none());
        }
    }
    Ok(())
}

/// 两个方向各发送一次 23018，首次 STUCK 不消耗标记，相同物件不能重复附着；定时单击拒绝重复包。
#[test]
fn summoner_support_mark_peer() -> Result<()> {
    let (pvf, _, _, _) = placement_fixture(7106, 0, 60)?;
    for right in [false, true] {
        let mut a = actor(&pvf, &[[50, 1]], false)?;
        let mut b = actor(&pvf, &[[50, 1]], true)?;
        for p in [&mut a, &mut b] {
            p.runtime.resources.facing = if right {
                MovementDirection::Right
            } else {
                MovementDirection::Left
            };
            cast(p, 50)?;
        }
        let mut messages = Vec::new();
        a.objects.publish_creations(0, &mut messages)?;
        assert_eq!(messages.len(), 1);
        let packet = PassiveObjectPacket::<ParticleMovement>::decode_particle(&messages[0].body)?;
        assert_eq!(packet.index, 23018);
        assert_eq!(
            packet.motion.position,
            [321 + if right { 44 } else { -44 }, 230, 60]
        );
        assert_eq!(packet.motion.life, 450);
        let mut bad = packet.clone();
        bad.motion.life += 1;
        assert!(!b.receive_mage_moving(bad, 0, 0)?);
        assert!(b.receive_mage_moving(packet.clone(), 0, 0)?);
        assert!(!b.receive_mage_moving(packet, 0, 0)?);
        let target = [0x222, 121];
        for p in [&mut a, &mut b] {
            p.target_it_contact(0, Key::Monster(target), true, 80)?;
            assert!(p.summoner_orders().0.is_none());
            p.target_it_contact(0, Key::Monster(target), false, 80)?;
            p.target_it_contact(0, Key::Monster([0x222, 122]), false, 80)?;
            assert_eq!(p.summoner_orders().0.unwrap().target, Key::Monster(target));
        }
        messages.clear();
        for now in [0, 0, 999, 5000] {
            a.mark_attack(target, [370, 230, 20], None, now)?;
        }
        a.objects.publish_creations(0, &mut messages)?;
        assert_eq!(messages.len(), 1);
        let q = StationaryObjectPacket::<25>::decode_body(&messages[0].body)?;
        assert_eq!(q.index, 48011);
        assert_eq!(q.data[21..], 100f32.to_le_bytes());
        assert!(b.receive_mage_stationary_body(&messages[0].body, 0, 1000)?);
        assert!(!b.receive_mage_stationary_body(&messages[0].body, 0, 1000)?);
        let local = a.objects.instances.last_mut().unwrap();
        let remote = b.objects.instances.last_mut().unwrap();
        let (bounds, flags) = local
            .take_native_contact_for(Key::Monster(target))
            .context("missing native 48011")?;
        assert_eq!(flags, [1, 1]);
        assert!(
            local
                .take_native_contact_for(Key::Monster(target))
                .is_none()
        );
        let (contact_x_bits, contact_remaining) =
            crate::combat::hit_dispatch::quantize_hit_contact(bounds);
        let mut hit = dnf_protocol::peer::HitPacket {
            attacker: q.identity,
            target: [0x222, 122],
            contact_x_bits,
            contact_remaining,
            stuck: false,
            random_seed: 0,
        };
        assert!(!remote.accept_single_contact(&hit));
        hit.target = target;
        assert!(remote.accept_single_contact(&hit));
        assert!(!remote.accept_single_contact(&hit));
        local.finish_native_contact_attempt()?;
        b.objects.receive_destroy(q.identity)?;
        // 叠第四层时淘汰最早一层；同一召唤物接触只发一份带三层倍率的定点 15。
        for p in [&mut a, &mut b] {
            for t in [1100, 1200, 1300] {
                p.runtime.resources.now_ms = t;
                p.install_target_it(Key::Monster(target), [370, 230, 20], 80)?;
            }
        }
        messages.clear();
        a.mark_attack(target, [370, 230, 20], Some(bounds), 1300)?;
        a.objects.publish_creations(0, &mut messages)?;
        assert_eq!(messages.len(), 1);
        let added = StationaryObjectPacket::<25>::decode_body(&messages[0].body)?;
        assert_eq!(added.data[21..], 300f32.to_le_bytes());
        assert!(b.receive_mage_stationary_body(&messages[0].body, 0, 1300)?);
    }
    Ok(())
}

/// 11 挂印记，怪物控制者改为 22。15 由 22 发送，攻击属性取 11，13 在 11 的房间使用同一接触框。
#[test]
fn summoner_support_cross_mark() -> Result<()> {
    let (pvf, _, mut host, party) = placement_fixture(7106, 0, 60)?;
    let (_, _, mut peer, other) = placement_fixture(7106, 0, 60)?;
    host.install_control(11, Some(party), 0);
    peer.install_control(22, Some(other), 0);
    let mut a = actor(&pvf, &[[50, 1]], false)?;
    let mut b = actor(&pvf, &[[50, 1]], true)?;
    let mut viewer = actor(&pvf, &[], false)?;
    viewer.runtime.network_identity = Some([0x111, 22]);
    let target = host.monsters[0].identity();
    let pos = host.monsters[0].position();
    for (world, caster) in [(&mut host, &mut a), (&mut peer, &mut b)] {
        assert_eq!(world.monsters[0].identity(), target);
        world.monsters[0].set_master(Some(22), 0);
        caster.install_target_it(Key::Monster(target), pos, 80)?;
        caster.runtime.resources.now_ms = 0;
    }
    a.advance_mark_timer(0);
    let mut mark = b
        .take_mark_contact(target, pos, None, 0)
        .context("missing timer")?;
    mark.assign(1, &mut viewer.objects)?;
    let wire = StationaryObjectPacket::<25>::decode_body(&mark.message().body)?;
    assert_eq!(wire.identity[0], dnf_protocol::peer::passive_network(1));
    assert_eq!(wire.owner, a.runtime.network_identity);
    let mut forged = wire.clone();
    forged.data[19] ^= 1;
    assert!(a.validate_mark_contact(forged)?.is_none());
    let received = a
        .validate_mark_contact(wire)?
        .context("rejected valid 48011")?;
    let hit = peer
        .immediate_mark(&pvf, &mut b, &mark, None, Some(&viewer))?
        .context("missing 13")?;
    assert!(received.matches(&hit));
    let mut bad = hit.clone();
    bad.contact_x_bits ^= 1;
    assert!(
        host.immediate_mark(&pvf, &mut a, &received, Some(bad), None)?
            .is_none()
    );
    assert!(
        host.immediate_mark(&pvf, &mut a, &received, Some(hit), None)?
            .is_some()
    );
    // 5D9BC6 比 4A8E70 先执行。中途换席时立即接管既有时钟，叠层时才重新起算。
    host.monsters[0].set_master(Some(11), 999);
    assert!(a.take_mark_contact(target, pos, None, 999).is_none());
    for (now, due) in [
        (1000, true),
        (1000, false),
        (3300, true),
        (3300, true),
        (3300, false),
    ] {
        assert_eq!(a.take_mark_contact(target, pos, None, now).is_some(), due);
    }
    a.runtime.resources.now_ms = 3400;
    a.install_target_it(Key::Monster(target), pos, 80)?;
    assert!(a.take_mark_contact(target, pos, None, 3400).is_some());
    assert!(a.take_mark_contact(target, pos, None, 4399).is_none());
    assert!(a.take_mark_contact(target, pos, None, 4400).is_some());
    Ok(())
}

/// 决斗场受体由另一席控制，先让真实球体消费角色命中回调，再校验 48011 的二次接触与 14。
#[test]
fn summoner_support_duel_mark() -> Result<()> {
    use crate::{
        character::active_status::StatusAttack,
        combat::character_hit::{receive_attack_hit, receive_status_hit},
    };
    let (pvf, _, battle, _) = placement_fixture(7106, 0, 60)?;
    let table = std::sync::Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&pvf.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    let mut caster = actor(&pvf, &[[50, 1]], false)?;
    let mut target = actor(&pvf, &[], false)?;
    let id = [0x111, 22];
    target.runtime.network_identity = Some(id);
    target.objects.install_scene(id, false, [].into());
    target.skill_environment.network_identity = Some(id);
    for (team, p) in [(1, &mut caster), (2, &mut target)] {
        p.install_pvp_skills(&pvf, &table, &[])?;
        p.runtime.pvp_group = Some(team);
        p.runtime.regeneration_scene.pvp_elapsed_ms = Some(0);
        p.revive(1)?;
        p.runtime.resources.motions.advance(0)?;
    }
    cast(&mut caster, 50)?;
    let mut messages = Vec::new();
    caster.objects.publish_creations(0, &mut messages)?;
    let mut ball = caster.objects.instances.pop().context("missing 23018")?;
    let pos = target.runtime.position();
    let contact = crate::collision::CollisionBox {
        origin: pos.map(|v| v as f32),
        size: [0.; 3],
    };
    let (contact_x_bits, contact_remaining) =
        crate::combat::hit_dispatch::quantize_hit_contact(contact);
    let mut hit = dnf_protocol::peer::HitPacket {
        attacker: ball.local_identity(),
        target: id,
        contact_x_bits,
        contact_remaining,
        stuck: false,
        random_seed: 0,
    };
    assert!(
        receive_attack_hit(
            &hit,
            &mut caster,
            &mut target,
            &battle.rules,
            Some(&mut ball)
        )?
        .received
    );
    assert_eq!(caster.mark_target(), Some(Key::Character(id)));
    caster.runtime.controlling = false;
    let interval = caster.runtime.skills.skills[&50].level_data(1, 1, None);
    let mut mark = caster
        .take_mark_contact(id, pos, None, interval)
        .context("missing duel 48011")?;
    mark.assign(1, &mut target.objects)?;
    let mut packet = mark.status();
    let mut object = StatusAttack::create(&pvf, &mut target.objects, &mut packet, None, interval)?;
    mark.bind_character(&mut object)?;
    hit.attacker = packet.identity;
    assert!(mark.matches(&hit));
    let result = receive_status_hit(
        &hit,
        Some(&mut caster),
        &mut target,
        &battle.rules,
        &mut object,
    )?;
    assert!(result.received);
    let report = result.report.context("missing mark damage report")?;
    assert_eq!((report.attacker, report.target), (hit.attacker, id));
    assert!(report.applied > 0);
    Ok(())
}

/// 22 控制 11 的四只下级精灵。状态 21 先于 15，预警结束后仍沿 22 的编号池发落雷再发 17。
#[test]
fn summoner_support_cross_sacrifice() -> Result<()> {
    cross_sacrifice(0)
}

/// 禁止的牺牲 8 件与 9 件只差魔杖。精灵控制者没有穿套装，必须读施法者的修正。
#[test]
fn summoner_support_wisp_equipment() -> Result<()> {
    cross_sacrifice(8)?;
    cross_sacrifice(9)
}

/// 从精灵状态、预警附加区一直检查到两端的落雷攻击槽。
fn cross_sacrifice(pieces: usize) -> Result<()> {
    use dnf_protocol::peer::{
        CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket, PassiveObjectHeader, SET_STATE,
        SetStatePacket, WarningChild, passive_network,
    };
    let (pvf, room, mut host, party) = placement_fixture(7106, 0, 60)?;
    let (_, _, mut peer, other) = placement_fixture(7106, 0, 60)?;
    host.install_control(11, Some(party), 0);
    peer.install_control(22, Some(other), 0);
    let skills = [49, 51, 52, 53, 54].map(|id| [id, 1]);
    let mut owner = actor(&pvf, &skills, false)?;
    let mut mirror = actor(&pvf, &skills, true)?;
    if pieces != 0 {
        let members = [
            420527, 410527, 400527, 280168, 340168, 160168, 220168, 100168, 690059,
        ];
        let catalog = dnf_pvf::equipment::Catalog::load_runtime(&pvf)?;
        let gear = crate::character::equipment::EquipmentRules::load(&pvf)?.test_gear(
            &pvf,
            &catalog,
            3,
            &members[..pieces],
        )?;
        for caster in [&mut owner, &mut mirror] {
            gear.install_modifiers(&mut caster.skill_environment.modifier);
        }
    }
    let expected_level = if pieces == 9 { 42 } else { 40 };
    let mut control = actor(&pvf, &[], false)?;
    control.runtime.network_identity = Some([0x111, 22]);
    control.objects.install_scene([0x111, 22], false, [].into());
    for world in [&mut host, &mut peer] {
        world.monsters[0].position = [546., 230., 0.];
        // 原循环依受体对象逐个发预警，两个敌方位置完全相同也要各有一枚。
        let target = &world.monsters[0];
        let stacked = target.spawn_copy([0x300, 200], target.position(), target.team(), 0)?;
        world.monsters.push(stacked);
        for slot in 0..4 {
            let mut spirit =
                world.monsters[0].spawn_copy([0x300, 100 + slot], [521, 230, 0], 0, 0)?;
            spirit.info.monster_index = 60006 + slot;
            spirit.summon.as_mut().unwrap().source = owner.runtime.network_identity;
            spirit.set_master(Some(22), 0);
            world.monsters.push(spirit);
        }
    }
    cast(&mut owner, 49)?;
    cast(&mut mirror, 49)?;
    host.deliver_area_changes(std::iter::once(&mut owner))?;
    peer.deliver_area_changes([&mut control, &mut mirror].into_iter())?;
    let mut states = 0;
    let mut indices = vec![];
    for message in std::mem::take(&mut peer.summons.created) {
        if message.opcode == SET_STATE {
            let p = SetStatePacket::decode_body(&message.body)?;
            assert_eq!(p.state, 21);
            assert!(host.receive_object(22, ObjectMessage::State(p), &room.collision)?);
            states += 1;
            continue;
        }
        assert_eq!(message.opcode, CREATE_PASSIVE_OBJECT);
        let header = PassiveObjectHeader::decode(&message.body)?;
        if header.index == 48012 {
            let warning = StationaryObjectPacket::<41>::decode_body(&message.body)?;
            // 24 字节预警头、零标记、感电概率后是原 829FB8 读取的等级。
            assert_eq!(warning.data[29..33], (expected_level as f32).to_le_bytes());
        }
        assert_eq!(header.identity[0], passive_network(1));
        assert_eq!(header.owner, owner.runtime.network_identity);
        assert!(!host.receive_sacrifice_creation(11, &mut owner, &message.body)?);
        assert!(host.receive_sacrifice_creation(22, &mut owner, &message.body)?);
        assert!(!host.receive_sacrifice_creation(22, &mut owner, &message.body)?);
        indices.push(header.index);
    }
    assert_eq!(states, 4);
    assert_eq!(indices.iter().filter(|&&n| n == 30552).count(), 8);
    assert_eq!(indices.iter().filter(|&&n| n == 48012).count(), 2);
    for index in [30550, 30551, 48012] {
        assert!(indices.contains(&index), "missing {index}");
    }
    host.deliver_area_changes(std::iter::once(&mut owner))?;
    for (caster, remote) in [(&mut owner, false), (&mut mirror, true)] {
        caster.objects.install_scene([0x111, 11], remote, [].into());
        assert!(
            caster
                .objects
                .instances
                .iter()
                .all(|o| o.locally_controlled() == remote)
        );
        assert_eq!(caster.objects.instances.len(), indices.len());
    }
    let mut children = 0;
    for now in (0..=2000).step_by(40) {
        mirror
            .objects
            .advance(now, mirror.runtime.position(), true)?;
        owner.objects.advance(now, owner.runtime.position(), true)?;
        if now == 0 {
            // 6BC673、6BC6F9、6BC7A2 三个独立粒子源在两端都启动，只有中间一项乘技能比例。
            for caster in [&mirror, &owner] {
                let mut count = 0;
                for wave in caster
                    .objects
                    .instances
                    .iter()
                    .filter(|o| o.definition.index == 30552)
                {
                    let mut point = wave.position();
                    assert_eq!(wave.motion_emitters.len(), 3);
                    for (i, stream) in wave.motion_emitters.iter().enumerate() {
                        if i == 1 {
                            point[2] += 20;
                        }
                        assert_eq!(stream.point, point);
                        assert_eq!(stream.scale, if i == 1 { wave.body_scale() } else { 1. });
                    }
                    count += 1;
                }
                assert_eq!(count, 8);
            }
        }
        let mut sent = Vec::new();
        mirror
            .objects
            .publish_controlled_children(1, &mut control.objects, now, &mut sent)?;
        for message in sent {
            if message.opcode == DESTROY_OBJECT {
                let id = DestroyObjectPacket::decode_body(&message.body)?.0;
                assert_eq!(id[0], passive_network(1));
                owner.objects.consume_registered_object(id)?;
            } else {
                let p = WarningChild::decode(&message.body)?;
                assert!(owner.receive_source_warning_child(&p, now)?);
                for caster in [&mirror, &owner] {
                    let bolt = caster
                        .objects
                        .instances
                        .iter()
                        .rev()
                        .find(|o| o.definition.index == 23019)
                        .context("missing Wisp thunder")?;
                    let atk = bolt.attack.as_ref().context("missing Wisp attack")?;
                    assert_eq!(atk.active_status[0].level, expected_level);
                }
                assert!(!owner.receive_source_warning_child(&p, now)?);
                children += 1;
            }
        }
    }
    assert_eq!(children, indices.iter().filter(|&&n| n == 48012).count());
    Ok(())
}

/// 场景边界测试只替换直接归属与精灵编号，真实 MOB 生成由 summoner_circles_replay 覆盖。
#[test]
fn summoner_support_orders_and_sacrifice() -> Result<()> {
    let (pvf, _, mut world, party) = placement_fixture(7106, 0, 60)?;
    world.install_control(11, Some(party), 0);
    let skills = [30, 49, 51, 52, 53, 54, 81].map(|id| [id, 1]);
    let mut a = actor(&pvf, &skills, false)?;
    let mut b = actor(&pvf, &skills, true)?;
    let base = world.monsters.len();
    for (i, id) in [60006, 60007, 60008, 60009, 60009, 60020, 60007]
        .into_iter()
        .enumerate()
    {
        let x = if i == 4 { 800 } else { 521 };
        let mut m = world.monsters[0].spawn_copy([0x300, 100 + i as u16], [x, 230, 0], 0, 0)?;
        m.info.monster_index = id;
        m.summon.as_mut().unwrap().source = Some([0x111, if i == 6 { 22 } else { 11 }]);
        m.set_master(Some(11), 0);
        world.monsters.push(m);
    }
    follow(&mut a, true)?;
    world.advance_summoner_support(&mut a, &[], 0)?;
    let rows: Vec<_> = a.runtime.status_changes(0)
        .map(|(v, left, skill)| (v.kind, v.value, left, skill))
        .collect();
    assert_eq!(rows, [
        (5, 120., Some(20000), Some(30)),
        (32, 120., Some(20000), Some(30)),
        (3, 3., Some(20000), Some(30)),
    ]);
    assert_eq!(
        world.monsters[base].summoner_follow(0),
        a.runtime.network_identity
    );
    assert!(world.monsters[base + 6].summoner_follow(0).is_none());
    a.runtime.resources.now_ms = 1;
    let enemy = Key::Monster(world.monsters[0].identity());
    let mut attack = crate::attack::AttackInfo::default();
    attack.weapon_damage_apply = false;
    attack.damage = 0.;
    attack.absolute_damage = 0;
    attack.damage_reaction = 0;
    a.runtime.follow_defense(&attack, enemy);
    assert!(a.runtime.common_skills.follow_contact.is_none());
    attack.damage_reaction = 1;
    a.runtime.follow_defense(&attack, enemy);
    world.advance_summoner_support(&mut a, &[], 1)?;
    assert_eq!(world.monsters[base].control.target, Some(enemy));
    assert_eq!(world.monsters[base].behavior_bonus().0, 10);
    follow(&mut a, false)?;
    world.advance_summoner_support(&mut a, &[], 2)?;
    assert!(world.monsters[base].summoner_follow(2).is_none());
    cast(&mut a, 81)?;
    let before = world.monsters[base].hp;
    world.advance_summoner_support(&mut a, &[], 3)?;
    assert_eq!(world.monsters[base].equipment_value(0, 0), 100);
    // 关闭跟随后只剩狂化作用于本人召唤物，角色自己没有能力行。
    assert_eq!(a.runtime.status_changes(3).count(), 0);
    world.advance_summoner_support(&mut a, &[], 30001)?;
    assert_eq!(
        world.monsters[base].hp,
        (before as f32 - before as f32 * 10. * 0.01) as i32
    );
    assert_eq!(world.monsters[base].summoner_cooldown(30001), 10);
    assert_eq!(world.monsters[base].summoner_cooldown(50001), 0);
    a.runtime.resources.now_ms = 30001;
    cast(&mut a, 49)?;
    world.deliver_area_changes(std::iter::once(&mut a))?;
    assert!(world.monsters[base..base + 4].iter().all(|m| m.hp == 0));
    assert!(world.monsters[base + 4..].iter().all(|m| m.hp > 0));
    // 75150B 交给精灵控制端，保留两项等级与成对身份，接收端不重选本地敌方。
    let (_, room, mut peer, party) = placement_fixture(7106, 0, 60)?;
    peer.install_control(22, Some(party), 0);
    let start = peer.monsters.len();
    for source in &mut world.monsters[base..base + 4] {
        let state = source.take_sacrifice_state().context("missing state 21")?;
        assert!(source.take_sacrifice_state().is_none());
        assert_eq!(state.state, 21);
        assert_eq!(state.arguments[..2], [1, 1]);
        assert_eq!(state.arguments.len(), 3 + 2 * state.arguments[2] as usize);
        let mut other = peer.monsters[0].spawn_copy(source.identity(), [521, 230, 0], 0, 0)?;
        other.info.monster_index = source.info.monster_index;
        other.summon.as_mut().unwrap().source = b.runtime.network_identity;
        other.set_master(Some(11), 0);
        peer.monsters.push(other);
        let mut wrong = state.clone();
        wrong.arguments[2] += 1;
        assert!(!peer.receive_object(11, ObjectMessage::State(wrong), &room.collision)?);
        assert!(peer.receive_object(11, ObjectMessage::State(state.clone()), &room.collision)?);
        assert!(!peer.receive_object(11, ObjectMessage::State(state), &room.collision)?);
    }
    b.runtime.resources.now_ms = 30001;
    cast(&mut b, 49)?;
    peer.deliver_area_changes(std::iter::once(&mut b))?;
    assert!(peer.monsters[start..].iter().all(|m| m.hp == 0));
    assert!(b.objects.instances.is_empty());
    // 固定目标位置单独验证落雷预警，地图表的其它敌人允许自然进入索敌范围。
    a.sacrifice_attack(54, [521, 230, 0], true, &[[555, 230, 12]])?;
    let mut packets = Vec::new();
    a.objects.publish_creations(0, &mut packets)?;
    let mut angles = Vec::new();
    for msg in packets {
        if let Ok(p) = PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body) {
            assert_eq!(p.index, 30552);
            assert_eq!(p.data.len(), 14);
            angles.push(p.motion.rotation[0]);
            assert!(b.receive_mage_moving(p.clone(), 0, 30001)?);
            assert!(!b.receive_mage_moving(p, 0, 30001)?);
        } else {
            assert!(b.receive_mage_stationary_body(&msg.body, 0, 30001)?);
            assert!(!b.receive_mage_stationary_body(&msg.body, 0, 30001)?);
        }
    }
    assert_eq!(angles, [0, 45, 90, 135, 180, 225, 270, 315]);
    for id in [30550, 30551, 48012] {
        assert!(b.objects.instances.iter().any(|o| o.definition.index == id));
    }
    Ok(())
}
