//! 绿都额外的实战路径。由正式更新选择技能，不改目标锁、攻击槽、冷却或动作进度。
use super::super::fortress_ai::room;
use super::*;
use std::collections::BTreeSet;

/// 每 20 毫秒只移动测试角色。使用当前朝向，保证前方的矩形不会在转向后落到背面。
fn step(
    battle: &mut Battle,
    room: &Room,
    player: &mut PlayerCharacter,
    now: i32,
    [dx, dy]: [i32; 2],
    trace: &mut Vec<usize>,
) -> Result<()> {
    let m = &battle.monsters[0];
    let [x, y, _] = m.position();
    let point = [
        (x + if m.right { dx } else { -dx }).clamp(0, room.collision.columns() as i32 * 16 - 1),
        (y + dy).clamp(0, room.collision.rows() as i32 * 12 - 1),
    ];
    let pos = super::super::fortress_ai::place_player(room, player, point)?;
    player.runtime.resources.now_ms = now;
    player.objects.install_scene(
        [0x111, 11],
        false,
        Arc::from([candidate_test::character(11, 0, pos)]),
    );
    battle.update(player, &room.collision, now, &[])?;
    let m = &battle.monsters[0];
    if let State::Attack(slot) = m.state {
        let index = m.data.skills[slot].index;
        if trace.last() != Some(&index) {
            trace.push(index);
            eprintln!(
                "绿都 {} {now}ms 位置 {:?} 目标 {pos:?} 生命 {}/{} 攻击 {index}",
                m.info.monster_index,
                m.position(),
                m.hp,
                m.max_hp()
            );
        }
    }
    battle.finish_solo_frame()?;
    Ok(())
}

/// 单机由本地角色控制怪物，保留原动作时钟、原 AI 概率和脚本判定，仅让靶子免伤。
fn target(pvf: &Archive, battle: &mut Battle) -> Result<PlayerCharacter> {
    battle.install_control(11, None, 0);
    let pos = battle.monsters[0].position().map(|v| v as f32);
    let mut player = PlayerCharacter::load_job(pvf, 0, pos, 0, 0, 60, 1)?;
    player.runtime.network_identity = Some([0x111, 11]);
    player.runtime.damage.clock = || 0;
    player.runtime.hit_enabled = false;
    player.runtime.attack_enabled = false;
    player.runtime.damage.random.borrow_mut().seed = 17;
    Ok(player)
}

/// 斜向进入大范围，避开横向 20 的近攻。完整走完出场与龙卷风后，原冷却窗口中才会发出命令。
#[test]
fn grozni_natural_darkcrow() -> Result<()> {
    let (pvf, room, mut battle) = room(61, 11207, &[1, 2], 0)?;
    assert_eq!(battle.monsters[0].info.monster_index, 56302);
    assert_eq!(battle.monsters[1].info.monster_index, 61320);
    let mut player = target(pvf, &mut battle)?;
    let mut trace = vec![];
    for now in (0..=60000).step_by(20) {
        // 龙卷风可能把施放者带到下边界。让角色站回场内，避免纵向间距被裁成零而改选近攻。
        let dy = if battle.monsters[0].position()[1] + 45 >= room.collision.rows() as i32 * 12 {
            -45
        } else {
            45
        };
        step(&mut battle, &room, &mut player, now, [100, dy], &mut trace)?;
        if let Some(order) = &battle.monsters[1].order {
            assert_eq!(order.command, 1);
            assert_eq!(battle.monsters[1].command_focus(now), Some([0x111, 11]));
            assert!(
                trace.windows(6).any(|w| w == [0, 1, 6, 7, 8, 2]),
                "{trace:?}"
            );
            assert_eq!(trace.last(), Some(&4));
            return Ok(());
        }
    }
    anyhow::bail!("56302 未完成龙卷风和命令，选招 {trace:?}")
}

/// 61328 出场后先查纵距 15 的投球区。纵距 16 至 30、横距不超过 60 时才能走近身挥击。
#[test]
fn grozni_natural_melee() -> Result<()> {
    let (pvf, room, mut battle) = room(61, 11217, &[3], 0)?;
    let mut player = target(pvf, &mut battle)?;
    let mut trace = vec![];
    for now in (0..=10000).step_by(20) {
        let [x, y, _] = battle.monsters[0].position();
        step(&mut battle, &room, &mut player, now, [40, -24], &mut trace)?;
        if trace.last() == Some(&4) {
            let [px, py, _] = player.runtime.position();
            assert!((px - x).abs() <= 60 && (16..=30).contains(&(py - y).abs()));
            assert!(trace.contains(&5));
            return Ok(());
        }
    }
    anyhow::bail!("61328 未进入近身挥击，选招 {trace:?}")
}

/// 保留原两组种子并覆盖自然成功和失败。思考与事件共用随机流，按通知当帧的样本核对原脚本。
#[test]
fn grozni_natural_cube() -> Result<()> {
    let mut outcomes = BTreeSet::new();
    for seed in [17, 26, 4, 19] {
        let (roll, created) = cube_trial(seed, None)?;
        assert_eq!(created, roll <= 30, "初始种子 {seed}，事件取值 {roll}");
        outcomes.insert(created);
    }
    assert_eq!(outcomes, BTreeSet::from([false, true]));
    Ok(())
}

/// 只固定技能通知之后的随机输入。复核历史样本 48、5 和分支两侧 30、31，仍由实际脚本出招。
#[test]
fn grozni_cube_event_boundary() -> Result<()> {
    for (seed, roll) in [(38, 48), (64, 5), (337, 30), (25, 31)] {
        assert_eq!(cube_trial(26, Some(seed))?, (roll, roll <= 30));
    }
    Ok(())
}

/// 由技能使用通知读取 MomentarySlash.skl 的消耗，执行敌我检查、事件树抽样、震击和第 4 帧创建。
fn cube_trial(seed: u32, event_seed: Option<u32>) -> Result<(u32, bool)> {
    let mut roll = None;
    let (pvf, room, mut battle) = room(61, 11217, &[3], 0)?;
    assert_eq!(battle.monsters[0].info.monster_index, 61328);
    let mut player = target(pvf, &mut battle)?;
    player.install_skills(pvf, &[[9, 1]])?;
    player.runtime.damage.random.borrow_mut().seed = seed;
    let mut trace = vec![];
    for now in (0..=10000).step_by(20) {
        if now == 6000 {
            assert!(!trace.contains(&1));
            player.runtime.resources.now_ms = now;
            player.receive_skill_use(&crate::character::skill_use::SkillUseNotification {
                skill: 9,
                level: 1,
                remaining_mp: player.usage.mp.value,
                run_skill_hooks: false,
            })?;
            assert_eq!(player.cube_events.get_mut().as_slice(), &[(1, false)]);
            if let Some(seed) = event_seed {
                player.runtime.damage.random.borrow_mut().seed = seed;
            }
            // 7ACB80 → 545770 先取上下文的随机数。复制发生器读取下一次 get random(0,100)，
            // 不推进战斗的随机流，也不改攻击状态、冷却、AI 返回值或技能通知。
            let mut preview = *player.runtime.damage.random.borrow();
            preview.next_value();
            roll = Some(preview.next_value() % 100);
            eprintln!("61328 房间种子 {seed}，事件种子 {event_seed:?}，事件取值 {roll:?}");
        }
        step(&mut battle, &room, &mut player, now, [90, 0], &mut trace)?;
        if now == 6000 {
            assert!(player.cube_events.get_mut().is_empty());
            if trace.last() != Some(&1) {
                eprintln!("61328 种子 {seed} 无色事件未选震击");
                return Ok((roll.unwrap(), false));
            }
        }
        if battle.monsters[0]
            .objects
            .instances
            .iter()
            .any(|o| o.definition.index == 8026)
        {
            assert!(now > 6000 && trace.contains(&1), "{trace:?}");
            eprintln!("61328 种子 {seed} 无色事件 1 次，{now}ms 产生 8026");
            return Ok((roll.unwrap(), true));
        }
    }
    anyhow::bail!("61328 无色事件后未产生 8026，选招 {trace:?}")
}

/// 分别保持下方、纵向偏离和远前方的位置，等跟踪攻击冷却后走另一支，最后扣血至两成以下。
#[test]
fn grozni_natural_bookshelf() -> Result<()> {
    let (pvf, room, mut battle) = room(61, 11218, &[4], 0)?;
    assert_eq!(battle.monsters[0].info.monster_index, 56034);
    let mut player = target(pvf, &mut battle)?;
    let mut trace = vec![];
    let mut damaged = false;
    let mut objects = BTreeSet::new();
    for now in (0..=120000).step_by(20) {
        let m = &mut battle.monsters[0];
        let distance = if !trace.contains(&1) {
            [120, 60]
        } else if !trace.contains(&7) {
            let y = m.position()[1];
            [
                110,
                if y > room.collision.rows() as i32 * 6 {
                    -125
                } else {
                    125
                },
            ]
        } else if !trace.contains(&4) || !trace.contains(&5) {
            [350, 0]
        } else {
            if !damaged && !matches!(m.state, State::Attack(_)) {
                m.apply_damage(
                    m.max_hp() * 9 / 10,
                    Some(11),
                    &AttackInfo::default(),
                    facing(true),
                    0,
                    now,
                )?;
                damaged = true;
            }
            [350, 0]
        };
        step(&mut battle, &room, &mut player, now, distance, &mut trace)?;
        for o in &battle.monsters[0].objects.instances {
            objects.insert(o.definition.index);
        }
        if trace.contains(&9) && objects.contains(&8700) {
            assert!(damaged && !trace.contains(&8), "{trace:?}");
            assert!(
                [1, 4, 5, 6, 7, 9, 10].iter().all(|n| trace.contains(n)),
                "{trace:?}"
            );
            assert!(
                [8416, 8417, 8418, 8419].iter().all(|n| objects.contains(n)),
                "{objects:?}"
            );
            eprintln!("56034 选招 {trace:?}，物件 {objects:?}");
            return Ok(());
        }
    }
    anyhow::bail!("56034 选招 {trace:?}，物件 {objects:?}")
}

/// 11208 行 0 的两套 AI 按地下城难度选择。读取原攻击号，不能用装载后的数组下标替代。
#[test]
fn grozni_stonefly_difficulty() -> Result<()> {
    for (difficulty, expected) in [(0, 0), (1, 0), (2, 1), (3, 1)] {
        let (pvf, room, mut battle) = room(61, 11208, &[0], difficulty)?;
        assert_eq!(battle.monsters[0].info.monster_index, 61325);
        let mut player = target(pvf, &mut battle)?;
        let mut trace = vec![];
        for now in (0..=20000).step_by(20) {
            step(&mut battle, &room, &mut player, now, [90, 0], &mut trace)?;
            if !trace.is_empty() {
                break;
            }
        }
        assert_eq!(trace, [expected], "difficulty {difficulty}");
    }
    Ok(())
}
