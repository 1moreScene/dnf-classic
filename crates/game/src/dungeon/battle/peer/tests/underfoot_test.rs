//! 世界地图 11 的实际摆放、场地效果及玩家受击；与诺伊佩拉区域的用例分开。
use super::*;
use crate::{character::active_status::ActiveStatus, passive_object::ObjectDefinition};
use dnf_protocol::peer::MAP_OBJECT_NETWORK;
use std::collections::BTreeSet;

/// 火骑士的六次 STUCK 仍走完整目标回调；空来源爆炸跨端创建一次，并使用原三份标记 ANI。
#[test]
fn underfoot_fire_bomb_peer() -> Result<()> {
    let (pvf, _, mut host, group) = placement_fixture(4804, 0, 50)?;
    let (_, _, mut guest, _) = placement_fixture(4804, 0, 50)?;
    host.install_control(11, Some(group), 0);
    guest.install_control(22, Some(group), 0);
    let now = super::monster_audit::awaken_knight(&mut host.monsters[0])?;
    assert_eq!(
        super::monster_audit::awaken_knight(&mut guest.monsters[0])?,
        now
    );
    let mut a = actor(&pvf, 11, [300, 190, 0])?;
    let mut b = actor(&pvf, 11, [300, 190, 0])?;
    a.runtime.controlling = true;
    b.runtime.controlling = false;
    for n in 0..6 {
        for (battle, player, controller) in [(&mut host, &mut a, true), (&mut guest, &mut b, false)]
        {
            player.runtime.attack_enabled = true;
            player.runtime.resources.now_ms = now + n;
            player
                .runtime
                .resources
                .motions
                .hit_history
                .reset_for_attack();
            let packet = crate::global::network::SendHitObjectPacket(
                player,
                [0x111, 11],
                battle.monsters[0].identity(),
                CollisionBox {
                    origin: [300., 190., 50.],
                    size: [1.; 3],
                },
                true,
            );
            assert!(battle.monsters[0].receive_attack(
                player,
                &packet,
                controller,
                &battle.rules,
                &mut battle.effects,
                None
            )?);
            assert_eq!(
                player.fire_bomb.as_ref().unwrap().count(),
                if n == 5 { 0 } else { n as usize + 1 }
            );
        }
    }
    assert_eq!(
        a.objects
            .instances
            .iter()
            .filter(|o| o.definition.index == 40008)
            .count(),
        1
    );
    assert!(b.objects.instances.is_empty());
    let mut messages = vec![];
    a.objects.publish_creations(0, &mut messages)?;
    let p = messages
        .iter()
        .find_map(|m| {
            dnf_protocol::peer::StationaryObjectPacket::<0>::decode_body(&m.body)
                .ok()
                .filter(|p| p.index == 40008)
        })
        .context("missing fire bomb packet")?;
    assert_eq!(p.owner, None);
    assert_eq!(p.parameter, 99);
    assert!(b.receive_fire_bomb(&p, 0, now + 6)?);
    assert!(!b.receive_fire_bomb(&p, 0, now + 6)?);
    assert!(a.objects.instances[0].device_attack());
    assert!(b.objects.instances[0].device_attack());
    assert_eq!(
        a.objects.instances[0].attack.as_ref().unwrap().damage,
        b.objects.instances[0].attack.as_ref().unwrap().damage
    );
    Ok(())
}

/// 由实际六张 MAP 建房并逐帧更新，睡眠阶段不得出现自然攻击或借用默认待机提前受击。
#[test]
fn underfoot_knights_awake() -> Result<()> {
    for (room, index, level) in [
        (4801, 50065, 50),
        (4802, 50066, 50),
        (4803, 50067, 50),
        (4804, 50064, 50),
        (4805, 50068, 50),
        (4806, 711, 53),
    ] {
        let (pvf, room, mut battle, group) = placement_fixture(room, 0, level)?;
        battle.install_control(11, Some(group), 0);
        let mut p = actor(&pvf, 11, [40, 30, 0])?;
        p.runtime.controlling = true;
        let m = &battle.monsters[0];
        assert_eq!(m.info.monster_index, index);
        let delay = if index == 711 {
            m.data.idle.clip.duration_ms()
        } else {
            5000 + m.data.attack_motion.extra[&4].clip.duration_ms()
        };
        for now in (0..delay).step_by(50) {
            p.runtime.resources.now_ms = now;
            battle.update(&mut p, &room.collision, now, &[])?;
            assert!(
                !battle.monsters[0].knight.as_ref().unwrap().awake,
                "{index} {now}"
            );
            assert!(!battle.monsters[0].knight_grabbable(), "{index} {now}");
        }
        p.runtime.resources.now_ms = delay;
        battle.update(&mut p, &room.collision, delay, &[])?;
        assert!(
            battle.monsters[0].knight.as_ref().unwrap().awake,
            "{index} {delay}"
        );
        assert!(battle.monsters[0].motion_scale() >= 1.);
    }
    Ok(())
}

/// 绊线按原宽深触发六枚不同高度的 344，落石实际运动并创建 30389；重复更新不重复发射。
#[test]
fn underfoot_tripwire_children() -> Result<()> {
    let (pvf, room, _, _) = placement_fixture(7001, 0, 47)?;
    let maps = MapCatalog::load(&pvf)?;
    let (row, &[_, x, y, z]) = maps.maps[&7001]
        .map
        .passive_objects
        .iter()
        .enumerate()
        .find(|(_, a)| a[0] == 342)
        .context("missing wire")?;
    let mut world = ObjectWorld::default();
    world.install_map_control(Arc::from([]), false);
    world.create_stationary(
        ObjectDefinition::load(&pvf, 342)?.into(),
        [x, y, z],
        true,
        0,
        0,
        (MAP_OBJECT_NETWORK, Some(row.try_into()?)),
    )?;
    let mut p = actor(&pvf, 11, [x, y, 0])?;
    p.runtime.controlling = true;
    let mut target = world.instances[0].candidate();
    target.kind = crate::action::Kind::Character(0);
    target.key = crate::action::Key::Character([0x111, 11]);
    target.network = Some([0x111, 11]);
    target.team = Some(0);
    world.install_map_control(Arc::from([target]), false);
    world.update_devices(&pvf, 0, &mut p.objects, 0)?;
    world.route_map_children(0, &mut p.objects);
    p.particles.advance(&pvf, &mut p.objects, 0)?;
    assert_eq!(
        p.objects
            .instances
            .iter()
            .filter(|o| o.definition.index == 344)
            .count(),
        6
    );
    let mut heights = p
        .objects
        .instances
        .iter()
        .map(|o| o.position()[2])
        .collect::<Vec<_>>();
    heights.sort();
    assert_eq!(heights[0], 180);
    assert!(heights[1..].iter().all(|z| (680..1180).contains(z)));
    world.update_devices(&pvf, 0, &mut p.objects, 100)?;
    assert_eq!(p.objects.instances.len(), 6);
    let mut sparks = BTreeSet::new();
    for now in (0..=3000).step_by(20) {
        p.objects
            .advance_on_map(now, [0; 3], true, Some(&room.collision))?;
        p.particles.advance(&pvf, &mut p.objects, now)?;
        for o in &p.objects.instances {
            assert!(o.target_controlled_field() && o.attacks_field_target(0));
            if o.definition.index == 30389 {
                assert_eq!(o.position()[2], 0);
                sparks.insert(o.local_identity());
            }
        }
    }
    assert_eq!(sparks.len(), 6);
    assert!(p.objects.instances.is_empty());
    Ok(())
}

/// 使用原 OBJ、MAP 身份及两个重叠实例，禁止重复叠加沼泽属性。
fn magma(pvf: &Archive, point: [i32; 3], remote: bool) -> Result<ObjectWorld> {
    let mut world = ObjectWorld::default();
    world.install_map_control(Arc::from([]), remote);
    let definition = Arc::new(ObjectDefinition::load(pvf, 1056)?);
    for row in [8, 9] {
        world.create_stationary(
            definition.clone(),
            point,
            true,
            0,
            0,
            (MAP_OBJECT_NETWORK, Some(row)),
        )?;
    }
    Ok(world)
}

/// 普通副本不需要战场组号。静止严格超过一秒才发灼伤，离池后撤销减速和低跳。
#[test]
fn underfoot_magma_character() -> Result<()> {
    let (pvf, room, _, _) = placement_fixture(5001, 0, 45)?;
    let point = [300, 190, 0];
    let world = magma(&pvf, point, false)?;
    let mut actor = actor(&pvf, 11, point)?;
    actor.runtime.controlling = true;
    assert_eq!(actor.runtime.pvp_group, None);
    let mut field = crate::passive_object::breakable::FieldContact::default();
    for now in [0, 1000, 1001] {
        actor.runtime.resources.now_ms = now;
        let mut changes = Vec::new();
        field.advance(
            &world,
            &mut actor.runtime,
            &room.collision,
            &mut changes,
            true,
            now,
        )?;
        assert_eq!(
            changes
                .iter()
                .map(|c| (c.kind, c.value))
                .collect::<Vec<_>>(),
            vec![(11, -40.), (8, -40.)]
        );
        assert_eq!(
            actor.runtime.has_active_status(ActiveStatus::Burn),
            now > 1000
        );
    }
    actor.runtime.physics.axes[0].position += 1000.;
    let mut changes = Vec::new();
    field.advance(
        &world,
        &mut actor.runtime,
        &room.collision,
        &mut changes,
        true,
        1051,
    )?;
    assert!(changes.is_empty());
    Ok(())
}

/// 原地图盗尸者也受岩浆影响；CNBurningHela 使用自己的排除回调，不按阵营统一免疫。
#[test]
fn underfoot_magma_monsters() -> Result<()> {
    let (pvf, room, mut host, group) = placement_fixture(5001, 0, 45)?;
    let (_, _, mut extra, _) = placement_fixture(5004, 3, 46)?;
    assert_eq!(extra.monsters[0].info.monster_index, 50033);
    let mut hela = extra.monsters.remove(0);
    hela.info.monster_unique_id += 1;
    host.monsters.push(hela);
    host.install_control(11, Some(group), 0);
    let point = [300, 190, 0];
    for m in &mut host.monsters {
        m.position = point.map(|v| v as f32);
    }
    let world = magma(&pvf, point, false)?;
    let mut player = actor(&pvf, 11, point)?;
    let mut changes = Vec::new();
    host.advance_summon_fields(
        &world,
        &room.collision,
        &mut player,
        &mut changes,
        true,
        true,
        0,
    )?;
    assert_eq!(
        changes
            .iter()
            .map(|(id, c)| (*id, c.kind, c.value))
            .collect::<Vec<_>>(),
        vec![
            (host.monsters[0].identity(), 11, -20.),
            (host.monsters[0].identity(), 8, -20.)
        ]
    );
    assert!(player.runtime.pvp_group.is_none());
    Ok(())
}

/// 有本体攻击的实际摆放怪物使用原攻击帧与玩家受击框判交，核对两朝向扣血和同次攻击去重。
#[test]
fn underfoot_hit_feedback() -> Result<()> {
    for (map, row, level, index) in [
        (4801, 0, 50, 50065),
        (4802, 0, 50, 50066),
        (4804, 0, 50, 50064),
        (4805, 0, 50, 50068),
        (4806, 0, 53, 711),
        (5001, 0, 45, 400),
        (5002, 0, 46, 405),
        (5003, 0, 46, 407),
        (5003, 2, 48, 50031),
        (5004, 3, 46, 50033),
        (5006, 3, 48, 50030),
        (5007, 0, 46, 601),
        (5007, 4, 46, 50069),
        (5012, 7, 48, 50032),
        (5013, 0, 49, 760),
        (5013, 1, 49, 761),
        (5013, 2, 49, 762),
        (6601, 0, 54, 409),
        (6604, 0, 54, 1094),
        (6606, 4, 54, 413),
        (6607, 0, 54, 1095),
        (6607, 5, 54, 50090),
        (6613, 3, 54, 50091),
        (6615, 4, 54, 1081),
        (7001, 1, 47, 600),
        (7001, 2, 47, 602),
        (7001, 4, 47, 603),
        (7003, 2, 47, 606),
        (7004, 5, 47, 605),
        (7006, 4, 47, 604),
        (7007, 5, 47, 50096),
        (7015, 8, 47, 50098),
    ] {
        for right in [false, true] {
            let (pvf, room, mut battle, _) = placement_fixture(map, row, level)?;
            battle.install_control(11, None, 0);
            let m = &mut battle.monsters[0];
            let now = super::monster_audit::awaken_knight(m)?;
            assert_eq!(m.info.monster_index, index);
            let (slot, frame, b) = m
                .data
                .skills
                .iter()
                .enumerate()
                .find_map(|(slot, skill)| {
                    skill
                        .motion
                        .clip
                        .frames
                        .iter()
                        .enumerate()
                        .find_map(|(frame, body)| {
                            let attack = skill.attack_at(&skill.motion, frame)?;
                            (attack.attack_enemy
                                && (attack.damage > 0. || attack.weapon_damage_apply))
                                .then(|| body.attack_boxes.first().map(|b| (slot, frame, *b)))
                                .flatten()
                        })
                })
                .context("missing damaging attack frame")?;
            m.right = right;
            m.position = [300., 190., 0.];
            m.switch(State::Attack(slot), now)?;
            m.animation.seek_to_frame(frame as i32, now)?;
            let mut player = PlayerCharacter::load_job(&pvf, 0, [300., 190., 0.], 0, 0, 60, 0)?;
            player.runtime.network_identity = Some([0x111, 11]);
            player.runtime.damage.clock = || 0;
            player.update(now, &Default::default(), Some(&room.collision))?;
            let body = player
                .runtime
                .resources
                .motions
                .current_frame()
                .context("missing player frame")?
                .damage_boxes
                .first()
                .copied()
                .context("missing player damage box")?;
            let x = if right { b[0] } else { -b[0] - b[3] };
            let target = [
                300 + x + b[3] / 2 - body[0] - body[3] / 2,
                190 + b[1] + b[4] / 2 - body[1] - body[4] / 2,
                b[2] + b[5] / 2 - body[2] - body[5] / 2,
            ];
            for (axis, value) in player.runtime.physics.axes.iter_mut().zip(target) {
                axis.position = value as f32;
            }
            let before = player.runtime.hp.value;
            battle.update(&mut player, &room.collision, now, &[])?;
            let after = player.runtime.hp.value;
            assert!(
                after < before,
                "MOB {index} slot {slot} frame {frame} right {right}"
            );
            assert!(after > 0, "target died before duplicate check {index}");
            assert!(battle.monsters[0].consumed, "MOB {index}");
            assert!(!battle.effects.is_empty(), "missing hit feedback {index}");
            // 8393A0 的赫拉有独立爆炸。隔离一次更新检查主体不会重复命中，再交还对象验证爆炸。
            let objects = &mut battle.monsters[0].objects.instances;
            let blast = objects.iter().position(|o| o.definition.index == 30320)
                .map(|pos| objects.remove(pos));
            battle.update(&mut player, &room.collision, now + 1, &[])?;
            assert_eq!(player.runtime.hp.value, after, "duplicate hit {index}");
            if let Some(o) = blast {
                assert_eq!(index, 50033);
                battle.monsters[0].objects.instances.push(o);
                battle.update(&mut player, &room.collision, now + 2, &[])?;
                assert!(player.runtime.hp.value < after, "赫拉的独立爆炸未命中");
                assert!(battle.monsters[0].objects.instances.iter().any(|o|
                    o.definition.index == 30320 && o.history.objects.contains(&((0x111 << 16) | 11))));
            }
        }
    }
    Ok(())
}

/// 原 32Ch 与 52Ch 分别控制伤害和抓取；防御主体、装备卸下和实例坐标覆盖不修改共享模板。
#[test]
fn underfoot_knight_defense_and_equipment() -> Result<()> {
    let (pvf, room, mut battle, group) = placement_fixture(4801, 0, 50)?;
    battle.install_control(11, Some(group), 0);
    let mut p = actor(&pvf, 11, [300, 190, 0])?;
    p.runtime.controlling = true;
    let m = &mut battle.monsters[0];
    let mut attack = AttackInfo::default();
    attack.attack_type = 0;
    attack.hit_attack_type = 0;
    assert_eq!(m.knight_damage_percent(&attack), 0);
    let now = super::monster_audit::awaken_knight(m)?;
    m.last = Some(now);
    m.receive_knight_state(17, &[], now)?;
    assert!(m.knight_grabbable());
    assert_eq!(m.knight_damage_percent(&attack), 34);
    attack.hit_attack_type = 1;
    assert_eq!(m.knight_damage_percent(&attack), 25);
    attack.attack_type = 1;
    assert_eq!(m.knight_damage_percent(&attack), 50);
    let point = m.position();
    p.runtime.resources.now_ms = now;
    m.knight_defense_contact(
        &mut p,
        CollisionBox {
            origin: [300., 190., 30.],
            size: [20.; 3],
        },
        now,
    )?;
    assert!(m.attack_motion.axes.is_some());
    assert!(!p.particles.particles.is_empty());
    battle.update(&mut p, &room.collision, now + 20, &[])?;
    assert!(battle.monsters[0].knight_defending());
    assert_eq!(battle.monsters[0].state, State::Waiting);
    assert_ne!(battle.monsters[0].position(), point);
    let m = &mut battle.monsters[0];
    m.hp = m.max_hp() / 10;
    p.runtime.resources.now_ms = now + 40;
    battle.update(&mut p, &room.collision, now + 40, &[])?;
    assert!(battle.monsters[0].removed_equipment.is_empty());
    let (_, king_room, mut king, king_group) = placement_fixture(4806, 0, 53)?;
    king.install_control(11, Some(king_group), 0);
    let time = super::monster_audit::awaken_knight(&mut king.monsters[0])?;
    king.monsters[0].hp = king.monsters[0].max_hp() / 10;
    p.runtime.resources.now_ms = time;
    king.update(&mut p, &king_room.collision, time, &[])?;
    assert!(king.monsters[0].removed_equipment.is_empty());
    assert_eq!(king.monsters[0].animation.image_position_offset, [0, 0]);
    // 公共卸装接口独立验证，不能把父类的破甲阶段强行接到关闭该机制的派生类。
    king.monsters[0].remove_equipment(&[0, 1, 17, 14]);
    let m = &king.monsters[0];
    assert_eq!(m.removed_equipment, BTreeSet::from([0, 1, 17, 14]));
    assert_eq!(
        m.data.idle.clip.frames[0].attack_boxes,
        m.data.idle.body_clip.frames[0].attack_boxes
    );
    Ok(())
}

/// 守护模式的吸收仍反击 STUCK 接触，恢复经过原 CNRestoreHP 的五百毫秒累计交付。
#[test]
fn underfoot_block_reflect_and_restore() -> Result<()> {
    let (pvf, _, mut battle, group) = placement_fixture(4802, 0, 50)?;
    battle.install_control(11, Some(group), 0);
    let mut p = actor(&pvf, 11, [300, 190, 0])?;
    p.runtime.controlling = true;
    let m = &mut battle.monsters[0];
    let now = super::monster_audit::awaken_knight(m)?;
    m.receive_knight_state(27, &[0], now)?;
    m.hp = m.max_hp() / 2;
    let mut attack = AttackInfo::default();
    attack.attack_type = 0;
    m.knight_reflect(
        &attack,
        200,
        &p.runtime,
        CollisionBox::from_bounds([300, 190, 30, 10, 20, 30]),
        now,
    );
    assert_eq!(m.knight_damage_percent(&attack), 0);
    assert_eq!(m.sync.delayed.len(), 1);
    let contacts = battle.take_native_contacts();
    assert_eq!(contacts.len(), 1);
    let packet = &contacts[0].0;
    assert_eq!((packet.index, packet.parameter), (48011, 200));
    // 角色被同一骑士石化时保留原来源。仅到期报文走状态，反伤仍须查骑士和控制席。
    use crate::character::active_status::StatusAttack;
    let expired = StatusAttack::Stone { damage: packet.parameter, owner: packet.owner }
        .packet(&p.runtime)?;
    assert_eq!(expired.target, packet.target);
    assert!(StatusAttack::stone_expiration(&expired));
    assert!(!StatusAttack::stone_expiration(packet));
    assert!(battle.native_contact_source(11, &expired).is_none());
    let mut partial = packet.clone();
    partial.position = [0; 3];
    assert!(!StatusAttack::stone_expiration(&partial));
    partial.position = packet.position;
    partial.contact[3..].fill(0);
    assert!(!StatusAttack::stone_expiration(&partial));
    assert!(battle.native_contact_source(11, packet).is_some());
    assert!(battle.native_contact_source(22, packet).is_none());
    let row = &mut battle.monsters[0].sync.delayed[0].0;
    assert_eq!(row.tick(now + 250), 100);
    assert_eq!(row.tick(now + 500), 100);
    assert_eq!(row.tick(now + 1000), 0);
    let m = &mut battle.monsters[0];
    m.receive_knight_state(28, &[2], now + 1)?;
    attack.attack_type = 1;
    attack.elemental_properties = BTreeSet::from([0, 1, 2, 3]);
    m.knight_reflect(
        &attack,
        100,
        &p.runtime,
        CollisionBox::from_bounds([300, 190, 30, 10, 20, 30]),
        now + 1,
    );
    assert_eq!(
        battle
            .take_native_contacts()
            .into_iter()
            .map(|v| v.0.index)
            .collect::<Vec<_>>(),
        vec![42004, 42003, 42005, 42006]
    );
    Ok(())
}

/// 风守卫的原 1Dh 瞬移必须来自控制席，伪装选敌状态与首秒透明度分别消费。
#[test]
fn underfoot_wind_message() -> Result<()> {
    use dnf_protocol::peer::MonsterMessagePacket;
    let (pvf, room, mut peer, group) = placement_fixture(4801, 0, 50)?;
    peer.install_control(22, Some(group), 0);
    let mut p = actor(&pvf, 22, [300, 190, 0])?;
    let m = &mut peer.monsters[0];
    let now = super::monster_audit::awaken_knight(m)?;
    m.receive_knight_state(29, &[], now)?;
    m.receive_knight_state(30, &[], now)?;
    m.receive_knight_state(31, &[], now)?;
    m.last = Some(now + 500);
    assert_eq!(m.alpha(), 127);
    let [x, y, _] = m.position();
    // 11h 在冲刺尚未结束时到达，下一帧必须从新坐标继续，速度和减速时间仍由原运动记录持有。
    m.position[0] += 100.;
    m.start_horizontal_slide(true, 900, 2000)?;
    let before = m.attack_motion.axes.unwrap()[0];
    let packet = MonsterMessagePacket {
        object: m.identity(),
        controller: 11,
        command: 0x11,
        arguments: vec![x, y],
    };
    assert!(!peer.receive_monster_message(22, &packet, &room.collision, &mut p, now + 1001)?);
    assert!(peer.receive_monster_message(11, &packet, &room.collision, &mut p, now + 1001)?);
    let m = &mut peer.monsters[0];
    let after = m.attack_motion.axes.unwrap()[0];
    assert_eq!(after, crate::physics::MotionAxis { position: x as f32, ..before });
    m.fly(&room.collision, 16)?;
    assert!((x..before.position as i32).contains(&m.position()[0]));
    m.knight_contact(now + 1001);
    assert_eq!(m.alpha(), 255);
    let base = m.data.movement_rate;
    assert!(m.modified("[move speed]", base) > base);
    assert_eq!(
        MonsterMessagePacket::decode_body(&packet.message()?.body)?,
        packet
    );
    Ok(())
}

/// 冰骑士按原七个 DWORD 创建追踪冰刺，副本接收真实 28 字节正文，重复创建被拒绝。
#[test]
fn underfoot_ice_peer() -> Result<()> {
    use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, StationaryObjectPacket};
    let (pvf, room, mut host, group) = placement_fixture(4803, 0, 50)?;
    let (_, _, mut peer, _) = placement_fixture(4803, 0, 50)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let now = super::monster_audit::awaken_knight(&mut host.monsters[0])?;
    super::monster_audit::awaken_knight(&mut peer.monsters[0])?;
    let mut p = actor(&pvf, 11, [300, 190, 0])?;
    p.runtime.controlling = true;
    p.runtime.resources.now_ms = now;
    let other = actor(&pvf, 22, [40, 30, 0])?;
    p.objects.install_scene(
        [0x111, 11],
        false,
        Arc::from([
            super::candidate_test::character(11, 0, [300, 190, 0]),
            super::candidate_test::character(22, 1, [40, 30, 0]),
        ]),
    );
    host.update(&mut p, &room.collision, now, &[&other])?;
    let mut out = vec![];
    host.collect_peer([0x111, 11], [0, 0], now, &mut out)?;
    let packet = out
        .iter()
        .filter(|m| m.opcode == CREATE_PASSIVE_OBJECT)
        .find_map(|m| StationaryObjectPacket::<28>::decode_body(&m.body).ok())
        .with_context(|| {
            format!(
                "no ice wave: index={} master={:?} local={} objects={:?} messages={:?}",
                host.monsters[0].info.monster_index,
                host.monsters[0].master(),
                host.local_actor(),
                host.monsters[0]
                    .objects
                    .instances
                    .iter()
                    .map(|o| o.definition.index)
                    .collect::<Vec<_>>(),
                out.iter()
                    .map(|o| (o.opcode, o.body.len()))
                    .collect::<Vec<_>>()
            )
        })?;
    assert_eq!(packet.index, 30310);
    assert_eq!(packet.parameter, 0);
    assert!(peer.receive_knight_ice(11, &packet, now)?);
    assert!(!peer.receive_knight_ice(11, &packet, now)?);
    assert_eq!(
        peer.monsters[0].objects.instances[0].position(),
        host.monsters[0].objects.instances[0].position()
    );
    let words: Vec<_> = packet
        .data
        .chunks_exact(4)
        .map(|v| i32::from_le_bytes(v.try_into().unwrap()))
        .collect();
    assert_eq!(words, vec![0x111, 11, 7000, 370, 150, 500, 1000]);
    Ok(())
}

/// 光骑士分身的实际等级与普通召唤身份、闪光时钟和锤王三连地震共用真实房间更新。
#[test]
fn underfoot_light_and_hammer_casts() -> Result<()> {
    for (room_id, index, slot) in [(4805, 50068, 2), (4806, 711, 3)] {
        let (pvf, room, mut battle, group) = placement_fixture(room_id, 0, 50)?;
        battle.install_control(11, Some(group), 0);
        let mut p = actor(&pvf, 11, [300, 190, 0])?;
        p.runtime.controlling = true;
        p.runtime.hit_enabled = false;
        let now = super::monster_audit::awaken_knight(&mut battle.monsters[0])?;
        let m = &mut battle.monsters[0];
        m.hp = m.max_hp() / 2;
        m.switch(State::Attack(m.data.attack_slot(slot).unwrap()), now)?;
        assert!(!m.knight_grabbable());
        let (cast,offset)=m.attached.iter().find(|(a,_)|a.layer==1).context("missing knight cast")?;
        assert_eq!((cast.scale,*offset),(m.motion_scale(),[0,-m.hit_height()]));
        let mut quakes = 0;
        let mut flash = 0;
        let mut effects = 0;
        let mut thunder = false;
        for time in (now..now + 16000).step_by(20) {
            p.runtime.resources.now_ms = time;
            battle.update(&mut p, &room.collision, time, &[])?;
            battle.resolve_act_summons(&pvf, &room.collision, &mut p, time)?;
            let m = &battle.monsters[0];
            flash = flash.max(m.knight_flash());
            thunder |= m
                .objects
                .instances
                .iter()
                .any(|o| o.definition.index == 30311);
            effects = effects.max(p.particles.particles.len());
            quakes += battle
                .take_native_contacts()
                .into_iter()
                .filter(|(o, _)| o.index == 30312)
                .count();
            if index == 711 && quakes == 3 {
                break;
            }
            if index == 50068
                && flash > 0
                && !matches!(battle.monsters[0].state,State::Attack(i) if battle.monsters[0].data.skills[i].index==2)
            {
                break;
            }
        }
        if index == 711 {
            assert!(effects > 0, "{index}");
        } else {
            assert!(!battle.monsters[0].knight_layers().is_empty());
        }
        if index == 711 {
            assert_eq!(quakes, 3);
            assert!(
                battle.monsters[0]
                    .objects
                    .outputs
                    .iter()
                    .any(|o| matches!(o.3, crate::action::Command::Shake([10, 500])))
            );
        } else {
            assert!(flash > 0);
            assert!(thunder);
            let children: Vec<_> = battle
                .monsters
                .iter()
                .filter(|m| m.summon.is_some() && m.info.monster_index == 50068)
                .collect();
            assert!(!children.is_empty());
            let parent = battle.monsters[0].info.monster_level;
            assert!(
                children.iter().all(|m| m.info.monster_level
                    == (f64::from(parent) * 60. * f64::from(0.01_f32)) as u8)
            );
            assert!(children.len() <= 6);
        }
    }
    Ok(())
}

/// 原 MAP 幽灵的半生命 ATK 与领主门都保留自身实例；开门只替换附件，不改通行类型。
#[test]
fn underfoot_gate_and_ghost() -> Result<()> {
    for (map, line, index) in [(6615, 4, 1062), (6605, 0, 866)] {
        let (pvf, room, battle, _) = placement_fixture(map, line, 54)?;
        let maps = MapCatalog::load(&pvf)?;
        let mut world = ObjectWorld::default();
        world.install_map_control(Arc::from([]), false);
        let (row, &[_, x, y, z]) = maps.maps[&map]
            .map
            .passive_objects
            .iter()
            .enumerate()
            .find(|(_, a)| a[0] == index)
            .context("missing entrance object")?;
        world.create_stationary(
            ObjectDefinition::load(&pvf, index.try_into()?)?.into(),
            [x, y, z],
            true,
            0,
            0,
            (MAP_OBJECT_NETWORK, Some(row.try_into()?)),
        )?;
        world.advance_on_map(0, [0; 3], true, Some(&room.collision))?;
        if index == 1062 {
            let boss = battle.monsters[0].identity();
            let pass = world.instances[0].pass_type.clone();
            world.advance_boss_gates(&[(boss, false)], 3001)?;
            assert_eq!(world.instances[0].object_layers().len(), 1);
            world.advance_boss_gates(&[(boss, true)], 6002)?;
            assert_eq!(world.instances[0].object_layers().len(), 2);
            assert_eq!(world.instances[0].pass_type, pass);
        } else {
            let ghost = &mut world.instances[0];
            ghost.prepare_native_contact(101, 0x111);
            assert_eq!(ghost.attack.as_ref().unwrap().damage, 50.5);
            assert_eq!(
                ghost.position()[0],
                room.collision.columns() as i32 * 16 + 200
            );
            assert_eq!(
                ghost.motion.velocity[0],
                -(ghost.definition.document.int_data[1] as f32)
            );
        }
    }
    Ok(())
}

/// 萤火幽灵的接触回调在两端登记同一个怪物模板，16 先于 17，复制体保留原等级和队伍。
#[test]
fn underfoot_lightning_bug_clone_peer() -> Result<()> {
    use dnf_protocol::peer::{SUMMON_MONSTER, SummonPacket};
    let (pvf, room, mut host, group) = placement_fixture(6607, 0, 50)?;
    let (_, _, mut peer, _) = placement_fixture(6607, 0, 50)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let mut p = actor(&pvf, 11, [300, 190, 0])?;
    p.runtime.controlling = true;
    let mut hp = ObjectWorld::default();
    let mut gp = ObjectWorld::default();
    for (world, remote) in [(&mut hp, false), (&mut gp, true)] {
        world.install_map_control(Arc::from([]), remote);
        world.create_stationary(
            ObjectDefinition::load(&pvf, 1063)?.into(),
            [300, 190, 0],
            true,
            0,
            0,
            (MAP_OBJECT_NETWORK, Some(42)),
        )?;
    }
    let identity = host.monsters[0].identity();
    let point = host.monsters[0].position();
    let packet = crate::global::network::SendHitObjectPacket(
        &mut p,
        [MAP_OBJECT_NETWORK, 42],
        identity,
        CollisionBox {
            origin: point.map(|v| v as f32),
            size: [10.; 3],
        },
        true,
    );
    for (battle, world, controller) in [(&mut host, &mut hp, true), (&mut peer, &mut gp, false)] {
        assert!(battle.monsters[0].receive_device(
            &mut p,
            &mut world.instances[0],
            &packet,
            controller,
            0,
            &battle.rules,
            &mut battle.effects
        )?);
    }
    let original = (
        host.monsters[0].info.monster_index,
        host.monsters[0].info.monster_level,
        host.monsters[0].team(),
    );
    assert!(host.update_map_summons(&pvf, &room.collision, &mut p, &mut hp, 1)?);
    assert!(hp.instances[0].dead);
    assert_eq!(host.monsters.len(), 2);
    let mut wire = vec![];
    for message in hp.take_messages() {
        if message.opcode == dnf_protocol::peer::DESTROY_OBJECT {
            host.publish_map_creations_before_removal([MAP_OBJECT_NETWORK, 42], &mut wire)?;
        }
        wire.push(message);
    }
    assert_eq!(
        wire.iter().map(|m| m.opcode).collect::<Vec<_>>(),
        vec![SUMMON_MONSTER, dnf_protocol::peer::DESTROY_OBJECT]
    );
    let created = SummonPacket::decode_body(&wire[0].body)?;
    assert_eq!(
        (
            created.monsters[0].index,
            created.monsters[0].level,
            created.team
        ),
        original
    );
    assert!(peer.receive_map_summon(&pvf, &room.collision, &p, &mut gp, created.clone(), 1)?);
    assert!(!peer.receive_map_summon(&pvf, &room.collision, &p, &mut gp, created, 1)?);
    assert_eq!(peer.monsters.len(), 2);
    assert!(peer.monsters[1].summon.is_some());
    assert!(gp.instances[0].dead);
    Ok(())
}

/// 熔岩穴的真实首领摆放：原槽阈值、一次性召唤、属性类别与持续霸体分别验证。
#[test]
fn underfoot_magma_native_stages() -> Result<()> {
    let (pvf, room, mut battle, group) = placement_fixture(5013, 0, 49)?;
    battle.install_control(11, Some(group), 0);
    let mut p = actor(&pvf, 11, [300, 190, 0])?;
    p.runtime.controlling = true;
    battle.monsters[0].info.monster_type = 3; // 5013 的原 MAP 首领行。
    battle.monsters[0].hp = battle.monsters[0].max_hp() / 5;
    battle.monsters[0].advance_magma(&p, true, 0)?;
    assert_eq!(battle.monsters[0].native_multipliers.get(&10), Some(&2.5));
    battle.monsters[0].advance_magma(&p, true, 1)?;
    assert_eq!(battle.monsters[0].native_multipliers.get(&10), Some(&2.5));
    let (_, _, mut giants, _) = placement_fixture(5013, 1, 49)?;
    let m = &mut giants.monsters[0];
    assert_eq!(m.info.monster_index, 761);
    m.hp = m.max_hp() / 2;
    m.advance_magma(&p, true, 0)?;
    assert_eq!(
        m.native_summons
            .iter()
            .filter(|(_, p)| p.monsters[0].index == 601)
            .count(),
        4
    );
    assert_eq!(
        m.native_summons
            .iter()
            .filter(|(_, p)| p.monsters[0].index == 50069)
            .count(),
        1
    );
    assert!(m.native_summons.iter().all(|(circle, p)| !circle
        && p.inherited == 0
        && p.monsters[0].parameters.is_none()
        && p.monsters[0].level == 40));
    m.advance_magma(&p, true, 1)?;
    assert_eq!(m.native_summons.len(), 5);
    m.hp = m.max_hp() / 5;
    m.advance_magma(&p, true, 2)?;
    assert_eq!(m.native_summons.len(), 12);
    assert!(!m.magma_armor());
    m.hp = m.max_hp() / 20;
    assert!(m.magma_armor());
    let (_, _, mut titan, _) = placement_fixture(5013, 2, 49)?;
    titan.monsters[0].hp = titan.monsters[0].max_hp() / 3;
    assert!(titan.monsters[0].magma_armor());
    // 新增发射器经过正式动作和两端参数；不能只证明声明加载。
    let m = &mut battle.monsters[0];
    m.switch(State::Attack(m.data.attack_slot(2).unwrap()), 0)?;
    p.runtime.hit_enabled = false;
    for now in (0..=3000).step_by(20) {
        p.runtime.resources.now_ms = now;
        battle.update(&mut p, &room.collision, now, &[])?;
        if battle.monsters[0]
            .objects
            .instances
            .iter()
            .any(|o| o.definition.index == 30110)
        {
            assert_eq!(
                battle.monsters[0]
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.definition.index == 30110)
                    .unwrap()
                    .level,
                7
            );
            return Ok(());
        }
    }
    anyhow::bail!("Atlas native ThrowWeb did not fire")
}

/// 原赫拉入口安装永久自灼，专用撕咬和成功命中的爆炸仍接公共原生对象工厂。
#[test]
fn underfoot_hela_native() -> Result<()> {
    let (pvf, _, mut battle, group) = placement_fixture(5004, 3, 46)?;
    battle.install_control(11, Some(group), 0);
    let p = actor(&pvf, 11, [300, 190, 0])?;
    let m = &mut battle.monsters[0];
    assert_eq!(m.info.monster_index, 50033);
    m.advance_magma(&p, true, 0)?;
    assert!(m.statuses.as_ref().unwrap().has(ActiveStatus::Burn));
    assert!(m.data.attack_motion.can_bite());
    m.advance_magma(&p, true, 1)?;
    assert!(m.statuses.as_ref().unwrap().has(ActiveStatus::Burn));
    Ok(())
}

/// 油瓶销毁后继与油迹点燃跨端回放：来源、等级、随机范围、数量上限和重复包同时复核。
#[test]
fn underfoot_oil_lifecycle_peer() -> Result<()> {
    let (pvf, _, _battle, _) = placement_fixture(5005, 2, 46)?;
    let owner = [0x111, 11];
    let net = dnf_protocol::peer::passive_network(0);
    let mut host = ObjectWorld::default();
    host.install_scene(owner, false, Arc::from([]));
    let mut peer = ObjectWorld::default();
    peer.install_scene(owner, true, Arc::from([]));
    let definition: Arc<ObjectDefinition> = ObjectDefinition::load(&pvf, 30323)?.into();
    for world in [&mut host, &mut peer] {
        world.create_stationary(
            definition.clone(),
            [300, 190, 50],
            true,
            0,
            0,
            (net, Some(101)),
        )?;
        if world.remote {
            world.receive_destroy([net, 101])?;
        } else {
            world.instances[0].destroy()?;
        }
        world.advance(1, [300, 190, 0], true)?;
    }
    let p = host
        .take_messages()
        .into_iter()
        .find_map(|m| {
            dnf_protocol::peer::StationaryObjectPacket::<0>::decode_body(&m.body)
                .ok()
                .filter(|p| p.index == 30322)
        })
        .context("missing native oil child")?;
    assert_eq!(
        (p.owner, p.parameter, p.position),
        (Some(owner), 0, [300, 190, 50])
    );
    assert!(peer.awaits_child(&p));
    assert!(peer.receive_child(&pvf, &p, 1)?);
    assert!(!peer.awaits_child(&p));
    for world in [&mut host, &mut peer] {
        let oil = world
            .instances
            .iter_mut()
            .find(|o| o.definition.index == 30322)
            .unwrap();
        assert_eq!(oil.team, Some(201));
        assert!(oil.is_explosive_oil());
        assert!(oil.explosive_oil_contact(false).is_some());
        oil.explosive_oil_contact(true);
        world.advance(2, [300, 190, 0], true)?;
    }
    let packets: Vec<_> = host
        .take_messages()
        .into_iter()
        .filter_map(|m| dnf_protocol::peer::StationaryObjectPacket::<0>::decode_body(&m.body).ok())
        .collect();
    assert!((2..=4).contains(&packets.len()));
    for p in packets {
        assert!(peer.receive_oil_child(&p, 2)?);
        assert!(!peer.receive_oil_child(&p, 2)?);
    }
    Ok(())
}

/// 实际红石 ATK 判交、13 接收及油迹爆炸 15 两端回放，创建者必须保留原油商而非点火角色。
#[test]
fn underfoot_oil_monster_fire_peer() -> Result<()> {
    let (pvf, _, mut host, group) = placement_fixture(5005, 2, 46)?;
    let (_, _, mut peer, _) = placement_fixture(5005, 2, 46)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let root = host.monsters[0].identity();
    let net = dnf_protocol::peer::passive_network(0);
    let definition: Arc<ObjectDefinition> = ObjectDefinition::load(&pvf, 30323)?.into();
    for (battle, remote) in [(&mut host, false), (&mut peer, true)] {
        let m = &mut battle.monsters[0];
        let me = m.instance_candidate();
        m.objects.install_monster_source(me, &[]);
        m.objects.remote = remote;
        m.objects.create_stationary(
            definition.clone(),
            [300, 190, 0],
            true,
            0,
            0,
            (net, Some(101)),
        )?;
        m.objects.instances[0].set_monster_creator(root);
        if remote {
            m.objects.receive_destroy([net, 101])?;
        } else {
            m.objects.instances[0].destroy()?;
        }
        m.objects.advance(1, [300, 190, 0], true)?;
    }
    let oil = host.monsters[0]
        .objects
        .take_messages()
        .into_iter()
        .find_map(|m| {
            dnf_protocol::peer::StationaryObjectPacket::<0>::decode_body(&m.body)
                .ok()
                .filter(|p| p.index == 30322)
        })
        .context("missing oil")?;
    assert_eq!(oil.owner, Some(root));
    assert!(peer.receive_native_child(&pvf, 11, &oil, 1)?);
    let rock = Projectile::load(
        &pvf,
        30321,
        "passiveobject/monster/magma/particle/redrock.ptl",
    )?;
    for battle in [&mut host, &mut peer] {
        let m = &mut battle.monsters[0];
        let stats = m.attack_values();
        let target = m
            .objects
            .instances
            .iter()
            .find(|o| o.is_explosive_oil())
            .unwrap();
        let target_box = CollisionBox::from_bounds(
            *target
                .damage_boxes()
                .first()
                .context("oil has no original damage box")?,
        )
        .in_world(target.position(), target.motion.right);
        let o = rock.fire(
            &mut m.objects,
            1,
            [300, 190, 0],
            true,
            rock.lifetime().unwrap(),
            [0, 0],
        )?;
        o.set_factory_parameter(20);
        o.set_monster_creator(root);
        o.inherit_monster(&stats);
        o.peer_id = Some([net, 7000]);
        let clock = o.animation.as_mut().unwrap();
        let frame = clock
            .clip
            .frames
            .iter()
            .position(|f| !f.attack_boxes.is_empty())
            .context("rock has no original attack box")?;
        clock.seek_elapsed(clock.GetFrameStartTime(frame.try_into()?) + 1, 1)?;
        clock.advance(1)?;
        let b = CollisionBox::from_bounds(
            *o.attack_boxes()
                .first()
                .context("rock active frame missing")?,
        );
        o.motion.position = std::array::from_fn(|i| target_box.origin[i] - b.origin[i]);
    }
    let mut local = actor(&pvf, 11, [200, 190, 0])?;
    host.attack_explosive_oils(&mut local, &[], true)?;
    let [hit] = host.hits.as_slice() else {
        anyhow::bail!("missing monster oil contact")
    };
    let hit = hit.clone();
    assert_eq!(hit.attacker, [net, 7000]);
    assert_eq!(hit.target, oil.identity);
    let mut remote = actor(&pvf, 11, [200, 190, 0])?;
    remote.runtime.controlling = false;
    assert!(peer.receive_hit(&mut remote, hit.clone())?);
    assert!(!peer.receive_hit(&mut remote, hit)?);
    let m = &mut host.monsters[0];
    let stats = m.attack_values();
    for o in &mut m.objects.instances {
        o.refresh_oil_creator(root, true, &stats);
    }
    m.objects.published.insert(oil.identity);
    m.objects.advance(2, [300, 190, 0], true)?;
    let mut out = vec![];
    host.collect_peer([0x111, 11], [0; 2], 2, &mut out)?;
    assert_eq!(
        out.iter()
            .filter(|m| m.opcode == dnf_protocol::peer::DESTROY_OBJECT
                && dnf_protocol::peer::DestroyObjectPacket::decode_body(&m.body)
                    .is_ok_and(|p| p.0 == oil.identity))
            .count(),
        1
    );
    let packets: Vec<_> = out
        .into_iter()
        .filter(|m| m.opcode == dnf_protocol::peer::CREATE_PASSIVE_OBJECT)
        .filter_map(|m| dnf_protocol::peer::StationaryObjectPacket::<0>::decode_body(&m.body).ok())
        .collect();
    assert!((2..=4).contains(&packets.len()));
    for p in packets {
        assert_eq!(p.owner, Some(root));
        assert!(peer.receive_native_child(&pvf, 11, &p, 2)?);
        assert!(!peer.receive_native_child(&pvf, 11, &p, 2)?);
    }
    Ok(())
}

/// 控制端按血量和时间自然触发召唤，两端分别消费十字节阵型和无扩展 16h，重复包、串号和错误继承一律无效。
#[test]
fn underfoot_native_summon_peer() -> Result<()> {
    for (map, row, level, children) in [(4805, 0, 50, 6), (4806, 0, 53, 1), (5013, 1, 49, 12)] {
        let (pvf, room, mut host, group) = placement_fixture(map, row, level)?;
        let (_, _, mut peer, _) = placement_fixture(map, row, level)?;
        host.install_control(11, Some(group), 0);
        peer.install_control(22, Some(group), 0);
        let mut player = actor(&pvf, 11, [300, 190, 0])?;
        player.runtime.hit_enabled = false;
        player.runtime.controlling = true;
        for m in [&mut host.monsters[0], &mut peer.monsters[0]] {
            m.set_master(Some(11), 0);
            m.hp = m.max_hp() / 5;
        }
        let source = host.monsters[0].identity();
        let mut circles = 0;
        let mut seen = BTreeSet::new();
        for now in (0..=24000).step_by(20) {
            player.runtime.resources.now_ms = now;
            host.update(&mut player, &room.collision, now, &[])?;
            host.resolve_act_summons(&pvf, &room.collision, &mut player, now)?;
            for msg in std::mem::take(&mut host.summons.created) {
                if msg.opcode == CREATE_PASSIVE_OBJECT
                    && PassiveObjectHeader::decode(&msg.body)?.index == SUMMON_CIRCLE
                {
                    let c = StationaryObjectPacket::<10>::decode_body(&msg.body)?;
                    assert_eq!(c.owner, Some(source));
                    let mut bad = c.clone();
                    bad.data[5] += 1;
                    assert!(!peer.receive_native_monster_circle(&pvf, 11, &bad, now)?);
                    assert!(peer.receive_native_monster_circle(&pvf, 11, &c, now)?);
                    assert!(!peer.receive_native_monster_circle(&pvf, 11, &c, now)?);
                    circles += 1;
                }
                if msg.opcode != SUMMON_MONSTER {
                    continue;
                }
                let packet = SummonPacket::decode_body(&msg.body)?;
                assert_eq!(packet.source, source);
                assert_eq!(packet.monsters.len(), 1);
                let child = &packet.monsters[0];
                assert!(child.parameters.is_none());
                if map == 5013 {
                    assert_eq!(packet.inherited, 0);
                } else {
                    assert!(circles > seen.len());
                }
                let mut bad = packet.clone();
                bad.inherited += 1;
                assert!(!peer.receive_summon(&pvf, &room.collision, &player, bad, now)?);
                assert!(
                    peer.receive_summon(&pvf, &room.collision, &player, packet.clone(), now)?,
                    "{map} {now}"
                );
                assert!(!peer.receive_summon(
                    &pvf,
                    &room.collision,
                    &player,
                    packet.clone(),
                    now
                )?);
                assert!(seen.insert(child.identity));
                for b in [&host, &peer] {
                    let m = b
                        .monsters
                        .iter()
                        .find(|m| m.identity() == child.identity)
                        .unwrap();
                    assert_eq!(m.source(), Some(source));
                    assert_eq!(m.team(), packet.team);
                    assert_eq!(m.info.monster_level, child.level);
                }
            }
            if seen.len() == children {
                break;
            }
        }
        assert_eq!(seen.len(), children, "MAP {map}");
        assert_eq!(circles, if map == 5013 { 0 } else { children });
    }
    Ok(())
}

/// 通过公共受伤计数进入原槽 6，验证严格时间、四个独立物件、双向分组和濒死开关。
#[test]
fn underfoot_rider_natural() -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(6615, 4, 54)?;
    battle.install_control(11, None, 0);
    let mut player = actor(&pvf, 11, [300, 190, 0])?;
    player.runtime.hit_enabled = false;
    let m = &mut battle.monsters[0];
    m.native_damage_contact(10001);
    let mut objects = BTreeMap::new();
    for now in (0..=5600).step_by(20) {
        player.runtime.resources.now_ms = now;
        if now == 2520 {
            let m = &mut battle.monsters[0];
            m.hp = m.max_hp() / 4;
        }
        battle.update(&mut player, &room.collision, now, &[])?;
        let m = &battle.monsters[0];
        let rider = m.rider.as_ref().unwrap();
        if now == 2500 {
            assert_eq!(rider.damage, 10001);
        }
        if now == 2520 {
            assert!(matches!(m.state,State::Attack(i) if m.data.skills[i].index==6));
            assert_eq!(rider.damage, 0);
        }
        if now == 2560 {
            assert_eq!(rider.phase, 3);
            for raw in [4, 5] {
                assert!(matches!(
                    m.attack_timers[m.data.attack_slot(raw).unwrap()],
                    AttackTimer::Ready
                ));
            }
        }
        for o in &m.objects.instances {
            if o.definition.index == 30543 {
                objects
                    .entry(o.network_identity().unwrap())
                    .or_insert(o.motion.right);
            }
        }
    }
    assert_eq!(objects.len(), 4);
    assert_eq!(objects.values().filter(|&&right| right).count(), 2);
    Ok(())
}

/// 半血下由状态零自动触发投头，检查头部 EQU 槽、原 PTL 停落与对象追踪，不注入攻击状态。
#[test]
fn underfoot_skeleton_head() -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(6604, 0, 54)?;
    battle.install_control(11, None, 0);
    let mut p = actor(&pvf, 11, [300, 190, 0])?;
    p.runtime.hit_enabled = false;
    let m = &mut battle.monsters[0];
    m.hp = m.max_hp() / 2 - 1;
    let mut ids = BTreeSet::new();
    let mut tracked = false;
    let mut landed = false;
    for now in (0..=8000).step_by(20) {
        p.runtime.resources.now_ms = now;
        battle.update(&mut p, &room.collision, now, &[])?;
        let m = &battle.monsters[0];
        tracked |= m.native_ai_mode.object_goal.is_some();
        for o in &m.objects.instances {
            if o.definition.index == 30540 {
                ids.insert(o.id);
                assert!(m.removed_equipment.contains(&9));
                landed |= o.position()[2] == 0;
            }
        }
    }
    assert_eq!(ids.len(), 1);
    assert!(tracked && landed, "tracked {tracked}, landed {landed}");
    Ok(())
}

/// 不强制攻击槽，吞灵者自行察觉玩家通过按键施放的增益，出招后只移除可驱散项。
#[test]
fn underfoot_souleater_natural() -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(5007, 4, 46)?;
    battle.install_control(11, None, 0);
    let m = &mut battle.monsters[0];
    let [x, y, _] = m.position();
    let mut p = super::monster_audit::dispel_target(
        &pvf,
        x + if x > room.collision.columns() as i32 * 8 {
            -120
        } else {
            120
        },
        y,
    )?;
    p.runtime.hit_enabled = false;
    p.runtime.damage.clock = || 0;
    p.runtime.damage.random.borrow_mut().seed = 123;
    let pos = p.runtime.position();
    p.objects.install_scene(
        [0x111, 11],
        false,
        Arc::from([super::candidate_test::character(11, 0, pos)]),
    );
    let mut seen = false;
    for now in (1520..=21520).step_by(20) {
        p.runtime.resources.now_ms = now;
        battle.update(&mut p, &room.collision, now, &[])?;
        let m = &battle.monsters[0];
        seen |= matches!(m.state,State::Attack(i) if m.data.skills[i].index==2);
        if !p.runtime.common_skills.active(38) {
            break;
        }
    }
    assert!(seen);
    assert!(!p.runtime.common_skills.active(38));
    assert!(p.runtime.common_skills.active(39));
    Ok(())
}

/// 同一房间的鬼神范围内才开放第三槽，正式攻击帧清除阵内鬼神并保留阵外实例。
#[test]
fn underfoot_souleater_ghost() -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(5007, 4, 46)?;
    battle.install_control(11, None, 0);
    let [x, y, _] = battle.monsters[0].position();
    let mut p = actor(&pvf, 11, [x + 100, y, 0])?;
    p.runtime.hit_enabled = false;
    p.runtime.damage.clock = || 0;
    let def = Arc::new(ObjectDefinition::load(&pvf, 20011)?);
    for dx in [0, 600] {
        p.objects
            .create(def.clone(), [(x + dx) as f32, y as f32, 0.], true, 0)?;
        p.objects
            .instances
            .last_mut()
            .unwrap()
            .start_field_motion(20000, 1.)?;
    }
    let mut seen = false;
    for now in (0..=15000).step_by(20) {
        p.runtime.resources.now_ms = now;
        battle.update(&mut p, &room.collision, now, &[])?;
        let m = &battle.monsters[0];
        if matches!(m.state,State::Attack(i) if m.data.skills[i].index==3) {
            seen = true;
            assert!(m.super_armor());
        }
        if p.objects.instances[0].dead {
            break;
        }
    }
    assert!(seen && p.objects.instances[0].dead);
    assert!(!p.objects.instances[1].dead);
    Ok(())
}

/// 按 MAP 原行号装配 7007 的全部暗花，保留在场顺序和网络身份。
pub(super) fn marve_flowers(pvf: &Archive) -> Result<crate::passive_object::ObjectWorld> {
    let maps = MapCatalog::load(pvf)?;
    let mut world = crate::passive_object::ObjectWorld::default();
    for (n, &[id, x, y, z]) in maps.maps[&7007].map.passive_objects.iter().enumerate() {
        if id == 799 {
            world.create_stationary(
                Arc::new(ObjectDefinition::load(pvf, 799)?),
                [x, y, z],
                true,
                47,
                0,
                (MAP_OBJECT_NETWORK, Some(n as u16)),
            )?;
        }
    }
    Ok(world)
}

/// 7007 中原 MAP 的暗花，核对半血门、首个可见目标、状态 17 的坐标和对象失效。
#[test]
fn underfoot_marve_goal() -> Result<()> {
    let (pvf, _, mut battle, _) = placement_fixture(7007, 5, 47)?;
    let mut world = marve_flowers(&pvf)?;
    battle.install_attack_targets(Some(&world));
    let m = &mut battle.monsters[0];
    let first = world
        .instances
        .first()
        .context("missing dark flower")?
        .position();
    m.position = [(first[0] + 50) as f32, first[1] as f32, 0.];
    // 第三列仅按 221h 目标抽取，百分之一对应万分比 99 通过、100 拒绝。
    m.right = false;
    m.position[0] = (first[0] + 10) as f32;
    let skill = &m.data.skills[m.data.attack_slot(3).unwrap()];
    let kind = &m.data.attack_kinds[3];
    assert!(m.attack_kind(skill, kind, battle.map_targets.iter(), || 99));
    assert!(!m.attack_kind(skill, kind, battle.map_targets.iter(), || 100));
    assert!(!m.attack_kind(skill, kind, std::iter::empty(), || 0));
    m.position[0] = (first[0] + 50) as f32;
    m.tick_native_ai_mode(340);
    m.advance_underfoot_ai(Some(first), 340)?;
    assert!(m.destination_request(340)?.is_none());
    assert_eq!(m.native_ai_mode.pending_goal, None);
    m.hp = m.max_hp() / 2 - 1;
    m.tick_native_ai_mode(680);
    m.advance_underfoot_ai(Some(first), 680)?;
    let request = m.destination_request(680)?.context("缺少暗花坐标")?;
    m.commit_destination(request, 680)?;
    let goal = [first[0], first[1]];
    assert_eq!(m.native_ai_mode.pending_goal.take(), Some(goal));
    assert_eq!(m.native_ai_mode.mode, 25);
    assert!(!m.accept_object_goal([goal[0] + 1, goal[1]], 680)?);
    assert_eq!(world.instances[0].attached.len(), 5);
    world.instances[0].map_contact(false, true, first[0], 690)?;
    assert_eq!(world.instances[0].object_flags(), 0x21);
    assert!(world.instances[0].attached.is_empty() && !world.instances[0].dead);
    battle.install_attack_targets(Some(&world));
    assert!(!battle.monsters[0].accept_object_goal(goal, 700)?);
    Ok(())
}

/// 入口的增援等五秒且场内不能已有同类；生成后跨两个检查点不重发，注销后重新开始。
#[test]
fn underfoot_reinforcement() -> Result<()> {
    for (map, row, id) in [(6607, 5, 1095), (6613, 3, 413)] {
        let (pvf, room, mut b, _) = placement_fixture(map, row, 54)?;
        b.install_control(11, None, 0);
        let [x, y, _] = b.monsters[0].position();
        let mut p = actor(&pvf, 11, [x, y, 0])?;
        p.runtime.hit_enabled = false;
        let mut parents = BTreeSet::new();
        for now in (0..=20080).step_by(20) {
            p.runtime.resources.now_ms = now;
            b.update(&mut p, &room.collision, now, &[])?;
            b.resolve_act_summons(&pvf, &room.collision, &mut p, now)?;
            for c in b.monster_circles() {
                parents.insert(c.id);
            }
            if now == 5000 {
                assert!(parents.is_empty());
            }
            if now == 5020 {
                assert!(!parents.is_empty(), "{map}");
            }
            if now == 15060 {
                assert!((1..=2).contains(&parents.len()));
                assert_eq!(b.monsters.len(), parents.len() + 1);
                for child in &b.monsters[1..] {
                    assert_eq!(child.info.monster_index, id);
                    assert_eq!(child.info.monster_level, 54);
                }
                b.monsters.truncate(1);
                parents.clear();
            }
        }
        assert!(!parents.is_empty());
    }
    Ok(())
}

/// 仃高在玩家离开防守矩形时自然举盾，恢复加成和减伤随防御状态退出。
#[test]
fn underfoot_dingo_guard() -> Result<()> {
    let (pvf, room, mut b, _) = placement_fixture(6607, 5, 54)?;
    b.install_control(11, None, 0);
    let [x, y, _] = b.monsters[0].position();
    let mut p = actor(&pvf, 11, [x + if x > 300 { -300 } else { 300 }, y, 0])?;
    p.runtime.hit_enabled = false;
    let mut guarding = false;
    for now in (0..=8000).step_by(20) {
        if guarding {
            let [x, y, _] = b.monsters[0].position();
            p.runtime.physics.axes[0].position = x as f32;
            p.runtime.physics.axes[1].position = y as f32;
        }
        p.runtime.resources.now_ms = now;
        b.update(&mut p, &room.collision, now, &[])?;
        let m = &b.monsters[0];
        if m.dingo_guarding() {
            assert_eq!(m.guard_damage(100), 20);
            assert!(m.guard_regeneration().is_some());
            guarding = true;
        } else if guarding {
            assert_eq!(m.guard_damage(100), 100);
            assert!(m.guard_regeneration().is_none());
            return Ok(());
        }
    }
    anyhow::bail!("Dingo guard transition failed, entered {guarding}")
}

/// 亨普利的震地不依赖近身框，验证玩家高度零和一、单次回调及原震屏参数。
#[test]
fn underfoot_humpri_ground() -> Result<()> {
    for z in [0, 1] {
        let (pvf, room, mut b, _) = placement_fixture(6613, 3, 54)?;
        b.install_control(11, None, 0);
        let mut p = actor(&pvf, 11, [100, 190, 0])?;
        p.runtime.controlling = true;
        p.update(0, &Default::default(), Some(&room.collision))?;
        p.runtime.physics.axes[2].position = z as f32;
        let before = p.runtime.hp.value;
        let m = &mut b.monsters[0];
        m.position = [650., 190., 0.];
        m.switch(State::Attack(m.data.attack_slot(0).unwrap()), 0)?;
        for now in (0..=4000).step_by(20) {
            p.runtime.resources.now_ms = now;
            b.update(&mut p, &room.collision, now, &[])?;
            if b.monsters[0].attack_motion.emitted != 0 {
                break;
            }
        }
        assert!(
            b.monsters[0]
                .objects
                .outputs
                .iter()
                .any(|v| matches!(v.3, crate::action::Command::Shake([10, 500])))
        );
        assert_eq!(p.runtime.hp.value < before, z == 0);
        assert_eq!(!b.effects.is_empty(), z == 0);
    }
    Ok(())
}

/// 亨普利在控制端越过指定帧，远处的受体席位只结算一次，非控制席和空中坐标无效。
#[test]
fn underfoot_humpri_ground_peer() -> Result<()> {
    let (pvf, room, mut host, group) = placement_fixture(6613, 3, 54)?;
    let (_, _, mut guest, _) = placement_fixture(6613, 3, 54)?;
    host.install_control(11, Some(group), 0);
    guest.install_control(22, Some(group), 0);
    for b in [&mut host, &mut guest] {
        let m = &mut b.monsters[0];
        m.set_master(Some(11), 0);
        m.position = [650., 190., 0.];
        m.switch(State::Attack(m.data.attack_slot(0).unwrap()), 0)?;
    }
    let mut a = actor(&pvf, 11, [100, 190, 0])?;
    let mut b = actor(&pvf, 22, [110, 190, 0])?;
    for p in [&mut a, &mut b] {
        p.runtime.controlling = true;
        p.update(0, &Default::default(), Some(&room.collision))?;
    }
    let before = b.runtime.hp.value;
    for now in (0..=4000).step_by(20) {
        a.runtime.resources.now_ms = now;
        b.runtime.resources.now_ms = now;
        host.update(&mut a, &room.collision, now, &[&b])?;
        if let Some(hit) = host
            .hits
            .iter()
            .find(|p| Some(p.target) == b.runtime.network_identity)
        {
            let p = HitPacket::decode_body(&hit.encode_body())?;
            assert_eq!(p.contact_remaining[2..], [100; 3]);
            let mut invalid = p.clone();
            invalid.contact_remaining[1] = 1;
            assert_eq!(
                guest.receive_native_contact(11, &invalid, &mut b, &room.collision, now)?,
                Some(false)
            );
            assert_eq!(
                guest.receive_native_contact(22, &p, &mut b, &room.collision, now)?,
                Some(false)
            );
            assert_eq!(b.runtime.hp.value, before);
            assert_eq!(
                guest.receive_native_contact(11, &p, &mut b, &room.collision, now)?,
                Some(true)
            );
            let after = b.runtime.hp.value;
            assert!(after < before && !guest.effects.is_empty());
            assert_eq!(
                guest.receive_native_contact(11, &p, &mut b, &room.collision, now)?,
                Some(false)
            );
            assert_eq!(b.runtime.hp.value, after);
            return Ok(());
        }
    }
    anyhow::bail!("missing 13")
}

/// 头骨落地再击、空中再击和落地清计数都使用同一个 09 对象，逐字段核对另一端。
#[test]
fn underfoot_skeleton_head_motion() -> Result<()> {
    use dnf_protocol::peer::SetParticlePacket;
    let (pvf, room, _, _) = placement_fixture(6604, 0, 54)?;
    let shot = Projectile::load(&pvf, 30540, "monster/skeleton/particle/head.ptl")?;
    let mut host = crate::passive_object::ObjectWorld::default();
    let mut guest = crate::passive_object::ObjectWorld::default();
    let id = [dnf_protocol::peer::passive_network(0), 7];
    for (w, remote) in [(&mut host, false), (&mut guest, true)] {
        let o = shot.fire(w, 0, [300, 190, 0], true, 0, [0; 2])?;
        if remote {
            o.receive_projectile(id);
        } else {
            o.peer_id = Some(id);
        }
        w.take_messages();
    }
    for now in 1..=3 {
        host.instances[0].strike_head(100, now)?;
        let messages = host.take_messages();
        assert_eq!(messages.len(), 1);
        let p = SetParticlePacket::decode_body(&messages[0].body)?;
        let mut wrong = p.clone();
        wrong.motion.as_mut().unwrap().0[72] ^= 1;
        assert!(!guest.receive_monster_particle(&wrong, &room.collision, now)?);
        assert!(guest.receive_monster_particle(&p, &room.collision, now)?);
        assert!(!guest.receive_monster_particle(&p, &room.collision, now)?);
        assert_eq!(host.instances[0].position(), guest.instances[0].position());
        assert_eq!(host.instances[0].position()[2], now);
        assert!(guest.take_messages().is_empty());
    }
    host.instances[0].strike_head(100, 4)?;
    assert!(host.take_messages().is_empty());
    for now in (20..=400).step_by(20) {
        for world in [&mut host, &mut guest] {
            world.advance(now, [300, 190, 0], true)?;
        }
    }
    assert_eq!(host.instances[0].position(), guest.instances[0].position());
    assert_eq!(host.instances[0].position()[2], 0);
    assert!(!host.instances[0].attack_enabled);
    host.instances[0].strike_head(600, 401)?;
    let p = SetParticlePacket::decode_body(&host.take_messages()[0].body)?;
    assert!(guest.receive_monster_particle(&p, &room.collision, 401)?);
    Ok(())
}

/// 仅改变生命、目标距离及实际受伤累计值，等待控制端自行选择锤王和无头骑士的条件槽。
#[test]
fn underfoot_boss_conditional_ai() -> Result<()> {
    for (map, row, level, wanted, dx, dy) in [
        (4806, 0, 53, 3, 240, 40),
        (4806, 0, 53, 4, 100, 0),
        (6615, 4, 54, 4, 170, 0),
        (6615, 4, 54, 5, 210, 45),
    ] {
        let (pvf, room, mut b, _) = placement_fixture(map, row, level)?;
        b.install_control(11, None, 0);
        let mut p = actor(&pvf, 11, [300, 190, 0])?;
        p.runtime.hit_enabled = false;
        p.runtime.damage.random.borrow_mut().seed = 123;
        let mut seen = BTreeSet::new();
        for now in (0..=45000).step_by(20) {
            let m = &mut b.monsters[0];
            if now == 0 {
                m.hp = m.max_hp() / 4;
            }
            if map == 4806 && wanted == 4 && now % 1000 == 0 {
                m.native_damage_contact(6001);
            }
            let [x, y, _] = m.position();
            p.runtime.physics.axes[0].position =
                (x + if x + dx < room.collision.columns() as i32 * 16 {
                    dx
                } else {
                    -dx
                }) as f32;
            p.runtime.physics.axes[1].position = (y + dy) as f32;
            p.runtime.resources.now_ms = now;
            b.update(&mut p, &room.collision, now, &[])?;
            let m = &b.monsters[0];
            if let State::Attack(i) = m.state {
                seen.insert(m.data.skills[i].index);
                if seen.contains(&wanted) {
                    break;
                }
            }
        }
        assert!(
            seen.contains(&wanted),
            "MAP {map} expected {wanted}, got {seen:?}"
        );
    }
    Ok(())
}

/// 7007 的暗花按真实地图行装配，保持满血排除模式 25，等待第三列抽样自然选中 Eat。
#[test]
fn underfoot_marve_natural() -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(7007, 5, 47)?;
    let world = marve_flowers(&pvf)?;
    let [x, y, _] = world
        .instances
        .first()
        .context("missing dark flower")?
        .position();
    let first = &battle.monsters[0];
    let (data, info, hostile) = (first.data.clone(), first.info.clone(), first.hostile);
    let mut p = actor(&pvf, 11, [x - 120, y, 0])?;
    p.runtime.hit_enabled = false;
    let mut seen = BTreeSet::new();
    // 原第三项只有 1%，不改变概率。每个固定种子从同一份地图摆放重新生成，分开统计。
    for seed in 1..=128 {
        let now0 = (seed - 1) * 10020;
        let mut m = Monster::spawn(data.clone(), info.clone(), [x + 10, y, 0], hostile, now0)?;
        m.hp = m.max_hp();
        m.right = false;
        battle.monsters = vec![m];
        battle.install_control(11, None, now0);
        p.runtime.damage.random.borrow_mut().seed = seed as u32;
        for now in (now0..=now0 + 10000).step_by(20) {
            p.runtime.resources.now_ms = now;
            battle.install_attack_targets(Some(&world));
            battle.update(&mut p, &room.collision, now, &[])?;
            let m = &battle.monsters[0];
            if let State::Attack(i) = m.state {
                assert_eq!(m.hp, m.max_hp());
                seen.insert(m.data.skills[i].index);
                if m.data.skills[i].index == 3 {
                    assert!(m.attack_kind(
                        &m.data.skills[i],
                        &m.data.attack_kinds[3],
                        battle.map_targets.iter(),
                        || 0
                    ));
                    return Ok(());
                }
            }
        }
    }
    anyhow::bail!("未自然选择 Eat，原槽 {seen:?}，暗花 {x},{y}")
}

/// 7007 的原 Eat 动作与暗花底座相交，控制端分期恢复，观察端只提交一次接触和表现。
#[test]
fn underfoot_marve_eat_peer() -> Result<()> {
    let (pvf, _, mut host, group) = placement_fixture(7007, 5, 47)?;
    let (_, _, mut guest, _) = placement_fixture(7007, 5, 47)?;
    host.install_control(11, Some(group), 0);
    guest.install_control(22, Some(group), 0);
    let maps = MapCatalog::load(&pvf)?;
    let (row, &[_, x, y, z]) = maps.maps[&7007]
        .map
        .passive_objects
        .iter()
        .enumerate()
        .find(|(_, a)| a[0] == 799)
        .context("missing dark flower")?;
    let mut a = ObjectWorld::default();
    let mut b = ObjectWorld::default();
    for (battle, world, remote) in [(&mut host, &mut a, false), (&mut guest, &mut b, true)] {
        world.install_map_control(Arc::from([]), remote);
        world.create_stationary(
            ObjectDefinition::load(&pvf, 799)?.into(),
            [x, y, z],
            true,
            47,
            0,
            (MAP_OBJECT_NETWORK, Some(row.try_into()?)),
        )?;
        let o = &world.instances[0];
        let d = o.damage_boxes().first().context("missing flower box")?;
        let m = &mut battle.monsters[0];
        m.set_master(Some(11), 0);
        m.hp = m.max_hp() / 4;
        m.right = true;
        m.switch(State::Attack(m.data.attack_slot(3).unwrap()), 0)?;
        let (frame, h) = m
            .animation
            .clip
            .frames
            .iter()
            .enumerate()
            .find_map(|(f, a)| a.attack_boxes.first().map(|v| (f, *v)))
            .context("missing Eat frame")?;
        // ADB2A0 只定位时钟，ADABE0 采样后才能交给独立的 MAP 判交入口。
        m.animation
            .sample_elapsed(m.animation.GetFrameStartTime(frame as i32) + 1, 0)?;
        assert_eq!(m.animation.frame, Some(frame));
        assert!(
            m.data.skills[m.data.attack_slot(3).unwrap()]
                .attack_at(m.attack_body(), frame)
                .is_some_and(|a| a.attack_enemy)
        );
        assert_eq!(o.object_flags(), 0x221);
        assert!(o.network_identity().is_some());
        m.position = [
            (x + d[0] + d[3] / 2 - h[0] - h[3] / 2) as f32,
            (y + d[1] + d[4] / 2 - h[1] - h[4] / 2) as f32,
            0.,
        ];
    }
    let mut hits = vec![];
    let mut p = actor(&pvf, 11, [x, y, 0])?;
    for now in [0, 1] {
        host.attack_room_traps(&mut p, &mut a, &mut hits, now)?;
    }
    assert_eq!(hits.len(), 1);
    let hit = HitPacket::decode_body(&hits[0].encode_body())?;
    assert!(!guest.receive_room_trap_hit(22, &mut b, &hit, 0)?);
    assert!(guest.receive_room_trap_hit(11, &mut b, &hit, 0)?);
    assert!(!guest.receive_room_trap_hit(11, &mut b, &hit, 0)?);
    for (battle, world, control) in [(&mut host, &a, true), (&mut guest, &b, false)] {
        assert_eq!(world.instances[0].object_flags(), 0x21);
        assert!(world.instances[0].attached.is_empty());
        let m = &mut battle.monsters[0];
        assert_eq!(m.recovery.len(), 1);
        let before = m.hp;
        for now in [0, 125, 250] {
            m.advance_resources(now, control)?;
            if now == 125 && control {
                assert!(m.hp > before && m.hp < before * 2);
            }
        }
        assert_eq!(m.hp, if control { before * 2 } else { before });
        assert!(m.sync.delayed.is_empty());
        for now in (0..=3000).step_by(20) {
            m.advance_healing(&mut p, now)?;
        }
        assert!(m.recovery.is_empty());
        assert_eq!(
            m.native
                .sounds
                .iter()
                .filter(|&&s| s == "HP_RECOVERED")
                .count(),
            1
        );
    }
    Ok(())
}

/// 真实攻击逐帧经过角色判交与停顿。近身、空挥、撞墙及中途受阻都不能把减速变成反向移动。
#[test]
fn underfoot_charge_collision() -> Result<()> {
    use crate::world::PassiveObjectCollision;
    let knights = (4801..=4805).flat_map(|map| [(map, 0, 50, 0), (map, 0, 50, 1)]);
    let king = [0, 1, 4].map(|slot| (4806, 0, 53, slot));
    let cats = [(5201, 0, 52, 0), (5204, 0, 52, 0), (5204, 3, 52, 0)];
    for (map, row, level, slot) in knights.chain(king).chain(cats) {
        let (pvf, room, initial, _) = placement_fixture(map, row, level)?;
        let maps = MapCatalog::load(&pvf)?;
        // 在真实 MAP 上找一段连续通行区域。怪物宽度、障碍物和两侧的边界均来自当前房间。
        let m = &initial.monsters[0];
        let y = 235;
        let mut foot = m.footprint();
        let mut left = 0;
        let mut lane = 0..0;
        for x in 0..=room.collision.columns() as i32 * 16 {
            foot.position = [x, y, 0];
            if !room.collision.can_place_instance(&foot, m.data.floating_height, &[], &m.passage) {
                if x - left > lane.end - lane.start {
                    lane = left..x;
                }
                left = x + 1;
            }
        }
        let center = (lane.start + lane.end) / 2;
        assert!(lane.len() > 200, "map {map} lane {lane:?}");
        for sign in [-1, 1] {
            for case in ["near", "miss", "wall", "object"] {
                let mut collision = room.collision.clone();
                let mut battle = Battle::load(&pvf, &maps, &room, false, 0)?;
                battle.install_control(11, None, 0);
                let m = &mut battle.monsters[0];
                let now = super::monster_audit::awaken_knight(m)?;
                // 风守卫从显形后的攻击开始测，避开独立的 11h 随机瞬移。
                m.knight_contact(now);
                let attack = m.data.attack_slot(slot).context("missing charge")?;
                m.last = Some(now);
                m.right = sign > 0;
                let limit = if sign < 0 { lane.start } else { lane.end - 1 };
                let start = if case == "wall" { limit - sign * 60 } else { center };
                if case == "object" {
                    collision.passive_objects.push(PassiveObjectCollision::new(
                        [start + sign * 100, y, 0], Some([20, 30]), Some("[do not pass]"), None,
                    ).unwrap());
                }
                m.position = [start as f32, y as f32, 0.];
                m.switch(State::Attack(attack), now)?;
                let target = [start + sign * 55, if case == "miss" { y + 90 } else { y }, 0];
                let mut player = PlayerCharacter::load_job(&pvf, 0, target.map(|v| v as f32), 0, 0, 60, 0)?;
                player.runtime.network_identity = Some([0x111, 11]);
                player.runtime.damage.clock = || 0;
                player.runtime.controlling = true;
                player.update(now, &Default::default(), Some(&collision))?;
                let mut previous = start;
                let mut packet = None;
                let owner = [0x111, 11];
                let mut blocked = false;
                let mut hit = false;
                let mut finished = false;
                for elapsed in (0..=3000).step_by(16) {
                    player.runtime.resources.now_ms = now + elapsed;
                    battle.update(&mut player, &collision, now + elapsed, &[])?;
                    let m = &mut battle.monsters[0];
                    // 结束当帧 AI 可能重选同一个槽，05 仍会重新发出。只检查本次攻击。
                    if m.state != State::Attack(attack) || (elapsed > 0 && m.state_changed) {
                        finished = true;
                        break;
                    }
                    let x = m.position()[0];
                    assert!((x - previous) * sign >= 0,
                        "map {map} slot {slot} {case} {sign} at {elapsed}ms {previous} -> {x}");
                    hit |= m.consumed;
                    // 受阻后 04 的增量仍须记录同方向的剩余减速，不能出现速度为零且还在减速的组合。
                    let mut messages = Vec::new();
                    m.collect(owner, [0; 2], now + elapsed, &mut messages)?;
                    for msg in messages.iter().filter(|msg| msg.opcode == MOTION) {
                        if let Some(ObjectMessage::Motion(p)) =
                            ObjectMessage::decode(msg, [0; 2], owner, |_| packet)? {
                            packet = Some(p);
                        }
                    }
                    let motion = packet.context("missing monster motion")?;
                    // 521CA0 的增量按十分之一单位比较，未变化的分量继承上一包。
                    assert!((motion.position[0] - m.position[0]).abs() < 0.1);
                    if motion.acceleration[0] != 0 {
                        assert!(motion.velocity[0] * sign as f32 > 0.);
                        let mut next = m.footprint();
                        next.position[0] += sign;
                        blocked |= x == previous && motion.remaining[0] > 0
                            && !collision.can_place_instance(&next, m.data.floating_height, &[], &m.passage);
                    }
                    previous = x;
                }
                eprintln!("map {map} slot {slot} {case} {sign} {start} -> {previous} limit {limit} hit {hit} blocked {blocked}");
                assert!(finished && previous != start, "map {map} slot {slot} {case} {sign} finished={finished}");
                if case == "wall" {
                    assert_eq!(previous, limit);
                }
                if matches!(case, "wall" | "object") {
                    assert!(blocked);
                }
                if map <= 4805 {
                    assert_eq!(hit, case != "miss", "map {map} slot {slot} {case} {sign}");
                }
            }
        }
    }
    Ok(())
}

/// 50195D 先于 501967。在三秒普通攻击门之前，用原房间及 799 检查坐标边界、状态顺序和接收端。
#[test]
fn underfoot_marve_destination_attack() -> Result<()> {
    for (dx, dy) in [(10, 10), (-10, -10), (11, 0), (0, -11)] {
        let (pvf, room, mut host, group) = placement_fixture(7007, 5, 47)?;
        let (_, _, mut guest, _) = placement_fixture(7007, 5, 47)?;
        let world = marve_flowers(&pvf)?;
        let [x, y, _] = world.instances[0].position();
        for (battle, local) in [(&mut host, 11), (&mut guest, 22)] {
            battle.install_control(local, Some(group), 0);
            battle.install_attack_targets(Some(&world));
            let m = &mut battle.monsters[0];
            m.set_master(Some(11), 0);
            m.position = [(x + dx) as f32, (y + dy) as f32, 0.];
            m.hp = m.max_hp() / 2 - 1;
            m.right = dx <= 0;
        }
        let mut p = actor(&pvf, 11, [x - 120, y, 0])?;
        p.runtime.hit_enabled = false;
        let stopped = dx.abs() <= 10 && dy.abs() <= 10;
        let mut states = vec![];
        for now in [340, 360] {
            p.runtime.resources.now_ms = now;
            host.update(&mut p, &room.collision, now, &[])?;
            let m = &mut host.monsters[0];
            let mut out = vec![];
            m.collect([0x111, 11], [0; 2], now, &mut out)?;
            for msg in out.iter().filter(|v| v.opcode == 5) {
                let obj = ObjectMessage::decode(msg, [0; 2], [0x111, 11], |_| None)?.unwrap();
                if let ObjectMessage::State(ref packet) = obj {
                    states.push((packet.state, packet.arguments.clone()));
                }
                assert!(guest.monsters[0].receive(&room.collision, obj)?);
            }
            if now == 340 {
                assert!(states.iter().any(|e| e.0 == 17));
                assert!(!states.iter().any(|e| e.0 == 8));
                assert_eq!(m.native_ai_mode.mode, 25);
            }
        }
        let m = &host.monsters[0];
        let requested: Vec<_> = states
            .into_iter()
            .filter(|r| matches!(r.0, 8 | 17))
            .collect();
        let mut expected = vec![(17, vec![x, y])];
        if stopped {
            expected.push((8, vec![3]));
        }
        assert_eq!(requested, expected, "偏移 {dx},{dy}");
        for monster in [&*m, &guest.monsters[0]] {
            assert_eq!(monster.native_ai_mode.mode, if stopped { 13 } else { 25 });
            assert_eq!(
                monster.state == State::Attack(monster.data.attack_slot(3).unwrap()),
                stopped
            );
        }
    }
    Ok(())
}

/// 50B83F 在选取方向之后写相同优先级。分开验证 17 和 8(3) 都可被稍后的普通攻击覆盖。
#[test]
fn underfoot_marve_order() -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(7007, 5, 47)?;
    let world = marve_flowers(&pvf)?;
    let [x, y, _] = world.instances[0].position();
    let first = &battle.monsters[0];
    let (data, info, hostile) = (first.data.clone(), first.info.clone(), first.hostile);
    let mut p = actor(&pvf, 11, [x - 150, y + 40, 0])?;
    p.runtime.hit_enabled = false;
    p.runtime.damage.clock = || 0;
    for (step, received) in [false, true].into_iter().enumerate() {
        let start = step as i32 * 5000;
        let mut m = Monster::spawn(data.clone(), info.clone(), [x + 10, y, 0], hostile, start)?;
        m.hp = m.max_hp() / 4;
        m.right = false;
        battle.monsters = vec![m];
        battle.install_control(11, None, start);
        battle.install_attack_targets(Some(&world));
        let m = &mut battle.monsters[0];
        m.control.target = Some(crate::action::Key::Character([0x111, 11]));
        if received {
            assert!(m.accept_object_goal([x, y], start + 340)?);
            assert!(m.destination_callback_due(start + 3001));
        }
        let now = start + 3001;
        p.runtime.damage.random.borrow_mut().seed = 1;
        p.runtime.resources.now_ms = now;
        battle.update(&mut p, &room.collision, now, &[])?;
        let m = &battle.monsters[0];
        assert_eq!(m.state, State::Attack(m.data.attack_slot(1).unwrap()));
        assert!(m.native_ai_mode.pending_goal.is_none());
        assert_ne!(m.native_ai_mode.mode, 25);
    }
    Ok(())
}
