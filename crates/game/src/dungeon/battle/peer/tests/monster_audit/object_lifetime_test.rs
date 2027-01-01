//! 单独记录每个怪物物件的存活区间。不能用怪物本体或同槽其他物件的攻击框充当该物件的命中证据。
use super::*;

#[derive(Default)]
pub(super) struct Trace(BTreeMap<u32, Observation>);

#[derive(Default)]
struct Observation {
    index: i32,
    first: i32,
    last: i32,
    position: [i32; 3],
    attack: bool,
    boxes: bool,
    active: bool,
    ended: bool,
    recorded: bool,
}

impl Trace {
    /// 包含末动作与派生物件；保留观察结束时的坐标，区分出界、停止移动与持续发射。
    pub(super) fn observe(&mut self, m: &Monster, now: i32) {
        for o in &m.objects.instances {
            let row = self.0.entry(o.id).or_insert_with(|| Observation {
                first: now,
                ..Default::default()
            });
            row.index = o.definition.index as i32;
            row.last = now;
            row.position = o.position();
            row.attack |= o.attack.is_some();
            row.boxes |= !o.attack_box_slice().is_empty();
            row.active |=
                o.attack_enabled && o.attack.is_some() && !o.attack_box_slice().is_empty();
            row.recorded |= !o.history.objects.is_empty();
            row.ended = o.animation.as_ref().is_none_or(|a| a.finished);
        }
    }

    /// 在观察窗口末帧仍有记录只标记待核查，不能按统一时限认定泄漏。
    pub(super) fn report(self, elapsed: i32) -> Value {
        Value::Array(
            self.0
                .into_values()
                .map(|o| {
                    json!({
                        "obj": o.index, "age": o.last - o.first, "live": o.last == elapsed,
                        "end": o.ended, "pos": o.position, "atk": o.attack,
                        "boxes": o.boxes, "active": o.active, "history": o.recorded,
                    })
                })
                .collect(),
        )
    }
}

/// 按原地图装载实际摆放。未在地图直接摆放的模板只借用场地和碰撞，保持原等级和槽号。
#[test]
#[ignore = "由 tests/test_monster_object_lifetime.py 提供模板和场地"]
fn monster_object_lifetime() -> Result<()> {
    let dir = std::path::PathBuf::from(std::env::var("MONSTER_OBJECT_AUDIT")?);
    let pvf = crate::test_archive()?;
    let maps = MapCatalog::load(&pvf)?;
    let cases: Vec<([u16; 6], bool)> =
        serde_json::from_slice(&std::fs::read(dir.join("cases.json"))?)?;
    // 对照组只运行逐槽表指定的槽。按原编号、类型、原槽过滤，不复用上一回放的实例。
    let selected = if std::env::var_os("MONSTER_OBJECT_RECHECK").is_some() {
        let rows: BTreeSet<(u16, u16, usize)> =
            serde_json::from_slice(&std::fs::read(dir.join("slots.json"))?)?;
        Some(rows)
    } else {
        None
    };
    let mut output = std::fs::File::create(dir.join("combat.jsonl"))?;
    for (case, isolated) in cases {
        let (room, extra) = if isolated {
            let (room, info, data, mut pos) = isolated_template(&pvf, &maps, case)?;
            // 隔离地图的出生点可能在地面。单独按 MOB 声明的浮空高度复查向下发射的投射物。
            if std::env::var_os("MONSTER_AUDIT_AIRBORNE").is_some() {
                pos[2] = data.floating_height;
            }
            (room, Some((info, data, pos)))
        } else {
            (audit_room(&pvf, &maps, case, 0)?.0, None)
        };
        let load = || -> Result<Battle> {
            let mut battle = Battle::load(&pvf, &maps, &room, false, 0)?;
            if let Some((info, data, pos)) = &extra {
                battle.summon_basis = i32::from(info.monster_level);
                battle
                    .monsters
                    .push(Monster::spawn(data.clone(), info.clone(), *pos, true, 0)?);
            }
            Ok(battle)
        };
        let sample = load()?;
        let m = sample.monsters.first().context("MOB 未装入")?;
        let right = m.position()[0] < room.collision.columns() as i32 * 8;
        for (i, skill) in m.data.skills.iter().enumerate() {
            if let Some(slots) = &selected {
                if !slots.contains(&(case[3], case[5], skill.index)) {
                    continue;
                }
                // 第一组保留原回避和朝向。其余各组切换攻击框中心、浮空和保持站位。
                let mut samples = Vec::new();
                for (facing, probe, placement) in [
                    (right, None, Placement::Ground),
                    (right, Some((37, 30, 0)), Placement::Ground),
                    (!right, Some((251, 160, 0)), Placement::Ground),
                    (right, Some((113, 90, 0)), Placement::Air),
                    (right, Some((157, 90, 0)), Placement::Fixed),
                ] {
                    let mut other = load()?;
                    let mut victim = actor(&pvf, 11, [0; 3])?;
                    samples.push(
                        sample_room(
                            &pvf,
                            &room,
                            &mut other,
                            &mut victim,
                            Some((i, facing)),
                            probe,
                            true,
                            Some(placement),
                        )
                        .with_context(|| format!("{case:?} 槽 {} 站位 {probe:?}", skill.index))?,
                    );
                }
                let report = json!({"case":case, "slot":skill.index, "samples":samples});
                writeln!(output, "{report}")?;
                continue;
            }
            let mut battle = load()?;
            let mut target = actor(&pvf, 11, [0; 3])?;
            let play = simulate_room(
                &pvf,
                &room,
                &mut battle,
                &mut target,
                Some((i, right)),
                None,
                false,
            )
            .unwrap_or_else(|e| json!({"error":format!("{e:#}")}));
            // 落空组只看生命周期。对发射过物件的槽另建可受击目标，保持原攻击框和技能选敌条件。
            let contact = if play["lifetime"]
                .as_array()
                .is_some_and(|objects| !objects.is_empty())
            {
                let mut other = load()?;
                let mut victim = actor(&pvf, 11, [0; 3])?;
                Some(
                    simulate_room(
                        &pvf,
                        &room,
                        &mut other,
                        &mut victim,
                        Some((i, right)),
                        None,
                        true,
                    )
                    .unwrap_or_else(|e| json!({"error":format!("{e:#}")})),
                )
            } else {
                None
            };
            let report = json!({"case":case,"slot":skill.index,"play":play,"contact":contact});
            writeln!(output, "{report}")?;
        }
    }
    Ok(())
}

/// TrapMove 只悬挂机关。Attack 的 SEND DO BEHAVIOR 才使机关降落、在 ETC 1 召唤并销毁。
#[test]
fn monster_trap_signal() -> Result<()> {
    let (pvf, maps) = super::super::antberr_archive();
    let mut previous: Option<dnf_protocol::peer::SummonPacket> = None;
    for (map, row, mob) in [(16103, 4, 61119), (16103, 6, 61121), (16105, 0, 61122)] {
        let (room, mut battle, group) = super::super::placement_with_maps(pvf, maps, map, row, 60)?;
        battle.install_control(11, Some(group), 0);
        let m = &mut battle.monsters[0];
        assert_eq!(m.info.monster_index, mob);
        m.set_master(Some(11), 0);
        let [x, y, _] = m.position();
        let target = super::super::candidate_test::character(11, 0, [x - 70, y, 0]);
        let mut player = actor(pvf, 11, target.position)?;
        player
            .objects
            .install_scene([0x111, 11], false, Arc::from([target]));
        m.right = false;
        m.control.target = Some(target.key);
        m.switch(State::Attack(m.data.attack_slot(0).unwrap()), 0)?;
        let mut scene = crate::particle_scene::ParticleScene::default();
        let mut traps = BTreeSet::new();
        let mut actions = BTreeMap::new();
        let mut calls = Vec::new();
        for now in (0..=8500).step_by(20) {
            player.runtime.resources.now_ms = now;
            let m = &mut battle.monsters[0];
            m.next_think = i32::MAX;
            m.next_attack = i32::MAX;
            m.next_destination = i32::MAX;
            if now == 4000 {
                assert_eq!(traps.len(), 1, "MOB {mob}，动作 {actions:?}");
                assert!(
                    m.objects
                        .instances
                        .iter()
                        .any(|o| o.definition.index == 8562 && !o.dead)
                );
                assert!(calls.is_empty());
                m.switch(State::Attack(m.data.attack_slot(1).unwrap()), now)?;
            }
            battle.update(&mut player, &room.collision, now, &[])?;
            battle.resolve_monster_summons(pvf, &room.collision, &mut player, &mut scene, now)?;
            for o in &battle.monsters[0].objects.instances {
                if o.definition.index == 8562 {
                    traps.insert(o.local_identity());
                    actions
                        .entry(o.action_pair()?)
                        .or_insert((now, o.position()));
                    assert!(o.attack.is_none());
                    // 把上一个机关的合法召唤放回本实例的悬挂、下落两阶段，不得提前承认 ETC 1。
                    if matches!(now, 3000 | 4500) && let Some(mut early) = previous.clone() {
                        assert_eq!(o.action_pair()?, if now == 3000 { [0, 0] } else { [10, 0] });
                        early.source = o.local_identity();
                        assert!(battle.active_summon_source(11, 0, &early, now)?.is_none());
                    }
                }
            }
            for msg in std::mem::take(&mut battle.summons.last_messages) {
                let packet = dnf_protocol::peer::SummonPacket::decode_body(&msg.body)?;
                if traps.contains(&packet.source) {
                    let summoned = &packet.monsters[0];
                    assert!(matches!(summoned.index, 13 | 14 | 50071 | 15 | 12 | 5004));
                    assert_eq!(
                        (summoned.level, packet.team, summoned.position[2]),
                        (60, 100, 30)
                    );
                    let jump = crate::action::JumpOut::decode(&summoned.data)?;
                    assert_eq!(jump.values, [0, 0, 50]);
                    assert_eq!(jump.directions, [MovementDirection::Left, MovementDirection::Up]);
                    calls.push(summoned.index);
                    previous = Some(packet);
                }
            }
            battle.finish_solo_frame()?;
        }
        assert!(
            actions.contains_key(&[10, 1]),
            "MOB {mob}，动作 {actions:?}"
        );
        assert!(
            !battle.monsters[0]
                .objects
                .instances
                .iter()
                .any(|o| o.definition.index == 8562 && !o.dead),
            "{actions:?}"
        );
        assert_eq!(calls.len(), 1, "MOB {mob}，动作 {actions:?}");
    }
    Ok(())
}

/// 同名模板 61335 不能代替 Stay 中检查的 61328。另放一位满足条件的目标后才应有电球。
#[test]
fn monster_cypher_waits_for_ally() -> Result<()> {
    let (pvf, maps) = super::super::antberr_archive();
    let (room, caller, data, pos) = isolated_template(pvf, maps, [1, 10, 0, 61335, 30, 0])?;
    let (_, mut ally, template, _) = isolated_template(pvf, maps, [61, 11217, 3, 61328, 59, 3])?;
    ally.monster_unique_id = caller.monster_unique_id + 1;
    for present in [false, true] {
        let mut battle = Battle::load(pvf, maps, &room, false, 0)?;
        battle
            .monsters
            .push(Monster::spawn(data.clone(), caller.clone(), pos, true, 0)?);
        if present {
            let mut second = Monster::spawn(template.clone(), ally.clone(), pos, true, 0)?;
            second.switch(State::Waiting, 0)?;
            battle.monsters.push(second);
        }
        battle.install_control(11, None, 0);
        let mut player = actor(pvf, 11, [pos[0] - 90, pos[1], 0])?;
        let target = super::super::candidate_test::character(11, 0, player.runtime.position());
        player
            .objects
            .install_scene([0x111, 11], false, Arc::from([target]));
        player.runtime.hit_enabled = false;
        let m = &mut battle.monsters[0];
        m.control.target = Some(target.key);
        m.switch(State::Attack(data.attack_slot(5).unwrap()), 0)?;
        let mut issued = BTreeSet::new();
        let mut electric = false;
        for now in (0..=12000).step_by(20) {
            player.runtime.resources.now_ms = now;
            for m in &mut battle.monsters {
                m.next_think = i32::MAX;
                m.next_attack = i32::MAX;
                m.next_destination = i32::MAX;
            }
            battle.update(&mut player, &room.collision, now, &[])?;
            battle.resolve_last_actions(pvf, &room.collision, &mut player, now)?;
            for o in &battle.monsters[0].objects.instances {
                if o.definition.index == 8035 {
                    issued.insert(o.id);
                }
                electric |= o.definition.index == 8036;
            }
        }
        assert_eq!(issued.len(), 15);
        assert_eq!(electric, present);
    }
    Ok(())
}

/// 8069 的两帧只有受击框。保留落地后的树，让角色用原版带攻击框的物件实际破坏它。
#[test]
fn monster_junk_tree_durability() -> Result<()> {
    let (pvf, room, mut battle, group) = placement_fixture(16107, 0, 60)?;
    battle.install_control(11, Some(group), 0);
    let m = &mut battle.monsters[0];
    assert_eq!(m.info.monster_index, 61341);
    m.set_master(Some(11), 0);
    let [x, y, _] = m.position();
    let point = [x + 90, y, 0];
    let mut player = actor(&pvf, 11, point)?;
    let target = super::super::candidate_test::character(11, 0, point);
    player
        .objects
        .install_scene([0x111, 11], false, Arc::from([target]));
    m.right = true;
    m.control.target = Some(target.key);
    m.switch(State::Attack(m.data.attack_slot(1).unwrap()), 0)?;
    let mut scene = crate::particle_scene::ParticleScene::default();
    let mut seen = false;
    for now in (0..=3000).step_by(20) {
        player.runtime.resources.now_ms = now;
        battle.monsters[0].next_think = i32::MAX;
        battle.monsters[0].next_attack = i32::MAX;
        battle.update(&mut player, &room.collision, now, &[])?;
        battle.resolve_monster_summons(&pvf, &room.collision, &mut player, &mut scene, now)?;
        if let Some(o) = battle.monsters[0]
            .objects
            .instances
            .iter()
            .find(|o| o.definition.index == 8069)
        {
            seen |= o.position()[2] > 20;
            assert!(o.attack_box_slice().is_empty());
        }
    }
    let tree = battle.monsters[0]
        .objects
        .instances
        .iter()
        .find(|o| o.definition.index == 8069)
        .context("树未落地")?;
    assert!(seen && !tree.dead && !tree.attack_enabled);
    assert_eq!(tree.hp, Some(1));
    let id = tree.peer_id.context("缺少树的物件身份")?;
    let fire = Arc::new(crate::passive_object::ObjectDefinition::load(&pvf, 40006)?);
    player.objects.create_stationary(
        fire,
        tree.position(),
        true,
        7,
        3000,
        (dnf_protocol::peer::passive_network(0), Some(801)),
    )?;
    battle.attack_grabbing_legs(&mut player, true)?;
    assert_eq!(battle.hits.iter().filter(|p| p.target == id).count(), 1);
    let m = &mut battle.monsters[0];
    m.objects.advance(3020, m.position(), m.right)?;
    assert!(
        !m.objects
            .instances
            .iter()
            .any(|o| o.peer_id == Some(id) && !o.dead)
    );
    Ok(())
}

/// 8587 末动作触发的逆向罩按自身队伍过滤，检查边界、完整持续、消退和清除保护。
#[test]
fn monster_guard_reverse() -> Result<()> {
    let (pvf, room, mut battle, group) = placement_fixture(16305, 3, 60)?;
    battle.install_control(11, Some(group), 0);
    let m = &mut battle.monsters[0];
    let owner = m.identity();
    let point = m.position();
    let mut target = actor(&pvf, 11, point)?;
    m.publish_stationary(
        &mut target,
        &mut battle.summons,
        0,
        false,
        0,
        owner,
        crate::passive_object::ObjectDefinition::load(&pvf, 8588)?.into(),
        point,
        dnf_protocol::peer::ObjectDirection::Neutral,
        60,
        false,
    )?;
    let team = m.team();
    assert_ne!(team, target.runtime.combat_team());
    let o = &mut m.objects.instances[0];
    assert_eq!(o.hp, Some(3000));
    assert_eq!(o.attached.len(), 2);
    o.team = Some(team.into());
    for now in (20..=800).step_by(20) {
        m.objects
            .advance_on_map(now, point, true, Some(&room.collision))?;
    }
    for (dx, z, expected) in [
        (100, 150, true),
        (101, 0, false),
        (0, 151, false),
        (0, 0, true),
    ] {
        target.runtime.physics.axes[0].position = (point[0] + dx) as f32;
        target.runtime.physics.axes[2].position = z as f32;
        battle.refresh_player_guards(&mut target, &[])?;
        assert_eq!(target.runtime.common_skills.nen_guard, expected);
        assert!(!battle.monsters[0].nen_guard);
    }
    battle.monsters[0].objects.instances[0].team = Some(target.runtime.combat_team().into());
    battle.refresh_player_guards(&mut target, &[])?;
    assert!(!target.runtime.common_skills.nen_guard && battle.monsters[0].nen_guard);
    for now in (820..=4400).step_by(20) {
        battle.monsters[0]
            .objects
            .advance_on_map(now, point, true, Some(&room.collision))?;
        battle.refresh_player_guards(&mut target, &[])?;
        assert_eq!(battle.monsters[0].objects.instances.is_empty(), now == 4400);
        if now == 4000 {
            assert!(battle.monsters[0].nen_guard);
        }
        if now >= 4200 {
            assert!(!battle.monsters[0].nen_guard);
        }
    }
    Ok(())
}

/// 6B9594 在首个落地帧派生且只派生一次。固定创建号和伤害来源，远端需等原 17h。
#[test]
fn monster_fire_missile() -> Result<()> {
    use crate::passive_object::ObjectDefinition;
    use dnf_protocol::peer::{StationaryObjectPacket, passive_network};
    let (pvf, maps) = super::super::antberr_archive();
    for (index, child) in [
        (30047, 30048),
        (30049, 30050),
        (30263, 40003),
        (30266, 40003),
        (40001, 40003),
    ] {
        let (_, mut host, group) = placement_with_maps(pvf, maps, 1001, 0, 6)?;
        let (_, mut peer, _) = placement_with_maps(pvf, maps, 1001, 0, 6)?;
        host.install_control(11, Some(group), 0);
        peer.install_control(22, Some(group), 0);
        let mut player = actor(pvf, 11, [300, 190, 0])?;
        let owner = host.monsters[0].identity();
        let net = passive_network(0);
        let parent = [net, 100];
        for (battle, remote) in [(&mut host, false), (&mut peer, true)] {
            let m = &mut battle.monsters[0];
            m.objects
                .install_scene(owner, remote, Arc::from([m.instance_candidate()]));
            m.objects.create_stationary(
                ObjectDefinition::load(pvf, index)?.into(),
                [300, 190, 60],
                index == 30047,
                5,
                0,
                (net, Some(parent[1])),
            )?;
            let o = &mut m.objects.instances[0];
            assert!(o.followup(true).is_none());
            o.native_particles(&mut player.particles, 20)?;
            assert_eq!(o.motion_emitters.len(), 2);
            player.particles.advance_motion_emitters(o, 20)?;
            o.motion.position[2] = 0.;
            if !remote {
                m.objects.published.insert(parent);
            }
        }
        let m = &mut host.monsters[0];
        for _ in 0..2 {
            m.publish_followup_range(&mut player, &mut host.summons, 0, true, 40, false)?;
        }
        assert_eq!(host.summons.created.len(), 1);
        let packet = StationaryObjectPacket::<0>::decode_body(&host.summons.created[0].body)?;
        assert_eq!(
            (
                packet.index,
                packet.parameter,
                packet.owner,
                packet.direction
            ),
            (child, 5, Some(parent), (index == 30047).into())
        );
        let mut wrong = packet.clone();
        wrong.parameter += 1;
        assert!(!peer.receive_followup(11, &wrong, 40)?);
        assert!(peer.receive_followup(11, &packet, 40)?);
        assert!(!peer.receive_followup(11, &packet, 40)?);
        let remote = &peer.monsters[0].objects.instances[0];
        assert!(!remote.dead && remote.attack_boxes().is_empty());
        assert!(m.objects.instances[0].dead);
        let fire = &m.objects.instances[1];
        assert!(fire.has_native_contact() && !fire.attack_boxes().is_empty());
        m.objects.advance(5000, [300, 190, 0], true)?;
        assert!(m.objects.instances.is_empty());
    }
    Ok(())
}
