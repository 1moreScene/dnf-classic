//! 通过真实地图行号和 PVF 触发器回放孵化、指令和牺牲。
use super::*;
use crate::passive_object::ObjectDefinition;

/// 并行回放只读同一版 PVF 和 MAP，避免重复打开和解析整个目录。
fn archive() -> &'static (Archive, MapCatalog) {
    static DATA: std::sync::LazyLock<(Archive, MapCatalog)> = std::sync::LazyLock::new(|| {
        let pvf = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &dnf_pvf::KeyMaterial::default(),
        )
        .unwrap();
        let maps = MapCatalog::load(&pvf).unwrap();
        (pvf, maps)
    });
    &DATA
}

/// 房间、控制席、攻击动作与其它副本共用同一套入口。
fn hatchery(
    map: u16,
    row: u8,
    level: u8,
) -> Result<(&'static Archive, Room, Battle, dnf_protocol::party::Party)> {
    let (pvf, maps) = archive();
    let (room, battle, group) = placement_with_maps(pvf, maps, map, row, level)?;
    Ok((pvf, room, battle, group))
}

/// 装入这次动作查询的地图物件。全部身份都取自 MAP 的原行号。
fn fixtures(pvf: &Archive, map: u16, keep: impl Fn(i32) -> bool) -> Result<ObjectWorld> {
    let mut world = ObjectWorld::default();
    world.install_map_control(Arc::from([]), false);
    for (row, &[id, x, y, z]) in archive().1.maps[&map]
        .map
        .passive_objects
        .iter()
        .enumerate()
    {
        if !keep(id) {
            continue;
        }
        let def = Arc::new(ObjectDefinition::load(pvf, id.try_into()?)?);
        world.create_stationary(
            def,
            [x, y, z],
            true,
            0,
            0,
            (MAP_OBJECT_NETWORK, Some(row.try_into()?)),
        )?;
    }
    Ok(world)
}

/// 以房间物件构造本帧快照，怪物和玩家由正常更新入口登记。
fn scene(local: &mut PlayerCharacter, world: &ObjectWorld) {
    let objects = world
        .instances
        .iter()
        .filter(|o| !o.dead)
        .map(|o| o.candidate())
        .collect::<Vec<_>>();
    local.objects.install_scene(
        local.runtime.network_identity.unwrap(),
        false,
        objects.into(),
    );
}

/// 四个召唤槽都应在每一个原始落点创建卵。击碎其中一个后，其余各自于帧十九交付一次。
#[test]
fn gbl_hatchery_eggs() -> Result<()> {
    for (slot, egg, level, hp, hatch) in [
        (0, 8535, 30, 400, 253),
        (1, 8537, 30, 600, 61102),
        (2, 8539, 45, 1500, 56101),
        (3, 8539, 40, 1500, 56101),
    ] {
        let (pvf, room, mut battle, _) = hatchery(13031, 5, 50)?;
        battle.install_control(11, None, 0);
        let world = fixtures(pvf, 13031, |id| id == 8536)?;
        let mut expected = world
            .instances
            .iter()
            .map(|o| o.position())
            .collect::<Vec<_>>();
        expected.sort();
        assert!(expected.len() > 1);
        let mut local = actor(pvf, 11, battle.monsters[0].position())?;
        local.runtime.hit_enabled = false;
        scene(&mut local, &world);
        battle.monsters[0].probe_attack(slot, 0)?;
        let mut created = None;
        for now in (0..=5000).step_by(10) {
            local.runtime.resources.now_ms = now;
            battle.update(&mut local, &room.collision, now, &[])?;
            if !battle.monsters[0].objects.instances.is_empty() {
                created = Some(now);
                break;
            }
        }
        let now = created.context("Cast 未产生卵")?;
        let eggs = &battle.monsters[0].objects.instances;
        let mut positions = eggs.iter().map(|o| o.position()).collect::<Vec<_>>();
        positions.sort();
        assert_eq!(positions, expected);
        for o in eggs {
            assert_eq!((o.definition.index, o.level, o.hp), (egg, level, Some(hp)));
            assert!(o.damage_boxes().is_empty());
        }
        let pos = battle.monsters[0].position();
        // 原 ANI 在第零帧和第十帧没有受击框。进入第一帧后才可攻击。
        battle.monsters[0].objects.advance(now + 800, pos, true)?;
        local.runtime.resources.now_ms = now + 800;
        let eggs = &battle.monsters[0].objects.instances;
        assert!(eggs.iter().all(|o| !o.damage_boxes().is_empty()));
        let first = eggs[0].local_identity();
        // 保留原火焰的攻击框，设置必定打碎一只卵的伤害。
        let mut fire = ObjectDefinition::load(pvf, 40006)?;
        fire.attack.as_mut().unwrap().absolute_damage = hp + 1;
        local.objects.create_stationary(
            Arc::new(fire),
            eggs[0].position(),
            true,
            7,
            now + 800,
            (passive_network(0), Some(801)),
        )?;
        battle.attack_grabbing_legs(&mut local, true)?;
        assert_eq!(
            battle.hits.iter().map(|p| p.target).collect::<Vec<_>>(),
            [first]
        );
        assert!(battle.monsters[0].objects.instances[0].dead);
        for delta in [801, 13399, 13400, 14100] {
            let time = now + delta;
            battle.monsters[0].objects.advance(time, pos, true)?;
            battle.resolve_last_actions(pvf, &room.collision, &mut local, time)?;
            if delta < 13400 {
                assert_eq!(battle.monsters.len(), 1);
            } else {
                assert_eq!(battle.monsters.len(), expected.len());
                for m in &battle.monsters[1..] {
                    assert_eq!(
                        (m.info.monster_index, m.info.monster_level, m.team()),
                        (hatch, 45, 100)
                    );
                    assert_ne!(m.source(), Some(first));
                }
            }
        }
    }
    Ok(())
}

/// 用同房的 33h 选择出生点，逐个交付 15h。攻击者本身、伪造的坐标、重复包都不能替代落点。
#[test]
fn gbl_hatchery_egg_peer() -> Result<()> {
    use dnf_protocol::peer::{
        BehaviorPacket, CREATE_PASSIVE_OBJECT, DO_BEHAVIOR, StationaryObjectPacket,
    };
    let (pvf, room, mut host, group) = hatchery(13031, 5, 50)?;
    let mut peer = Battle::load(pvf, &archive().1, &room, false, 0)?;
    host.install_control(11, Some(group.clone()), 0);
    peer.install_control(22, Some(group), 0);
    let world = fixtures(pvf, 13031, |id| id == 8536)?;
    let expected = world
        .instances
        .iter()
        .map(|o| o.local_identity())
        .collect::<Vec<_>>();
    let mut local = actor(pvf, 11, host.monsters[0].position())?;
    let mut remote = actor(pvf, 22, [600, 280, 0])?;
    scene(&mut local, &world);
    scene(&mut remote, &world);
    for b in [&mut host, &mut peer] {
        b.monsters[0].set_master(Some(11), 0);
        b.monsters[0].probe_attack(0, 0)?;
    }
    for now in (0..=5000).step_by(10) {
        local.runtime.resources.now_ms = now;
        host.update(&mut local, &room.collision, now, &[&remote])?;
        let mut messages = std::mem::take(&mut host.summons.created);
        messages.retain(|p| matches!(p.opcode, DO_BEHAVIOR | CREATE_PASSIVE_OBJECT));
        if messages.is_empty() {
            continue;
        }
        let packet = BehaviorPacket::decode_body(&messages[0].body)?;
        assert_eq!(packet.targets, expected);
        let mut wrong = packet.clone();
        wrong.targets[0] = packet.source;
        assert!(!peer.receive_monster_behavior_in_room(11, &wrong, now, &remote.objects)?);
        assert!(peer.receive_monster_behavior_in_room(11, &packet, now, &remote.objects)?);
        assert!(!peer.receive_monster_behavior_in_room(11, &packet, now, &remote.objects)?);
        assert_eq!(messages.len(), 1 + expected.len());
        for msg in &messages[1..] {
            let c = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
            let mut wrong = c.clone();
            wrong.position[0] += 1;
            assert!(!peer.receive_monster_creation(
                11,
                c.owner.unwrap(),
                c.identity,
                &wrong.message(),
                now,
                &remote.objects
            )?);
            assert!(peer.receive_monster_creation(
                11,
                c.owner.unwrap(),
                c.identity,
                msg,
                now,
                &remote.objects
            )?);
            assert!(!peer.receive_monster_creation(
                11,
                c.owner.unwrap(),
                c.identity,
                msg,
                now,
                &remote.objects
            )?);
        }
        break;
    }
    assert_eq!(peer.monsters[0].objects.instances.len(), expected.len());
    Ok(())
}

/// 暗属性攻击按 300 像素选择尸体。8548 的帧十四再以 10 像素选择尸体，行为一由尸体自己执行。
#[test]
fn gbl_hatchery_corpse() -> Result<()> {
    let (pvf, room, mut battle, _) = hatchery(13035, 8, 50)?;
    battle.install_control(11, None, 0);
    let mut world = fixtures(pvf, 13035, |id| (8517..=8532).contains(&id))?;
    let origin = world.instances[0].position();
    let mut local = actor(pvf, 11, origin)?;
    local.runtime.hit_enabled = false;
    battle.monsters[0].position = origin.map(|n| n as f32);
    battle.monsters[0].probe_attack(0, 0)?;
    let mut cast = false;
    for now in (0..=5000).step_by(20) {
        local.runtime.resources.now_ms = now;
        world.advance(now, [0; 3], false)?;
        scene(&mut local, &world);
        battle.update(&mut local, &room.collision, now, &[])?;
        battle.advance_revival_actors(now)?;
        battle.resolve_map_last_actions(pvf, &room.collision, &mut world, &mut local, now)?;
        cast |= battle.monsters[0]
            .objects
            .instances
            .iter()
            .any(|o| o.definition.index == 8548 && o.position() == origin);
        if world.outputs.iter().any(|(_, pos, _, cmd)| {
            pos == &origin && matches!(cmd,crate::action::Command::Create(c) if c.index==8549)
        }) {
            assert!(cast);
            assert!(
                world
                    .instances
                    .iter()
                    .all(|o| o.position() != origin || o.dead)
            );
            return Ok(());
        }
    }
    anyhow::bail!("尸体未释放爆炸，cast={cast}")
}

/// 原 MAP 的 APC 611 与 56104 同场时，AI 先投骷髅，再生成两具尸体。门槛召唤由客户端的角色命中回放覆盖。
#[test]
fn gbl_hatchery_natural_necromancer() -> Result<()> {
    let (pvf, mut room, _, _) = hatchery(13032, 1, 50)?;
    let MapInfo::Create(create) = &mut room.start.info else {
        unreachable!()
    };
    let mut info = create.monsters[0].clone();
    info.list_index = 0;
    info.monster_unique_id += 1;
    info.monster_index = 611;
    info.monster_type = 5;
    info.monster_level = 51;
    create.monsters.push(info);
    let mut battle = Battle::load(pvf, &archive().1, &room, false, 0)?;
    battle.install_control(11, None, 0);
    let [x, y, _] = battle.apcs[0].player.runtime.position();
    let mut local = actor(pvf, 11, [x + 100, y, 0])?;
    local.runtime.hit_enabled = false;
    let mut skull = false;
    let mut corps = false;
    for now in (0..=20000).step_by(20) {
        local.runtime.resources.now_ms = now;
        battle.update(&mut local, &room.collision, now, &[])?;
        battle.create_apc_objects(pvf, &room.collision, &mut local, &[], now)?;
        let objects = &battle.apcs[0].player.objects.instances;
        skull |= objects
            .iter()
            .any(|o| o.definition.index == 8027 && o.level == 99);
        corps |= objects
            .iter()
            .filter(|o| o.definition.index == 8520)
            .count()
            >= 2;
        if skull && corps {
            break;
        }
    }
    assert!(skull && corps, "skull={skull}, corps={corps}");
    let keys = battle.apcs[0].ai.key_use_times();
    assert!(
        matches!(keys, [Some(_), _, Some(_)]),
        "巫师迪索克 skull、corps 启动时刻 {keys:?}"
    );
    Ok(())
}

/// 主动出招走原 Action.ai 的距离、状态、血量和冷却判定，按脚本槽位回查装载结果。
#[test]
fn gbl_hatchery_decisions() -> Result<()> {
    for (map, row, monster, near, other) in [
        (13026, 0, 61100, 0, None),
        (13026, 3, 61110, 0, Some((100, 100, 1))),
        (13027, 1, 61111, 0, Some((20, 30, 1))),
        // 53A870 先沿朝向偏移 60，再向后取 40。20 在第一段边界上，19 落入第二段。
        (13029, 0, 61805, 0, Some((19, 100, 1))),
        (13031, 5, 56105, 2, None),
        (13032, 1, 56104, 0, None),
        (13038, 3, 61109, 4, Some((100, 30, 1))),
    ] {
        let (_, _, mut battle, _) = hatchery(map, row, if monster == 61109 { 53 } else { 50 })?;
        battle.install_control(11, None, 0);
        let m = &mut battle.monsters[0];
        assert_eq!(m.info.monster_index, monster);
        m.switch(State::Waiting, 0)?;
        let [x, y, _] = m.position();
        m.right = true;
        for (i, (distance, hp, slot)) in std::iter::once((20, 100, near)).chain(other).enumerate() {
            m.hp = m.max_hp() * hp / 100;
            let to = [x + distance, y, 0];
            let selected =
                m.decide_attack(to, 0, 5000 + i as i32 * 5000, || 0, |m, q| m.query(q, to));
            assert_eq!(
                selected.map(|i| m.data.skills[i].index),
                Some(slot),
                "monster={monster}, hp={hp}"
            );
        }
    }
    Ok(())
}

/// 祭坛召唤角色以自身 AI 和 KEY 选招，保留各自的攻击成功记录和技能冷却。
mod altar_ai {
    use crate::ai_character::{Controller, Environment, Scripts};
    use dnf_pvf::monster::ai::{
        Context, Field, OperatingValues, Operation, Query,
        key::{Coordinate, Creation},
    };
    use std::sync::Arc;

    #[derive(Default)]
    struct Target {
        x: i32,
        roll: u32,
        cooling: Option<usize>,
        success: Option<i32>,
        usable: Option<i32>,
        hp: Option<i32>,
    }

    impl Environment for Target {
        /// 面向 X 正向，在同一 Y 移动目标，血量只供原事件树读取。
        fn context(&mut self) -> Context {
            Context {
                from: [0; 3],
                to: [self.x, 0, 0],
                right: true,
                hp: [self.hp.unwrap_or(100), 100],
                level: 51,
                state: 0,
                target_state: 0,
                random: self.roll as i32,
                command: -1,
            }
        }
        /// 三份脚本均不直接读取 MP。
        fn mp(&self) -> [i32; 2] {
            unreachable!()
        }
        /// 向下跨越事件从满血开始。
        fn previous_hp(&self) -> Option<i32> {
            self.hp.map(|_| 100)
        }
        /// 同一组输入固定抽样结果。
        fn random(&mut self) -> u32 {
            self.roll
        }
        /// 只让指定的一项处于冷却。
        fn cooling(&self, index: usize) -> bool {
            self.cooling == Some(index)
        }
        /// 没有起招时，MoveMethod.ai 另查目标距离。
        fn query(&self, query: Query) -> Option<i32> {
            matches!(query, Query::TargetDistance).then_some(self.x)
        }
        /// 成功事件与可用技能分别给值，检查其它技能不会越过对应条件。
        fn operation(&mut self, op: Operation) -> Option<f32> {
            let value = match op {
                Operation::Value(Field::AttackSuccess) => self.success.is_some(),
                Operation::MyAttack(skill) => self.success == Some(skill),
                Operation::CheckUseSkill(skill) => self.usable == Some(skill),
                _ => return None,
            };
            Some(i32::from(value) as f32)
        }
    }

    /// 保留空名 KEY 的顺序。检查原有普攻和连击次数，以及冷却阻止上挑、鬼斩追击的分支。
    #[test]
    fn gbl_hatchery_altar_keys() -> anyhow::Result<()> {
        let pvf = &super::archive().0;
        let values = OperatingValues::load(pvf)?;
        let list = "aicharacter/aicharacter.lst";
        let paths = dnf_pvf::appearance::numbered_paths(&pvf.read(list)?)?;
        let load = |id| -> anyhow::Result<Arc<Scripts>> {
            let path = dnf_pvf::passive_object::relative(list, &paths[&id])?;
            let scripts = Scripts::load(pvf, &values, &path, 0)?;
            assert!(scripts.diagnostics.is_empty(), "{:?}", scripts.diagnostics);
            Ok(Arc::new(scripts))
        };
        let sword = load(409)?;
        let fighter = load(5400)?;
        // x、z、a 和连击的按键编号来自 53EBF0。每次调用都通过原 Action.ai 选择。
        for (scripts, x, roll, cooling, key, last) in [
            (&sword, 110, 30, None, Some(1), Some((0x4e, 30))),
            (&sword, 111, 30, None, None, None),
            (&sword, 110, 71, None, Some(0), Some((0x50, 30))),
            (&sword, 110, 75, Some(46), None, None),
            (&sword, 110, 76, None, Some(4), Some((-4, 3))),
            (&fighter, 50, 81, None, Some(3), Some((0x37, 30))),
            (&fighter, 50, 85, Some(9), None, None),
            (&fighter, 50, 96, None, Some(0), Some((0x4e, 30))),
            (&fighter, 51, 20, None, Some(5), Some((-4, 2))),
            (&fighter, 130, 71, None, Some(1), Some((0x50, 30))),
            (&fighter, 130, 73, Some(5), None, None),
            (&fighter, 130, 74, None, Some(2), Some((-4, 4))),
            (&fighter, 131, 20, None, None, None),
        ] {
            let mut ai = Controller::new(scripts.clone(), 0);
            let mut env = Target {
                x,
                roll,
                cooling,
                ..Default::default()
            };
            assert_eq!(ai.think(0, &mut env), key, "{x} {roll}");
            let mut got = None;
            for now in (0..=1500).step_by(20) {
                if let Some(input) = ai.advance_input(now, 0, || 0)? {
                    got = Some((input.code, input.hold));
                }
            }
            assert_eq!(got, last);
            assert!(ai.creations.is_empty());
            assert!(!ai.playing());
        }
        for (success, cooling, key) in [
            (Some(46), None, Some(3)),
            (Some(46), Some(5), None),
            (Some(5), None, None),
            (None, None, None),
        ] {
            let mut ai = Controller::new(sword.clone(), 0);
            assert_eq!(
                ai.event(
                    0,
                    &mut Target {
                        success,
                        cooling,
                        ..Default::default()
                    }
                ),
                key
            );
            if key.is_some() {
                for now in [0, 101] {
                    assert!(ai.advance_input(now, 0, || 0)?.is_some());
                }
                assert_eq!(ai.advance_input(202, 0, || 0)?.unwrap().code, 0x37);
            }
        }
        let priest = load(20606)?;
        // 主动作 13 不可用时先导入 Infight，再依范围和 61 的可用性决定是否导入 Move。
        for (x, usable, roll, key) in [
            (300, Some(13), 0, Some(0)),
            (200, Some(61), 0, Some(1)),
            (201, Some(61), 0, None),
            (200, None, 39, Some(5)),
            (200, None, 40, None),
            (201, Some(2), 29, Some(2)),
            (201, Some(2), 30, None),
            (201, Some(3), 4, Some(3)),
            (201, Some(3), 5, None),
        ] {
            let mut ai = Controller::new(priest.clone(), 0);
            let mut env = Target {
                x,
                usable,
                roll,
                ..Default::default()
            };
            assert_eq!(ai.think(0, &mut env), key);
            if key == Some(1) {
                // 第三段发 F，严格超过 450 毫秒后执行独立物件创建。
                for (now, code) in [(0, 0x86), (21, -5), (32, 0x3c)] {
                    assert_eq!(ai.advance_input(now, 0, || 0)?.unwrap().code, code);
                }
                ai.advance_input(482, 0, || 0)?;
                assert!(ai.creations.is_empty());
                ai.advance_input(483, 0, || 0)?;
                assert_eq!(ai.creations.len(), 1);
                let spawn = &ai.creations[0];
                assert_eq!((spawn.index, spawn.level), (8062, 0));
                assert_eq!(spawn.position, [140, 0, 60].map(Coordinate::Fixed));
                assert!(spawn.my_base && spawn.my_direction);
                assert!(
                    matches!(&spawn.kind, Creation::PassiveObject(p) if p.eq_ignore_ascii_case("key/dummy.ptl"))
                );
            }
        }
        // HP 向下跨过 50% 时 Event.ai 返回 19，原表只有六项，不能改指向其它按键。
        let mut ai = Controller::new(priest, 0);
        assert_eq!(
            ai.event(
                0,
                &mut Target {
                    hp: Some(49),
                    ..Default::default()
                }
            ),
            None
        );
        assert!(!ai.playing());
        Ok(())
    }
}

/// 用 2E 共用的角色装配入口，隔离一次近身交战，检查队伍、正式职业动作和物件实际攻击框。
#[test]
fn gbl_hatchery_natural_altar_combat() -> Result<()> {
    use crate::{
        ai_character::Scripts,
        character::{equipment::EquipmentRules, state::CharacterState},
        dungeon::battle::Apc,
    };
    use dnf_pvf::{equipment::Catalog, monster::ai::OperatingValues};
    let (pvf, maps) = archive();
    let catalog = Catalog::load_runtime(pvf)?;
    let rules = EquipmentRules::load(pvf)?;
    let values = OperatingValues::load(pvf)?;
    let list = "aicharacter/aicharacter.lst";
    let paths = dnf_pvf::appearance::numbered_paths(&pvf.read(list)?)?;
    for (id, map, row, team) in [
        (20606, 13038, 3, 100),
        (409, 13026, 0, 0),
        (5400, 13027, 0, 0),
    ] {
        let (_, mut room, mut battle, _) = hatchery(map, row, 50)?;
        // 友方 APC 在该房第一只怪物身边开始，敌方 APC 单独面对玩家。
        let pos = if team == 0 {
            battle.monsters[0].position()
        } else {
            let MapInfo::Create(info) = &mut room.start.info else {
                unreachable!()
            };
            info.monsters.clear();
            battle = Battle::load(pvf, maps, &room, false, 0)?;
            [410, 284, 0]
        };
        let path = dnf_pvf::passive_object::relative(list, &paths[&u32::from(id)])?;
        let scripts = Arc::new(Scripts::load(pvf, &values, &path, 0)?);
        let info = MapMonster {
            prefix: 0,
            list_index: 0,
            monster_unique_id: 10001,
            monster_index: id,
            monster_level: 51,
            monster_type: 5,
            is_box_monster: 0,
            box_index: 0,
        };
        let mut apc = Apc::from_scripts(pvf, &catalog, &rules, scripts, info, pos, team, 0)?;
        // 固定时钟让 409、5400 的抽样都能在目标尚处于攻击范围时选中按键。
        apc.player.runtime.damage.clock = || 1;
        battle.apcs.push(apc);
        battle.install_control(11, None, 0);
        let mut local = actor(pvf, 11, [pos[0] + 55, pos[1], 0])?;
        local.runtime.hit_enabled = false;
        let mut attack = false;
        let mut driver = false;
        let mut started = None;
        let mut contact = false;
        let mut ended = false;
        for now in (0..=16000).step_by(20) {
            local.runtime.resources.now_ms = now;
            battle.update(&mut local, &room.collision, now, &[])?;
            battle.create_apc_objects(pvf, &room.collision, &mut local, &[], now)?;
            let a = &battle.apcs[0];
            let r = &a.player.runtime;
            if team == 0 {
                if r.action.state == CharacterState::NormalAttack {
                    attack = true;
                    break;
                }
                continue;
            }
            let objects = &a.player.objects.instances;
            driver |= r.action.current_attack_skill == 13
                && objects.iter().any(|o| o.definition.index == 24002);
            if let Some(o) = objects
                .iter()
                .find(|o| !o.dead && o.definition.index == 8062)
            {
                if started.is_none() {
                    let [x, y, z] = r.position();
                    let pos = o.position();
                    assert_eq!([(pos[0] - x).abs(), pos[1] - y, pos[2] - z], [140, 0, 60]);
                    assert_eq!(o.level, 0);
                    started = Some(now);
                }
                let active = (240..440).contains(&(now - started.unwrap()));
                assert_eq!(!o.attack_boxes().is_empty(), active);
                contact |= active;
            } else if let Some(start) = started {
                assert_eq!(now - start, 540);
                ended = true;
                break;
            }
        }
        let keys = battle.apcs[0].ai.key_use_times();
        if team == 0 {
            assert!(attack, "APC {id} 未选择普攻");
        } else {
            assert!(
                matches!(keys, [Some(_), Some(_), ..]),
                "修顿 will、lucky 启动时刻 {keys:?}"
            );
            assert!(
                driver && contact && ended,
                "driver={driver} started={started:?} contact={contact} ended={ended}"
            );
        }
    }
    Ok(())
}

/// 逐帧推进正式怪物战斗与本房物件。输入方向键和普攻键，选招、命中与冷却都交给运行时。
struct Encounter {
    room: Room,
    battle: Battle,
    world: ObjectWorld,
    effects: crate::particle_scene::ParticleScene,
    hero: PlayerCharacter,
}
impl Encounter {
    /// 取真实 MAP 的身份与碰撞，保留本次回放相关的尸体、孵化位置及祭坛。
    fn load(map: u16, row: u8, level: u8, seed: u32) -> Result<Self> {
        let (pvf, mut room, _, _) = hatchery(map, row, level)?;
        let dgn = dnf_pvf::town::dungeon::DungeonScript::load(pvf, 112)?;
        room.monster_difficulty = MonsterDifficulty::new(&dgn, 0)?;
        room.monster_difficulty.dungeon_index = Some(112);
        if map == 13038 {
            let MapInfo::Create(info) = &mut room.start.info else {
                unreachable!()
            };
            info.monsters[0].monster_type = 3;
        }
        let mut battle = Battle::load(pvf, &archive().1, &room, false, 0)?;
        battle.install_control(11, None, 0);
        let world = fixtures(pvf, map, |id| matches!(id, 8517..=8532 | 8536 | 8551))?;
        let mut hero = PlayerCharacter::load_job(
            pvf,
            0,
            battle.monsters[0].position().map(|x| x as f32),
            5,
            0,
            60,
            0,
        )?;
        hero.runtime.network_identity = Some([0x111, 11]);
        hero.runtime.damage.clock = || 0;
        hero.runtime.damage.random.borrow_mut().seed = seed;
        // 延长测试角色存活，提高普攻伤害以覆盖门槛。防御、命中、闪避及生命门槛均由正式伤害计算判定。
        hero.runtime.attributes.set_base("[hp max]", 1_000_000)?;
        hero.runtime.assign_hp(1_000_000, true);
        hero.runtime.attributes.weapon_attack[0].add_base(if map == 13038 { 8000 } else { 200 });
        scene(&mut hero, &world);
        Ok(Self {
            room,
            battle,
            world,
            hero,
            effects: Default::default(),
        })
    }
    /// 角色用向左或向右和 X 键攻击，保留正式动作的命中框、硬直和冷却。
    fn step(&mut self, now: i32, at: [i32; 3], swing: bool) -> Result<()> {
        use crate::character::input::LogicalKey;
        let mut keys = std::collections::BTreeSet::new();
        let mut at = at;
        let x = self.battle.monsters[0].position()[0];
        if at[0] >= self.room.collision.columns() as i32 * 16 {
            at[0] = 2 * x - at[0];
        }
        for (a, x) in self.hero.runtime.physics.axes.iter_mut().take(2).zip(at) {
            a.position = x as f32;
        }
        if swing {
            keys.insert(if at[0] > x {
                LogicalKey::Left
            } else {
                LogicalKey::Right
            } as i32);
            if now % 240 < 100 {
                keys.insert(LogicalKey::Attack as i32);
            }
        }
        self.hero.update(now, &keys, Some(&self.room.collision))?;
        self.hero.apply_notifications(None)?;
        self.world.advance(now, [0; 3], false)?;
        scene(&mut self.hero, &self.world);
        let map = &self.room.collision;
        let pvf = &archive().0;
        self.battle.update(&mut self.hero, map, now, &[])?;
        self.battle
            .resolve_monster_summons(pvf, map, &mut self.hero, &mut self.effects, now)?;
        self.battle
            .resolve_map_last_actions(pvf, map, &mut self.world, &mut self.hero, now)?;
        self.world.route_map_children(0, &mut self.hero.objects);
        self.hero
            .particles
            .advance(pvf, &mut self.hero.objects, now)?;
        for m in &mut self.battle.monsters {
            self.hero.particles.advance_monster_particles(
                pvf,
                &mut m.objects,
                &mut m.object_particles,
                now,
            )?;
        }
        Ok(())
    }
}
/// 当前实际执行的脚本槽，不使用技能表的密集序号。
fn active_slot(m: &Monster) -> Option<usize> {
    if let State::Attack(i) = m.state {
        Some(m.data.skills[i].index)
    } else {
        None
    }
}
/// 用实际命中连续压过两条门槛。献祭完成前停火，保证八名受召者都有机会执行自身的牺牲动作。
#[test]
fn gbl_hatchery_natural_vangelis() -> Result<()> {
    for step in [10, 40] {
        vangelis(step)?;
    }
    Ok(())
}

/// 第十七帧只持续十毫秒，分别覆盖进入该帧和单次推进跨过该帧的情况。
fn vangelis(step: usize) -> Result<()> {
    use dnf_protocol::peer::{SEND_MESSAGE, SummonCommand, SummonCommandPacket};
    use std::collections::BTreeSet;
    let mut e = Encounter::load(13038, 3, 53, 123)?;
    let mut corpses = BTreeSet::new();
    for o in &e.world.instances {
        if (8517..=8532).contains(&o.definition.index) {
            corpses.insert(o.local_identity());
        }
    }
    assert_eq!(corpses.len(), 8);
    let mut issued = BTreeSet::new();
    let mut active = BTreeSet::new();
    let mut identities = BTreeSet::new();
    let mut spells = BTreeSet::new();
    let mut melee = false;
    let mut summoning = false;
    let mut sacrificed = false;
    let mut apc = false;
    let mut restored = 0;
    let mut hp_after_heal = 0;

    let max = e.battle.monsters[0].max_hp();
    let mut hurt = 0;
    for now in (0..=190000).step_by(step) {
        let m = &e.battle.monsters[0];
        let [x, y, _] = m.position();
        let before = m.hp;
        let swing = now >= 3000 && (!summoning || sacrificed && !apc);
        // 玩家停火等献祭时依次走进各类信徒的攻击范围。始终守在首领身边会让
        // 部分召唤物受出生点及巡游方向影响，在收到 34h 之前一直碰不到角色。
        let mut at = [x + if swing { 40 } else { 90 }, y, 0];
        if summoning && !sacrificed && issued.is_empty() {
            if let Some(add) = [(61101, 0), (61104, 0), (61100, 0), (61100, 1)]
                .iter()
                .find(|skill| !spells.contains(*skill))
                .and_then(|&(index, _)| {
                    e.battle
                        .monsters
                        .iter()
                        .skip(1)
                        .find(|a| a.info.monster_index == index && a.hp > 0 && !a.acknowledged)
                })
            {
                let [ax, ay, _] = add.position();
                at = [ax + if ax < 60 { 40 } else { -40 }, ay, 0];
            }
        }
        e.step(now, at, swing)?;
        let m = &e.battle.monsters[0];
        let adds = &e.battle.monsters[1..];
        melee |= m.hp < before
            && e.hero.runtime.action.state == crate::character::state::CharacterState::NormalAttack;

        assert!(m.hp > 0, "范哲利斯未能完成召唤，时刻 {now}");
        match active_slot(m) {
            Some(2) if !summoning => {
                assert!(35 * max < before * 100 && before * 100 <= 50 * max);
                eprintln!("范哲利斯 {step}ms 半血召唤 {now}，HP {before}/{max}");
                summoning = true;
                hurt = m.hp;
            }
            Some(3) if !apc => {
                assert!(sacrificed && before * 100 <= 35 * max);
                eprintln!("范哲利斯 {step}ms 祭坛召唤 {now}，HP {before}/{max}");
                apc = true;
            }
            _ => {}
        }
        if identities.is_empty() && !adds.is_empty() {
            assert!(summoning);
            let mut indices = Vec::new();
            let mut sources = BTreeSet::new();
            for a in adds {
                indices.push(a.info.monster_index);
                assert_eq!((a.info.monster_level, a.team()), (49, 100));
                identities.insert(a.identity());
                sources.insert(a.source().context("受召怪物缺少尸体来源")?);
            }
            indices.sort();
            assert_eq!(
                indices,
                [61100, 61100, 61100, 61101, 61101, 61101, 61104, 61104]
            );
            assert_eq!(sources, corpses);
        }
        for packet in &e.battle.summons.created {
            if packet.opcode == SEND_MESSAGE {
                let request = SummonCommandPacket::decode(&packet.body)?;
                if request.command == SummonCommand::Attack(3) {
                    assert_eq!(request.controller, 11);
                    issued.insert(request.target);
                }
            }
        }
        for a in adds {
            if let Some(slot) = active_slot(a) {
                spells.insert((a.info.monster_index, slot));
            }
            if active_slot(a) == Some(3) {
                active.insert(a.identity());
            }
        }
        if !sacrificed && m.hp > before {
            let delta = m.hp - before;
            assert!(!active.is_empty() && (delta % 10000 == 0 || m.hp == max));
            restored += delta;
            hp_after_heal = m.hp;
        }
        if !sacrificed && !adds.is_empty() && adds.iter().all(|a| a.acknowledged || a.hp == 0) {
            eprintln!("范哲利斯 {step}ms 献祭 {now}，回复 {restored}，受召怪物实际出招 {spells:?}");
            assert_eq!(
                spells,
                BTreeSet::from([
                    (61100, 0),
                    (61100, 1),
                    (61100, 3),
                    (61101, 0),
                    (61101, 3),
                    (61104, 0),
                    (61104, 3)
                ])
            );
            assert_eq!(issued, identities);
            assert_eq!(active, identities);
            assert_eq!(restored, (max - hurt).min(80000));
            // 8609 至 8611 的 ATK 允许攻击自己。第九帧恢复之后到第十帧销毁之间，首领可能已经再次受击。
            assert_eq!(hp_after_heal, hurt + restored);
            sacrificed = true;
        }
        for (origin, target, cmd) in &e.world.directed {
            if let crate::action::Command::SpawnSummon(s) = cmd {
                assert!(apc);
                assert_eq!(origin.kind, crate::action::Kind::Passive(8551));
                assert_eq!(origin.network, target.network);
                assert_eq!(
                    (s.index, s.level, s.team, s.circle),
                    (20606, 51, 100, false)
                );
                assert_eq!(s.kind, dnf_pvf::summon::Kind::Apc);
                assert_eq!(s.position, origin.position);
                assert!(melee);
                return Ok(());
            }
        }
    }
    anyhow::bail!(
        "范哲利斯未完成，召唤 {summoning}、命令 {issued:?}、牺牲 {active:?}、恢复 {restored}、APC {apc}"
    )
}
/// 卵受到普攻后分别选择召唤和波动。召唤出的投掷者自行索敌并抛出原始投射物。
#[test]
fn gbl_hatchery_natural_counters() -> Result<()> {
    use std::collections::BTreeSet;
    let mut e = Encounter::load(13031, 5, 50, 123)?;
    let mut counters = BTreeSet::new();
    let mut fired = BTreeSet::new();
    let mut wave = false;
    let mut thrower = false;
    for now in (0..=48000).step_by(40) {
        let [x, y, _] = e.battle.monsters[0].position();
        e.step(now, [x + 40, y, 0], now >= 3000 && counters.len() < 2)?;
        let m = &e.battle.monsters[0];
        if let Some(slot @ (4 | 5)) = active_slot(m) {
            assert!(now >= 3000);
            if counters.insert(slot) {
                assert_eq!(
                    e.hero.runtime.action.state,
                    crate::character::state::CharacterState::NormalAttack
                );
                eprintln!("56105 普攻命中 {now}，反击槽 {slot}");
            }
        }
        for o in &m.objects.instances {
            if o.definition.index == 30022 && !wave {
                assert!(counters.contains(&5));
                assert_eq!(o.level, 40);
                let [x, y, z] = o.position();
                let [tx, ty, tz] = e.hero.runtime.position();
                assert_eq!([(x - tx).abs(), y - ty, z - tz], [150, 0, 0]);
                wave = true;
            }
        }
        for a in &e.battle.monsters[1..] {
            if a.info.monster_index == 61100 {
                assert!(counters.contains(&4));
                assert_eq!(
                    (a.source(), a.info.monster_level, a.team()),
                    (Some(m.identity()), 50, 100)
                );
                thrower = true;
                for o in &a.objects.instances {
                    fired.insert(o.definition.index);
                }
            }
        }
        if wave && thrower && fired.contains(&8504) && fired.contains(&8505) {
            break;
        }
    }
    assert_eq!(counters, BTreeSet::from([4, 5]));
    assert!(
        wave && thrower && fired.contains(&8504) && fired.contains(&8505),
        "wave={wave} thrower={thrower} fired={fired:?}"
    );
    Ok(())
}
/// 先近身引出暗击和尸爆，再以实际命中触发两种 JUMP OUT。
#[test]
fn gbl_hatchery_natural_dark() -> Result<()> {
    use std::collections::BTreeSet;
    let mut blast = false;
    let mut jumps = BTreeSet::new();
    let mut spawned = BTreeSet::new();
    // 每个种子重建房间，物件身份不可跨房去重。最后一次反击要推进到 253 真正生成。
    // 与下方 56105 一样遍历独立样本。只固定角色的随机种子不能保证整个场景的每次命中相同。
    'rooms: for seed in [73, 3].into_iter().chain((0..40).filter(|&n| n != 3)) {
        let mut e = Encounter::load(13035, 8, 50, seed)?;
        let mut marked = BTreeSet::new();
        let mut pending = false;
        for now in (0..=95000).step_by(40) {
            let [x, y, _] = e.battle.monsters[0].position();

            e.step(
                now,
                [x + if now >= 8000 { 48 } else { 20 }, y, 0],
                now >= 8000 && !pending,
            )?;
            let m = &e.battle.monsters[0];
            if let Some(slot) = active_slot(m) {
                if slot == 0 {
                    for o in &m.objects.instances {
                        if o.definition.index == 8548 && marked.insert(o.position()) {
                            assert!(
                                e.world
                                    .instances
                                    .iter()
                                    .any(|body| body.position() == o.position() && !body.dead)
                            );
                        }
                    }
                } else {
                    assert!(now >= 8000);
                    if jumps.insert(slot) {
                        pending = true;
                        assert_eq!(
                            e.hero.runtime.action.state,
                            crate::character::state::CharacterState::NormalAttack
                        );
                        eprintln!("56104 随机种子 {seed} 普攻命中 {now}，反击槽 {slot}");
                    }
                }
            }
            for o in &e.hero.objects.instances {
                if o.definition.index == 8549 && !o.attack_boxes().is_empty() {
                    assert!(marked.contains(&o.position()));
                    assert!(
                        !e.world
                            .instances
                            .iter()
                            .any(|body| body.position() == o.position() && !body.dead)
                    );
                    blast = true;
                }
            }
            if let Some(slot @ (1 | 2)) = active_slot(m) {
                for a in &e.battle.monsters[1..] {
                    if spawned.iter().any(|&(_, id)| id == (seed, a.identity())) {
                        continue;
                    }
                    assert_eq!(
                        (
                            a.info.monster_index,
                            a.info.monster_level,
                            a.team(),
                            a.source()
                        ),
                        (253, 50, 100, Some(m.identity()))
                    );
                    assert_eq!(
                        (a.position()[0] - m.position()[0]).abs(),
                        if slot == 1 { 0 } else { 20 }
                    );
                    spawned.insert((slot, (seed, a.identity())));
                    pending = false;
                }
            }
            if blast && spawned.iter().any(|v| v.0 == 1) && spawned.iter().any(|v| v.0 == 2) {
                break 'rooms;
            }
        }
    }
    assert!(blast, "暗击未执行尸爆");
    assert_eq!(jumps, BTreeSet::from([1, 2]));
    assert_eq!(
        spawned
            .iter()
            .map(|&(slot, _)| slot)
            .collect::<BTreeSet<_>>(),
        jumps
    );
    Ok(())
}
/// 不同初始化随机种子各跑到首个主动技能，验证每个原始落点均独立产卵和孵化，后继怪物自行追击玩家。
#[test]
fn gbl_hatchery_natural_eggs() -> Result<()> {
    use std::collections::BTreeSet;
    let mut seen = BTreeSet::new();
    for seed in 0..40 {
        let mut e = Encounter::load(13031, 5, 50, seed)?;
        let pads = e
            .world
            .instances
            .iter()
            .map(|o| o.position())
            .collect::<BTreeSet<_>>();
        assert_eq!(pads.len(), 4);
        let mut now = 0;
        let slot = loop {
            let [x, y, _] = e.battle.monsters[0].position();
            e.step(now, [x + 40, y, 0], false)?;
            if let Some(first) = active_slot(&e.battle.monsters[0]) {
                break first;
            }
            now += 40;
            assert!(now <= 42000);
        };
        if !seen.insert(slot) {
            continue;
        }
        eprintln!("56105 初始种子 {seed}，{now} 首次施法，槽 {slot}");
        let (egg, level, child) = match slot {
            0 => (8535, 30, 253),
            1 => (8537, 30, 61102),
            2 => (8539, 45, 56101),
            3 => (8539, 40, 56101),
            _ => unreachable!(),
        };
        let mut eggs = BTreeSet::new();
        let mut born = BTreeSet::new();
        let mut slots = BTreeSet::new();
        let mut spawned = BTreeSet::new();
        let (expected, objects) = match child {
            253 => (BTreeSet::from([3]), BTreeSet::new()),
            61102 => (BTreeSet::from([0]), BTreeSet::from([8511])),
            _ => (
                BTreeSet::from([0, 1, 2]),
                BTreeSet::from([8512, 8515, 8516]),
            ),
        };
        for now in (now + 40..=now + 38000).step_by(40) {
            let [x, y, _] = e
                .battle
                .monsters
                .iter()
                .find(|a| a.info.monster_index == child)
                .unwrap_or(&e.battle.monsters[0])
                .position();
            e.step(now, [x + 40, y, 0], false)?;
            let m = &e.battle.monsters[0];
            if eggs.is_empty() && !m.objects.instances.is_empty() {
                let mut locations = BTreeSet::new();
                for o in &m.objects.instances {
                    assert_eq!((o.definition.index, o.level), (egg, level));
                    eggs.insert(o.local_identity());
                    locations.insert(o.position());
                }
                assert_eq!(locations, pads);
                assert_eq!(eggs.len(), 4);
            }
            for a in &e.battle.monsters[1..] {
                let Some(id) = a.source().filter(|id| eggs.contains(id)) else {
                    continue;
                };
                assert_eq!(
                    (a.info.monster_index, a.info.monster_level, a.team()),
                    (child, 45, 100)
                );
                born.insert(id);
                if let Some(i) = active_slot(a) {
                    slots.insert(i);
                }
                spawned.extend(a.objects.instances.iter().map(|o| o.definition.index));
            }
            if born.len() == 4 && expected.is_subset(&slots) && objects.is_subset(&spawned) {
                break;
            }
        }
        assert_eq!(born.len(), 4, "槽 {slot}");
        assert_eq!(born, eggs);
        assert!(
            expected.is_subset(&slots) && objects.is_subset(&spawned),
            "槽 {slot} 孵化 {child} 攻击 {slots:?} 创建 {spawned:?}"
        );
        if seen.len() == 4 {
            break;
        }
    }
    assert_eq!(seen, BTreeSet::from([0, 1, 2, 3]));
    Ok(())
}
