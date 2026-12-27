//! GBL教研究所的原 MAP、MOB 和 ACT 运行回归。
use super::*;
use crate::character::active_status::ActiveStatus;

/// 以真实碰撞触发 GrapJump → In → Bite，跟随时只移动来源，目标没有进入被抓取状态。
#[test]
fn gbl_laboratory_invader() -> Result<()> {
    let (pvf, room, mut b, _) = placement_fixture(13018, 0, 49)?;
    b.install_control(11, None, 0);
    let [x, y, _] = b.monsters[0].position();
    let mut p = PlayerCharacter::load_job(&pvf, 0, [(x - 90) as f32, y as f32, 0.], 0, 0, 49, 0)?;
    p.runtime.network_identity = Some([0x111, 11]);
    p.runtime.damage.clock = || 0;
    p.update(0, &Default::default(), Some(&room.collision))?;
    p.runtime.damage.random.borrow_mut().seed = 123;
    let mut starts = Vec::new();
    let mut last = None;
    let mut followed = 0;
    let mut attached = false;
    let mut jumped = false;
    let mut released = None;
    for now in (0..=20000).step_by(10) {
        p.runtime.resources.now_ms = now;
        let m = &b.monsters[0];
        // 移入下落时的实际攻击框，不预设命中事件或强制切招。
        if matches!(m.state, State::Attack(0)) && m.animation.frame == Some(5) {
            p.runtime.physics.axes[0].position = m.position[0];
            p.runtime.physics.axes[1].position = m.position[1];
        }
        p.objects.install_scene(
            [0x111, 11],
            false,
            Arc::from([super::scasa::character(11, 0, p.runtime.position())]),
        );
        b.update(&mut p, &room.collision, now, &[])?;
        let m = &b.monsters[0];
        let [mx, my, mz] = m.position();
        // 落地当帧冷却可能已结束，允许 AI 立即选中下一次 GrapJump。
        if jumped && mz == 0 {
            break;
        }
        let slot = match m.state {
            State::Attack(i) => Some(m.data.skills[i].index),
            _ => None,
        };
        if slot != last {
            if let Some(i) = slot {
                starts.push(i);
            }
            last = slot;
        }
        if slot == Some(0) && m.animation.frame == Some(5) {
            assert!(m.data.skills[0].attack.is_some());
        }
        if matches!(slot, Some(1 | 2)) && m.act_movement.as_ref().is_some_and(|e| e.evaluated) {
            let [tx, ty, tz] = p.runtime.position();
            assert_eq!(
                [mx, my, mz],
                [tx, ty + 1, tz + if slot == Some(1) { 70 } else { 100 }],
                "时刻 {now} 状态 {slot:?}"
            );
            assert!(!b.monster_control([0x111, 11]).held);
            if slot == Some(2) {
                if !attached {
                    assert!(p.runtime.has_active_status(ActiveStatus::Confuse));
                }
                attached = true;
                followed += 1;
                p.runtime.physics.axes[0].position = (x - 90 + followed % 20) as f32;
            }
        }
        if attached && slot.is_none() {
            let origin = *released.get_or_insert(mx);
            jumped |= mz > 100 && mx != origin;
        }
    }
    assert_eq!(starts, [0, 1, 2]);
    assert!(followed > 200);
    assert!(jumped);
    assert_eq!(b.monsters[0].position()[2], 0);
    Ok(())
}

/// 复用只读归档和地图。所有样本独立从 DGN 111 的普通难度与对应地图的原行进入。
fn laboratory(map: u16, row: u8) -> Result<(&'static Archive, Room, Battle, PlayerCharacter)> {
    static DATA: std::sync::LazyLock<(Archive, MapCatalog)> = std::sync::LazyLock::new(|| {
        let pvf = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &Default::default(),
        )
        .unwrap();
        let maps = MapCatalog::load(&pvf).unwrap();
        (pvf, maps)
    });
    let (pvf, maps) = &*DATA;
    let boss = map == 13025;
    let (mut room, _, _) = placement_with_maps(pvf, maps, map, row, if boss { 51 } else { 49 })?;
    let script = dnf_pvf::town::dungeon::DungeonScript::load(pvf, 111)?;
    room.monster_difficulty = MonsterDifficulty::new(&script, 0)?;
    room.monster_difficulty.dungeon_index = Some(111);
    if let MapInfo::Create(create) = &mut room.start.info
        && boss
    {
        create.monsters[0].monster_type = 3;
    }
    let mut b = Battle::load(pvf, maps, &room, false, 0)?;
    b.install_control(11, None, 0);
    let [x, y, _] = b.monsters[0].position();
    let mut p = actor(pvf, 11, [x - 90, y, 0])?;
    p.runtime.hit_enabled = false;
    p.runtime.damage.random.borrow_mut().seed = 123;
    Ok((pvf, room, b, p))
}

/// 只移动目标以保持原攻击范围，不指定朝向、目标、动作或时钟以外的 AI 状态。
fn spacing(b: &Battle, p: &mut PlayerCharacter, now: i32, distance: i32) {
    let [x, y, _] = b.monsters[0].position();
    p.runtime.physics.axes[0].position = (x + if x > distance + 50 {
        -distance
    } else {
        distance
    }) as f32;
    p.runtime.physics.axes[1].position = y as f32;
    p.runtime.resources.now_ms = now;
    p.objects.install_scene(
        [0x111, 11],
        false,
        Arc::from([super::scasa::character(11, 0, p.runtime.position())]),
    );
}

/// 玩家侧使用 40006 原攻击框定量施伤，受击判定、受击事件、扣血和动作都在 Battle.update 中执行。
fn fire(pvf: &Archive, p: &mut PlayerCharacter, m: &Monster, now: i32, damage: i32) -> Result<()> {
    let mut fire = crate::passive_object::ObjectDefinition::load(pvf, 40006)?;
    fire.attack = Some(AttackInfo {
        absolute_damage: damage,
        stuck: -100.,
        damage_reaction: 0,
        ..Default::default()
    });
    p.objects.create_stationary(
        Arc::new(fire),
        m.position(),
        true,
        7,
        now,
        (
            dnf_protocol::peer::passive_network(0),
            Some(now.try_into()?),
        ),
    )?;
    Ok(())
}

/// HP 只经玩家物件命中下降，远处保留完整读条，近身则检查 BerserkAttack 的推进与攻击框。
#[test]
fn gbl_laboratory_lady() -> Result<()> {
    for (map, row, distance) in [
        (13014, 0, 60),
        (13014, 0, 200),
        (60041, 1, 60),
        (60041, 1, 200),
    ] {
        let (pvf, room, mut b, mut p) = laboratory(map, row)?;
        let max = b.monsters[0].max_hp();
        let mut slots = std::collections::BTreeSet::new();
        let (mut hit, mut rush, mut casting, mut completed) = (false, false, false, false);
        let mut low = None;
        let mut begun = None;
        for now in (0..=20000).step_by(20) {
            spacing(&b, &mut p, now, if now < 5000 { 120 } else { distance });
            if now == 5000 {
                fire(pvf, &mut p, &b.monsters[0], now, max * 3 / 4)?;
            }
            b.update(&mut p, &room.collision, now, &[])?;
            let m = &b.monsters[0];
            if now == 5000 {
                assert!(m.hp > 0 && m.hp * 100 <= max * 30, "{}/{max}", m.hp);
                low = Some(m.hp);
            }
            if let State::Attack(index) = m.state {
                let slot = m.data.skills[index].index;
                slots.insert(slot);
                let boxes = m
                    .animation
                    .current_frame()
                    .is_some_and(|f| !f.attack_boxes.is_empty());
                match slot {
                    0 => {
                        hit |= boxes;
                    }
                    1 => {
                        assert_eq!(distance, 60);
                        rush |= m
                            .act_movement
                            .as_ref()
                            .is_some_and(|e| e.velocity[0].abs() == 300.)
                            && boxes;
                    }
                    2 => {
                        assert_eq!(distance, 200);
                        assert!(!boxes);
                        if m.casting_gauge_width().is_some() {
                            begun.get_or_insert(now);
                            casting |= m.attached.len() == 2;
                        }
                    }
                    _ => anyhow::bail!("研究所没有外来祭祀指令，意外进入 {slot}"),
                }
            } else if casting {
                eprintln!("读条至退出 {} 毫秒", now - begun.unwrap());
                completed = true;
            }
            if let Some(hp) = low {
                assert_eq!(m.hp, hp, "{now}");
            }
            if rush || completed {
                break;
            }
        }
        eprintln!("女信徒 {distance} {slots:?} {hit} {rush} {casting} {completed}");
        assert!(
            hit && if distance == 60 {
                rush
            } else {
                casting && completed
            }
        );
    }
    Ok(())
}

/// 真实攻击线选出预警、三连发和抛射，按子物件检查异常参数、等级和末动作。
#[test]
fn gbl_laboratory_projectiles() -> Result<()> {
    use ActiveStatus::{Blind, Freeze, Poison, Slow};
    for (map, row, distance, expected) in [
        (13015, 0, 100, vec![0]),
        (60041, 0, 100, vec![0]),
        (13019, 3, 120, vec![0, 1, 2]),
        (13018, 2, 210, vec![0, 1, 2]),
        (13025, 3, 230, vec![3]),
        (13025, 3, 110, vec![0, 1, 2, 7]),
    ] {
        let (pvf, room, mut b, mut p) = laboratory(map, row)?;
        let mut slots = std::collections::BTreeSet::new();
        let mut seen = std::collections::BTreeSet::new();
        let mut shot = std::collections::BTreeMap::<_, usize>::new();
        let mut last = std::collections::BTreeSet::new();
        let mut sub = false;
        let mut cast = false;
        let mut roll = None;
        let mut rolling = false;
        let mut graphics = false;
        let mut boxes = false;
        for now in (0..=65000).step_by(20) {
            spacing(&b, &mut p, now, distance);
            b.update(&mut p, &room.collision, now, &[])?;
            let m = &mut b.monsters[0];
            p.particles.advance_monster_particles(
                pvf,
                &mut m.objects,
                &mut m.object_particles,
                now,
            )?;
            if let State::Attack(i) = m.state {
                let slot = m.data.skills[i].index;
                slots.insert(slot);
                if map == 13018 {
                    if slot == 1 {
                        sub |= m.attached.len() == 2;
                    }
                    if slot == 2 {
                        cast |= m.casting_gauge_width().is_some();
                    }
                }
                if slot == 7 {
                    if roll.is_none() {
                        roll = Some(now);
                    }
                    graphics |= !p.particles.particles.is_empty();
                    boxes |= m
                        .animation
                        .current_frame()
                        .is_some_and(|f| !f.attack_boxes.is_empty());
                }
            }
            if let Some(start) = roll
                && !matches!(m.state,State::Attack(i) if m.data.skills[i].index==7)
            {
                assert_eq!(now - start, 5000);
                rolling = true;
                roll = None;
            }
            for o in &m.objects.instances {
                if o.definition.is_pooled() {
                    last.insert(o.definition.index);
                    continue;
                }
                if !seen.insert(o.id) {
                    continue;
                }
                let index = o.definition.index;
                *shot.entry(index).or_default() += 1;
                let (parameter, status, offset, duration) = match index {
                    8511 => (46, Blind, 0, 3000),
                    8512 => (40, Poison, 0, 10000),
                    8513 => (if distance == 230 { 0 } else { 49 }, Freeze, 0, 5000),
                    8515 => (50, Slow, 50, 5000),
                    8516 => (50, Slow, 50, 6000),
                    8546 => (50, Poison, 0, 20000),
                    48012 => continue,
                    _ => anyhow::bail!("意外生成 {index}"),
                };
                let raw = &o
                    .definition
                    .attack
                    .as_ref()
                    .with_context(|| format!("物件 {index} 缺失 ATK"))?
                    .active_status[0];
                let installed = &o.attack.as_ref().unwrap().active_status[0];
                assert_eq!((raw.level, o.level), (offset, parameter), "OBJ {index}");
                assert_eq!(
                    (installed.status, installed.duration),
                    (status as i32, duration)
                );
                assert_eq!(
                    installed.level,
                    offset + i32::from(m.data.attacker.level as u8),
                    "OBJ {index}"
                );
            }
            let count = |id| shot.get(&id).copied().unwrap_or(0);
            let complete = match map {
                13015 | 60041 => count(8511) > 0 && last.contains(&8511),
                13019 => {
                    last.contains(&8512) && count(8512) >= 3 && count(8515) > 0 && count(8516) > 0
                }
                13018 => count(48012) > 0 && count(8546) > 0 && sub && cast,
                _ if distance == 230 => count(8513) >= 3 && last.contains(&8513),
                _ => count(8513) >= 3 && rolling && graphics && boxes,
            };
            if complete
                && expected.iter().all(|n| slots.contains(n))
                && !matches!(m.state, State::Attack(_))
            {
                break;
            }
            if now == 65000 {
                anyhow::bail!(
                    "地图 {map} 距离 {distance} 原槽 {slots:?} 物件 {shot:?} 附层{sub} 读条{cast} 滚动{rolling} 粒子{graphics} 判定{boxes}"
                );
            }
        }
        eprintln!("地图 {map} 距离 {distance} 原槽 {slots:?} 物件 {shot:?}");
    }
    Ok(())
}

/// 受击事件读取本击以前累积的伤害。两名角色各自接收八轮预警和相应的触手。
#[test]
fn gbl_laboratory_hydracle() -> Result<()> {
    let (pvf, room, mut b, mut p) = laboratory(13025, 3)?;
    let [x, y, _] = b.monsters[0].position();
    let mut other = actor(pvf, 22, [x - 130, y, 0])?;
    other.runtime.hit_enabled = false;
    let max = b.monsters[0].hp;
    let mut tentacles = std::collections::BTreeSet::new();
    let mut warnings = std::collections::BTreeSet::new();
    let (mut jump, mut rolling, mut land) = (false, false, false);
    for now in (0..=16000).step_by(20) {
        p.runtime.resources.now_ms = now;
        p.objects.install_scene(
            [0x111, 11],
            false,
            Arc::from([
                super::scasa::character(11, 0, p.runtime.position()),
                super::scasa::character(22, 1, other.runtime.position()),
            ]),
        );
        if matches!(now, 2100 | 2300) {
            fire(
                pvf,
                &mut p,
                &b.monsters[0],
                now,
                if now == 2100 { 15000 } else { 1 },
            )?;
        }
        b.update(&mut p, &room.collision, now, &[&other])?;
        let m = &b.monsters[0];
        if now == 2100 {
            assert!(
                max - m.hp >= 15000
                    && !matches!(m.state,State::Attack(i) if m.data.skills[i].index==5)
            );
        }
        if now == 2300 {
            jump = matches!(m.state,State::Attack(i) if m.data.skills[i].index==5);
        }
        rolling |= m.state == State::Custom(0);
        land |= m.state == State::Custom(1);
        for o in &m.objects.instances {
            match o.definition.index {
                8541 => {
                    tentacles.insert(o.id);
                }
                48012 => {
                    warnings.insert(o.id);
                }
                _ => {}
            }
        }
        if land && !matches!(m.state, State::Custom(_)) {
            break;
        }
    }
    assert!(
        jump && rolling && land,
        "起跳 {jump} 滚动 {rolling} 落地 {land} 受伤 {}",
        max - b.monsters[0].hp
    );
    assert_eq!((warnings.len(), tentacles.len()), (16, 16));
    Ok(())
}

/// 真实 AI 在第三个矩形内选择 4。离开后等待 25 秒，核对实际属性和动作寿命。
#[test]
fn gbl_laboratory_size() -> Result<()> {
    let (_, room, mut b, mut p) = laboratory(13025, 3)?;
    let mut start = None;
    let mut exited = None;
    let (mut shrunk, mut restored) = (false, false);
    for now in (0..=60000).step_by(20) {
        spacing(&b, &mut p, now, if start.is_none() { 275 } else { 350 });
        b.update(&mut p, &room.collision, now, &[])?;
        let m = &b.monsters[0];
        if let State::Attack(i) = m.state {
            let slot = m.data.skills[i].index;
            if slot == 4 && start.is_none() {
                start = Some(now);
            }
            assert_ne!(slot, 6);
        }
        assert_ne!(m.state, State::Custom(2));
        let Some(begin) = start else {
            continue;
        };
        if !matches!(m.state,State::Attack(i) if m.data.skills[i].index==4) {
            exited.get_or_insert(now - begin);
        }
        if now == begin + 3000 || now == begin + 20000 {
            let active = now == begin + 3000;
            let scale = m.animation.image_rate.unwrap_or([1.; 2])[0];
            assert!(
                (scale - if active { 0.4 } else { 1. }).abs() < 0.001,
                "{now} {scale}"
            );
            for kind in [4, 31] {
                assert_eq!(m.equipment_value(kind, 100), if active { 85 } else { 100 });
            }
            for kind in [10, 11] {
                assert_eq!(m.equipment_value(kind, 100), if active { 114 } else { 100 });
            }
            if active {
                shrunk = true;
            } else {
                restored = true;
            }
        }
        if now > begin + 26000 {
            eprintln!("变形从 {begin} 持续 {exited:?} 毫秒");
            break;
        }
    }
    assert!(
        shrunk && restored && exited.is_some_and(|ms| ms < 25000),
        "缩小 {shrunk} 恢复 {restored} 首次 {start:?}"
    );
    Ok(())
}

/// 只提供原 AIC 外部读取的状态、冷却和随机数，分支、按键流及其时钟均由真实解释器处理。
struct Hunter {
    distance: i32,
    state: i32,
    roll: u32,
    cooling: bool,
    attack: i32,
}
impl crate::ai_character::Environment for Hunter {
    /// 目标在同一直线上，角色朝右。
    fn context(&mut self) -> dnf_pvf::monster::ai::Context {
        dnf_pvf::monster::ai::Context {
            from: [0; 3],
            to: [self.distance, 0, 0],
            right: true,
            hp: [100, 100],
            level: 49,
            state: 0,
            target_state: self.state,
            random: 0,
            command: -1,
        }
    }
    /// 章鱼猎人当前四个入口不检查 MP。
    fn mp(&self) -> [i32; 2] {
        unreachable!()
    }
    /// 章鱼猎人不读上次受击 HP。
    fn previous_hp(&self) -> Option<i32> {
        unreachable!()
    }
    /// 让 Action 和 Event 分别覆盖原边界。
    fn random(&mut self) -> u32 {
        self.roll
    }
    /// Action 只查询技能 64。
    fn cooling(&self, index: usize) -> bool {
        assert_eq!(index, 64);
        self.cooling
    }
    /// 范围由 AI 决策树自身检查，没有额外的场景查询。
    fn query(&self, _: dnf_pvf::monster::ai::Query) -> Option<i32> {
        None
    }
    /// 成功事件和上次攻击各自来自角色。
    fn operation(&mut self, op: dnf_pvf::monster::ai::Operation) -> Option<f32> {
        use dnf_pvf::monster::ai::{Field, Operation};
        match op {
            Operation::Value(Field::AttackSuccess) => Some(1.),
            Operation::MyAttack(id) => Some(i32::from(id == self.attack) as f32),
            _ => None,
        }
    }
}

/// 分别检查远近分支、冷却分支、成功后的追击和当前项目已有的普攻按键，职业技能仅核对入口。
#[test]
fn gbl_laboratory_hunter() -> Result<()> {
    use crate::ai_character::Controller;
    let (pvf, mut room, _, _) = placement_fixture(13015, 0, 49)?;
    let MapInfo::Create(create) = &mut room.start.info else {
        unreachable!()
    };
    create.monsters[0].monster_type = 5;
    create.monsters[0].monster_index = 20407;
    let mut battle = Battle::load(&pvf, &MapCatalog::load(&pvf)?, &room, false, 0)?;
    battle.install_control(11, None, 0);
    let hunter = &mut battle.apcs[0];
    let scripts = hunter.ai.scripts.clone();
    // 92B830 每次查询系统时钟。固定 APC 自身的时钟和种子，使近身的实际按键攻击可重放。
    hunter.player.runtime.damage.clock = || 0;
    hunter.player.runtime.damage.random.borrow_mut().seed = 123;
    let mut local = actor(&pvf, 11, hunter.player.runtime.position())?;
    local.runtime.hit_enabled = false;
    let mut attacked = false;
    for now in (0..=4000).step_by(20) {
        let [x, y, _] = battle.apcs[0].player.runtime.position();
        local.runtime.resources.now_ms = now;
        local.runtime.physics.axes[0].position = (x + 40) as f32;
        local.runtime.physics.axes[1].position = y as f32;
        battle.update(&mut local, &room.collision, now, &[])?;
        if battle.apcs[0].player.runtime.action.state.native_code() == 8 {
            attacked = true;
            break;
        }
    }
    assert!(attacked, "章鱼猎人近身未进入普通攻击");
    assert!(scripts.diagnostics.is_empty(), "{:?}", scripts.diagnostics);
    assert_eq!(scripts.character.pattern.think_term, 200);
    for (distance, state, roll, cooling, expected) in [
        (60, 0, 60, false, Some(2)),
        (60, 0, 61, false, None),
        (40, 8, 80, false, Some(2)),
        (40, 3, 40, false, Some(2)),
        (120, 0, 50, false, Some(1)),
        (120, 0, 10, true, Some(3)),
        (151, 0, 0, false, None),
        (281, 0, 0, false, None),
    ] {
        let mut ai = Controller::new(scripts.clone(), 0);
        let mut env = Hunter {
            distance,
            state,
            roll,
            cooling,
            attack: -1,
        };
        assert_eq!(
            ai.think(0, &mut env),
            expected,
            "距离 {distance} 状态 {state} 随机值 {roll}"
        );
        if expected.is_none() {
            assert_eq!(ai.movement, Some(0));
            assert_eq!(ai.destination, Some(if distance <= 280 { 0 } else { 10 }));
        }
    }
    for (attack, roll, expected) in [
        (64, 0, None),
        (-1, 10, Some(3)),
        (-1, 95, Some(0)),
        (-1, 50, None),
    ] {
        let mut ai = Controller::new(scripts.clone(), 0);
        let mut env = Hunter {
            distance: 40,
            state: 0,
            roll,
            cooling: false,
            attack,
        };
        assert_eq!(ai.event(0, &mut env), expected);
    }
    for (slot, combo) in [(0, 4), (2, 1), (3, 2)] {
        let mut ai = Controller::new(scripts.clone(), 0);
        assert_eq!(ai.select(slot, 1), Some(slot as usize));
        assert_eq!(ai.advance_input(1, 0, || 0)?.unwrap().code, -5);
        assert!(ai.advance_input(101, 0, || 0)?.is_none());
        let input = ai.advance_input(102, 0, || 0)?.unwrap();
        assert_eq!((input.code, input.hold), (-4, combo));
    }
    Ok(())
}

/// 第一席控制怪物，第二席控制受体。20、05、04 分别传递选中对象、动作与实际高度。
#[test]
fn gbl_laboratory_invader_peer() -> Result<()> {
    use crate::action::Key;
    use dnf_protocol::peer::{MONSTER_TARGET, MonsterTargetPacket};
    let (pvf, room, mut host, group) = placement_fixture(13018, 0, 49)?;
    let mut guest = Battle::load(&pvf, &MapCatalog::load(&pvf)?, &room, false, 0)?;
    host.install_control(11, Some(group), 0);
    guest.install_control(22, Some(group), 0);
    let [x, y, _] = host.monsters[0].position();
    let mut local = actor(&pvf, 11, [x - 150, y, 0])?;
    let mut target = actor(&pvf, 22, [x - 60, y, 0])?;
    local.update(0, &Default::default(), Some(&room.collision))?;
    target.update(0, &Default::default(), Some(&room.collision))?;
    host.monsters[0].assign_ai_target(Some(Key::Character([0x111, 22])), 0, true);
    host.monsters[0].probe_attack(1, 0)?;
    let mut heights = std::collections::BTreeSet::new();
    for now in (0..=700).step_by(20) {
        target.runtime.physics.axes[0].position += 1.;
        let actors: Arc<[crate::action::Candidate]> = Arc::from([
            super::scasa::character(11, 0, local.runtime.position()),
            super::scasa::character(22, 1, target.runtime.position()),
        ]);
        local
            .objects
            .install_scene([0x111, 11], false, Arc::clone(&actors));
        target.objects.install_scene([0x111, 22], false, actors);
        local.runtime.resources.now_ms = now;
        target.runtime.resources.now_ms = now;
        host.update(&mut local, &room.collision, now, &[&target])?;
        guest.update(&mut target, &room.collision, now, &[&local])?;
        let mut packets = Vec::new();
        host.collect_peer([0x111, 11], [0; 2], now, &mut packets)?;
        for msg in transfer(0, packets)? {
            if msg.opcode == MONSTER_TARGET {
                let packet = MonsterTargetPacket::decode_body(&msg.body)?;
                assert!(guest.receive_monster_target(11, packet, &[&local, &target], now));
            } else if matches!(msg.opcode, MOTION | SET_STATE | SET_HP) {
                let packet =
                    ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| guest.motion(id))?
                        .unwrap();
                let motion = matches!(packet, ObjectMessage::Motion(_));
                assert!(guest.receive_object(11, packet, &room.collision)?);
                if motion {
                    assert_eq!(guest.monsters[0].position(), host.monsters[0].position());
                    heights.insert(guest.monsters[0].position()[2]);
                }
            }
        }
        assert!(!guest.monster_control([0x111, 22]).held);
    }
    assert!(
        heights.contains(&70) && heights.contains(&100),
        "{heights:?}"
    );
    assert!(target.runtime.has_active_status(ActiveStatus::Confuse));
    assert!(!local.runtime.has_active_status(ActiveStatus::Confuse));
    Ok(())
}

/// 13020 的 8612 释放 APC 后，从召唤入口推进受击分支和主动分支。
#[test]
fn gbl_laboratory_jile() -> Result<()> {
    use dnf_protocol::peer::{MAP_OBJECT_NETWORK, SummonActor, SummonActorPacket, SummonOptions};
    use dnf_pvf::summon::{Kind, SummonDocument};
    let (pvf, room, mut battle, party) = placement_fixture(13020, 0, 49)?;
    // 只隔离 8612 发出的 2Eh 之后的链路，特殊行受击和身份由客户端 fallen_altar_apcs 验证。
    let mut guest = Battle::load(&pvf, &MapCatalog::load(&pvf)?, &room, false, 0)?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&pvf)?;
    let rules = crate::character::equipment::EquipmentRules::load(&pvf)?;
    let packet = SummonActorPacket {
        source: [MAP_OBJECT_NETWORK, 0],
        identity: [0x111, 29000],
        index: 10609,
        team: 100,
        level: 48,
        right: true,
        position: [1025, 259, 0],
        stat: 0,
        options: SummonOptions::action(0, false),
        actor: SummonActor::Apc,
    };
    let script = SummonDocument::load(&pvf, Kind::Apc, u32::from(packet.index))?;
    for b in [&mut battle, &mut guest] {
        b.monsters.clear();
        let apc = crate::dungeon::battle::apc::Apc::from_summon(
            &pvf,
            &catalog,
            &rules,
            &room,
            &script.path,
            packet,
            0,
        )?;
        b.apcs.push(apc);
    }
    battle.install_control(11, Some(party.clone()), 0);
    guest.install_control(22, Some(party), 0);
    let mut other = actor(&pvf, 22, [1600, 259, 0])?;
    let mut accepted = 0;
    let mut removed = std::collections::BTreeSet::new();
    let mut local = actor(&pvf, 11, [1225, 259, 0])?;
    local.runtime.hit_enabled = false;
    let a = &mut battle.apcs[0];
    assert!(a.ai.scripts.diagnostics.is_empty());
    assert_eq!(
        a.ai.scripts
            .creations()
            .map(|v| v.index)
            .collect::<Vec<_>>(),
        [8022, 8020, 8021]
    );
    a.player.runtime.damage.clock = || 0;
    a.player.runtime.damage.random.borrow_mut().seed = 123;
    let mut seen = std::collections::BTreeSet::new();
    let mut flowers = Vec::new();
    let mut on_flower = Vec::new();
    let mut running = Vec::new();
    let mut managers = [0; 3];
    let mut hit_boxes = false;
    let mut particle = false;
    let mut graphics = false;
    for now in (0..=20000).step_by(20) {
        local.runtime.resources.now_ms = now;
        other.runtime.resources.now_ms = now;
        let remote = &mut guest.apcs[0];
        let scene = [
            remote.candidate()?,
            super::scasa::character(11, 0, local.runtime.position()),
            super::scasa::character(22, 1, other.runtime.position()),
        ];
        remote
            .player
            .objects
            .install_scene(remote.identity(), true, scene.into());
        let a = &mut battle.apcs[0];
        let scene = [
            a.candidate()?,
            super::scasa::character(11, 0, local.runtime.position()),
            super::scasa::character(22, 1, other.runtime.position()),
        ];
        a.player
            .objects
            .install_scene(a.identity(), false, scene.into());
        if now == 100 {
            // 近身时 [hit] 的分支不会放冰花，只有从满血向下越过 99% 才能启动该流。
            let before = a.player.runtime.hp.value;
            a.player.runtime.hp.value = before * 80 / 100;
            let [x, y, _] = a.player.runtime.position();
            local.runtime.physics.axes[0].position = (x + 70) as f32;
            local.runtime.physics.axes[1].position = y as f32;
            a.event(&local, before, true, false, now)?;
            local.runtime.physics.axes[0].position = 1225.;
            local.runtime.physics.axes[1].position = 259.;
        }
        battle.update(&mut local, &room.collision, now, &[&other])?;
        guest.update(&mut other, &room.collision, now, &[&local])?;
        guest.apcs[0].player.advance_particles(&pvf)?;
        battle.create_apc_objects(&pvf, &room.collision, &mut local, &[&other], now)?;
        let p = &mut battle.apcs[0].player;
        for o in &p.objects.instances {
            if o.definition.index == 8023 {
                hit_boxes |= !o.attack_boxes().is_empty();
            }
            if !seen.insert(o.id) {
                continue;
            }
            match o.definition.index {
                index @ 8020..=8022 => {
                    managers[(index - 8020) as usize] += 1;
                    assert_eq!(o.level, if index == 8022 { 50 } else { 0 });
                }
                8153 => {
                    assert_eq!((o.level, o.hp), (40, Some(2000)));
                    flowers.push(o.position());
                }
                8023 => {
                    let attack = o.attack.as_ref().context("落冰缺少攻击资料")?;
                    assert_eq!(
                        (attack.damage, attack.push_aside, attack.lift_up),
                        (1450., 100, -100)
                    );
                    // 原文为 warter，899A30 对没有命中的属性名返回无属性。
                    assert!(attack.elemental_properties.is_empty());
                    assert_eq!(o.object_layers().len(), 1);
                    match o.level {
                        40 => on_flower.push(o.position()),
                        47 => running.push(o.position()),
                        v => anyhow::bail!("落冰等级 {v}"),
                    }
                }
                _ => {}
            }
        }
        particle |= p.objects.outputs.iter().any(|(_, _, _, c)| {
            matches!(c, crate::action::Command::Particle(path, _) if path.to_lowercase().ends_with("icedrop.ptl"))
        });
        p.advance_particles(&pvf)?;
        graphics |= !p.particles.particles.is_empty();
        // 先处理 33h、05h 和 17h。冰花的 15h 保留已经销毁的 8020 的双标识。
        let mut messages = Vec::new();
        battle.collect_peer([0x111, 11], [0; 2], now, &mut messages)?;
        for msg in messages {
            use dnf_protocol::peer::{
                BehaviorPacket, CREATE_PASSIVE_OBJECT, DO_BEHAVIOR, ParticleMovement,
                PassiveObjectHeader, PassiveObjectPacket,
            };
            match msg.opcode {
                CREATE_PASSIVE_OBJECT if PassiveObjectHeader::decode(&msg.body)?.moving => {
                    let packet =
                        PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)?;
                    if packet.index == 8153 {
                        assert!(!guest.receive_monster_moving_child(&pvf, 22, &packet, now)?);
                        let mut bad = packet.clone();
                        bad.parameter += 1;
                        assert!(!guest.receive_monster_moving_child(&pvf, 11, &bad, now)?);
                        assert!(guest.receive_monster_moving_child(&pvf, 11, &packet, now)?);
                        assert!(!guest.receive_monster_moving_child(&pvf, 11, &packet, now)?);
                        accepted += 1;
                    } else {
                        assert!(guest.receive_apc_object(&pvf, 11, now, Some(&packet), None)?);
                    }
                }
                CREATE_PASSIVE_OBJECT => {
                    let packet =
                        dnf_protocol::peer::StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                    if packet.parameter == 47 {
                        let mut invalid = packet.clone();
                        invalid.direction = dnf_protocol::peer::ObjectDirection::Neutral;
                        assert_ne!(
                            guest.receive_apc_child(&pvf, 11, &invalid, now)?,
                            Some(true)
                        );
                    }
                    assert_eq!(
                        guest.receive_apc_child(&pvf, 11, &packet, now)?,
                        Some(true),
                        "{now} {packet:?}"
                    );
                }
                dnf_protocol::peer::SET_STATE | dnf_protocol::peer::DESTROY_OBJECT => {
                    let message =
                        ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| guest.motion(id))?
                            .context("缺少状态消息")?;
                    if message.identity()[0] == dnf_protocol::peer::passive_network(0) {
                        if msg.opcode == dnf_protocol::peer::DESTROY_OBJECT {
                            assert!(removed.insert(message.identity()), "重复注销 {message:?}");
                        }
                        guest.receive_object(11, message, &room.collision)?;
                    }
                }
                DO_BEHAVIOR => {
                    let packet = BehaviorPacket::decode_body(&msg.body)?;
                    guest.receive_apc_behavior(11, &packet, now)?;
                }
                _ => {}
            }
        }
        if !on_flower.is_empty() && running.len() >= 7 && managers[2] >= 2 {
            break;
        }
    }
    assert_eq!(managers, [1, 1, 2]);
    // 七次创建都应成功同步。只有在地图中存活到花落时的冰花才应生成落冰。
    assert_eq!(accepted, 7);
    assert_eq!(flowers.len(), on_flower.len());
    for ([x, y, z], [tx, ty, tz]) in flowers.into_iter().zip(on_flower) {
        assert!((x - tx).abs() <= 70 && (y - ty).abs() <= 30 && tz == z);
    }
    assert!(running.len() >= 7 && running.iter().any(|v| v[0] != running[0][0]));
    assert!(
        hit_boxes && particle && graphics,
        "碰撞框 {hit_boxes} 粒子 {particle} 图像 {graphics}"
    );
    Ok(())
}
