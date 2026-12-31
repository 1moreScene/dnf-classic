//! 从实际编译树提取候选。事件和动作的返回值是 KEY，下标 1、3 只返回移动参数。
use super::*;
use dnf_protocol::peer::{USE_SKILL, UseSkillPacket};
use dnf_pvf::monster::ai::{Decision, OperatingValues};
use serde_json::{Value, json};

/// 递归包含已解析的导入，负数表示没有动作。保留越界值供原档诊断。
fn returns(node: &Decision, out: &mut BTreeSet<usize>) {
    match node {
        Decision::Return(n) => {
            if let Ok(id) = usize::try_from(*n) {
                out.insert(id);
            }
        }
        Decision::Import(child) => returns(child, out),
        Decision::Think(_, yes, no) => {
            returns(yes, out);
            returns(no, out);
        }
    }
}

/// 控制端按平常的输入和状态流程推进，记录实际提交的用技、创建及未结束的流。
fn play(
    a: &mut Apc,
    target: &PlayerCharacter,
    map: &CNRDMap,
    key: Option<usize>,
    follow: bool,
) -> Result<Value> {
    a.setMaster(11, 11);
    a.player.runtime.damage.clock = || 0;
    a.player.update(0, &Default::default(), Some(map))?;
    if let Some(k) = key {
        a.ai.select(k as i32, 1).context("unavailable KEY")?;
    }
    let mut used = BTreeSet::new();
    let mut sequence = Vec::new();
    let mut states = BTreeSet::new();
    let mut elapsed = 0;
    let mut requested = Vec::new();
    let mut objects = BTreeSet::new();
    let stop = if key.is_some() { 90001 } else { 8001 };
    let mut ended = None;
    for now in (1..=stop).step_by(20) {
        if key.is_some() && !a.ai.playing() {
            // 松键后继续观察两秒。撤掉决策目标，避免 AI 自选下一条 KEY 污染本次用技。
            if !follow || now - *ended.get_or_insert(now) >= 2000 {
                break;
            }
        }
        elapsed = now;
        a.advance(
            ended.is_none().then_some(Target::Actor(target)),
            map,
            now,
            true,
        )?;
        states.insert(a.player.runtime.action.state.native_code());
        for msg in a.outgoing.drain(..) {
            if msg.opcode == USE_SKILL {
                let skill = UseSkillPacket::decode_body(&msg.body)?.skill;
                used.insert(skill);
                sequence.push((now, skill));
            }
        }
        requested.extend(a.ai.creations.drain(..).map(|s| s.index));
        objects.extend(
            a.player
                .objects
                .instances
                .iter()
                .map(|o| o.definition.index),
        );
    }
    Ok(
        json!({"key":key,"ms":elapsed,"released":ended,"used":used,"sequence":sequence,"states":states,"requests":requested,"objects":objects,
        "playing":a.ai.playing(),"started":a.ai.key_use_times().iter().enumerate().filter_map(|(i,t)|t.map(|_|i)).collect::<Vec<_>>()}),
    )
}

/// 使用已安装的实体键位，只产生一次按下沿。下一次采样由角色输入自己松键。
fn press_slot(a: &mut Apc, slot: usize, now: i32) {
    use dnf_pvf::monster::ai::key::{Input, Wait};
    let input = Input {
        code: a.player.skill_environment.bindings.shortcuts[slot],
        hold: 1,
        check: 0,
        wait: Wait::Pass,
    };
    a.ai.press(now, Some(input), true, None, || 0)
        .for_each(drop);
}

/// 前置场景按原 KEY 序号选键，独立对照按 AIC 安装后的技能号查找快捷栏。
fn activate(a: &mut Apc, key: i32, now: i32, manual: bool) -> Result<()> {
    if manual {
        let slot = a.player.runtime.skill_input.entries
            [..a.player.runtime.skill_input.shortcuts_pressed.len()]
            .iter()
            .position(|&skill| skill == Some(key))
            .context("missing APC shortcut")?;
        press_slot(a, slot, now);
    } else {
        a.ai.select(key, now).context("missing follow-up KEY")?;
    }
    Ok(())
}

/// 测试用的快捷键独立对照。只按角色自己的键位，撤掉决策目标，不生成或修改 KEY。
fn shortcut_probe(a: &mut Apc, map: &CNRDMap, slot: usize) -> Result<Value> {
    a.setMaster(11, 11);
    a.player.runtime.damage.clock = || 0;
    a.player.update(0, &Default::default(), Some(map))?;
    press_slot(a, slot, 1);
    let mut sent = Vec::new();
    let mut states = BTreeSet::new();
    for now in (1..=2001).step_by(20) {
        a.advance(None, map, now, true)?;
        states.insert(a.player.runtime.action.state.native_code());
        for msg in a.outgoing.drain(..) {
            if msg.opcode == USE_SKILL {
                sent.push(UseSkillPacket::decode_body(&msg.body)?.skill);
            }
        }
    }
    Ok(json!({"slot":slot,"used":sent,"states":states}))
}

/// 按登记表编号分组独立装配，每条候选从站立开始。必须显式指定输出目录，避免日常测试写入报告。
#[test]
#[ignore = "由 tests/test_apc_coverage.py 启动全表回放"]
fn apc_archive_playback() -> Result<()> {
    use std::{io::Write, path::PathBuf};
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut log = std::fs::File::create(std::env::var("APC_REPORT")?)?;
    let pvf = Archive::open(root.join("dnf-client/Script.pvf"), &Default::default())?;
    let values = OperatingValues::load(&pvf)?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let rules = EquipmentRules::load(&pvf)?;
    let list = "aicharacter/aicharacter.lst";
    let table = dnf_pvf::appearance::numbered_paths(&pvf.read(list)?)?;
    let map = CNRDMap {
        tiles: vec![],
        extended_tiles: vec![],
        virtual_movable_area: vec![],
        passive_objects: vec![],
    };
    let mode = std::env::var("APC_MODE")
        .unwrap_or_else(|_| "3".into())
        .parse::<i32>()?;
    let matrix = std::env::var_os("APC_MODE").is_some();
    let mut target =
        PlayerCharacter::load_job_in_mode(&pvf, 0, [400., 300., 0.], 0, 0, 60, 0, mode)?;
    target.runtime.network_identity = Some([0x111, 22]);
    let batch = std::env::var("APC_BATCH").unwrap_or_else(|_| "0/1".into());
    let (part, total) = batch.split_once('/').context("APC_BATCH")?;
    let (part, total) = (part.parse::<usize>()?, total.parse::<usize>()?);
    for (i, (id, name)) in table.into_iter().enumerate() {
        if i % total != part {
            continue;
        }
        let path = relative(list, &name)?;
        let scripts = Arc::new(Scripts::load(&pvf, &values, &path, 0)?);
        let c = &scripts.character;
        let mut slots = Vec::new();
        let mut candidates = BTreeSet::<usize>::new();
        for difficulty in 0..4 {
            let trees = c.compile(&pvf, &values, &path, difficulty)?;
            let mut row = Vec::new();
            for (slot, tree) in trees.iter().enumerate() {
                let Some(tree) = tree else {
                    row.push(None);
                    continue;
                };
                let mut keys = BTreeSet::new();
                returns(tree, &mut keys);
                if slot == 0 || slot == 2 {
                    candidates.extend(&keys);
                }
                row.push(Some(keys));
            }
            slots.push(row);
        }
        let info = MapMonster {
            prefix: 0,
            list_index: 0,
            monster_unique_id: 10000,
            monster_index: id.try_into()?,
            monster_level: c.profile.identity.level,
            monster_type: 5,
            is_box_monster: 0,
            box_index: 0,
        };
        let mut runs = Vec::new();
        let mut learned = Vec::new();
        let mut shortcuts = Vec::new();
        let keys = (0..c.keys.len()).filter(|&k| pvf.find(&c.keys[k].file).is_ok());
        let spawn = |ai| {
            Apc::from_scripts_in_mode(
                &pvf,
                &catalog,
                &rules,
                ai,
                info.clone(),
                [300, 300, 0],
                100,
                0,
                mode,
            )
        };
        for key in std::iter::once(None).chain(keys.map(Some)) {
            let mut a = match spawn(scripts.clone()) {
                Ok(a) => a,
                Err(e) => {
                    runs.push(json!({"load_error":format!("{e:#}")}));
                    break;
                }
            };
            if key.is_none() {
                learned.clone_from(&a.learned);
                shortcuts.extend_from_slice(
                    &a.player.runtime.skill_input.entries
                        [..a.player.runtime.skill_input.shortcuts_pressed.len()],
                );
            }
            match play(&mut a, &target, &map, key, matrix) {
                Ok(row) => runs.push(row),
                Err(e) => runs.push(json!({"key":key,"error":format!("{e:#}")})),
            }
        }
        let mut difficulty_runs = Vec::new();
        let mut manual = Vec::new();
        if matrix {
            for (slot, skill) in shortcuts.iter().enumerate() {
                if skill.is_some() {
                    let mut a = spawn(scripts.clone())?;
                    let probe = shortcut_probe(&mut a, &map, slot).with_context(|| {
                        format!("APC {id} mode {mode} slot {slot} skill {skill:?}")
                    })?;
                    manual.push(probe);
                }
            }
            let mut patterns = vec![c.pattern.scripts(0)?];
            for difficulty in 1..=3 {
                let pattern = c.pattern.scripts(difficulty)?;
                if patterns.contains(&pattern) {
                    continue;
                }
                patterns.push(pattern);
                let ai = Arc::new(Scripts::load(&pvf, &values, &path, difficulty)?);
                let mut a = spawn(ai)?;
                let run = play(&mut a, &target, &map, None, false)?;
                difficulty_runs.push(json!({"difficulty":difficulty,"run":run}));
            }
        }
        writeln!(
            log,
            "{}",
            json!({
                "id":id, "path":path, "job":c.profile.identity.job, "level":info.monster_level,
                "mode":mode, "difficulty_runs":difficulty_runs, "slots":slots, "candidates":candidates,
                "keys":c.keys.iter().map(|k|(&k.name,&k.file)).collect::<Vec<_>>(),
                "quick":c.profile.quick_skills, "skills":c.profile.skills,
                "learned":learned, "shortcuts":shortcuts, "manual":manual,
                "diagnostics":scripts.diagnostics, "runs":runs
            })
        )?;
    }
    Ok(())
}

/// 同一张原表随地图等级变化。快捷技能和普通技能都参与零值换算，重复编号按第二遍结果安装。
#[test]
fn apc_skill_levels_and_equipment() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf = Archive::open(root.join("dnf-client/Script.pvf"), &Default::default())?;
    let values = OperatingValues::load(&pvf)?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let rules = EquipmentRules::load(&pvf)?;
    let list = "aicharacter/aicharacter.lst";
    let table = dnf_pvf::appearance::numbered_paths(&pvf.read(list)?)?;
    for (id, level, skill, rank) in [
        (20404, 30, 45, 1),
        (20404, 31, 45, 2),
        (20404, 60, 45, 2),
        (20404, 40, 7, 3),
        (20404, 41, 7, 4),
        (15401, 60, 11, 30),
        (10405, 35, 13, 11),
        (602, 40, 67, 1),
        (5613, 40, 13, 1),
    ] {
        let path = relative(list, &table[&id])?;
        let scripts = Arc::new(Scripts::load(&pvf, &values, &path, 0)?);
        let info = MapMonster {
            prefix: 0,
            list_index: 0,
            monster_unique_id: 10000,
            monster_index: id.try_into()?,
            monster_level: level,
            monster_type: 5,
            is_box_monster: 0,
            box_index: 0,
        };
        let a = Apc::from_scripts(
            &pvf,
            &catalog,
            &rules,
            scripts.clone(),
            info,
            [300, 300, 0],
            100,
            0,
        )?;
        assert!(
            a.learned.contains(&[skill, rank]),
            "{id} {level} {:?}",
            a.learned
        );
        if id == 10405 {
            assert_eq!(a.player.runtime.skill_input.entries[5], Some(13));
        }
        if level == 60 {
            let attributes = crate::character::attributes::CharacterAttributes::from_apc(
                &pvf,
                60,
                &scripts.character.profile,
            )?;
            let attack = attributes.weapon_attack.map(|v| v.integer());
            assert_eq!(attack, if id == 15401 { [452, 500] } else { [500, 452] });
            assert_eq!(
                attributes.equipment_defense.map(|v| v.integer()),
                [7200, 9600]
            );
        }
    }
    Ok(())
}

/// 对站立单键中未出现同号用技的样本，保留同一个角色的武器、冷却、输入和物件。
/// 按键编号均取自身 AIC。这里指定激活时刻，不绕过职业动作和相应的费用检查。
#[test]
fn apc_followup_keys() -> Result<()> {
    use crate::character::{StateRequest, state::CharacterState};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf = Archive::open(root.join("dnf-client/Script.pvf"), &Default::default())?;
    let values = OperatingValues::load(&pvf)?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let rules = EquipmentRules::load(&pvf)?;
    let list = "aicharacter/aicharacter.lst";
    let paths = dnf_pvf::appearance::numbered_paths(&pvf.read(list)?)?;
    let map = CNRDMap {
        tiles: vec![],
        extended_tiles: vec![],
        virtual_movable_area: vec![],
        passive_objects: vec![],
    };
    let cases: &[(u16, &[(i32, i32)], &[i32])] = &[
        (201, &[(1, 5), (1501, 9)], &[52, 88]),
        (406, &[(1, 0), (3501, 1)], &[47, 74]),
        (406, &[(1, 0), (3501, 3)], &[47, 2]),
        (500, &[(1, 4), (2481, 5)], &[18, 60]),
        (20401, &[(1, 1), (2001, 6)], &[13, 35]),
        (20604, &[(1, 5)], &[190]),
        (20606, &[(1, 0), (2001, 2), (2081, 4)], &[13, 2, 56]),
        (408, &[(1, 11), (2301, 7)], &[18, 60]),
        (416, &[(1, 11), (2301, 7)], &[18, 60]),
        (421, &[(1, 14), (2301, 8)], &[18, 60]),
        (422, &[(1, 11), (2301, 7)], &[18, 60]),
        (1301, &[(1, 14), (2301, 8)], &[18, 60]),
        (615, &[(1, 5), (2481, 4)], &[18, 60]),
        (621, &[(1, 5), (2481, 4)], &[18, 60]),
        (622, &[(1, 5), (2481, 4)], &[18, 60]),
        (603, &[(1, 2), (1801, 4)], &[52, 62]),
        (620, &[(1, 2), (1501, 0)], &[52, 88]),
        (602, &[(1, 5), (2001, 7)], &[76, 79]),
        (616, &[(1, 3), (2001, 1)], &[76, 81]),
        (617, &[(1, 1)], &[34]),
        (5002, &[(1, 1)], &[62]),
        (5301, &[(1, 3)], &[62]),
        (5406, &[(1, 1)], &[62]),
        (10621, &[(1, 3)], &[26]),
        (25623, &[(1, 3)], &[26]),
        (20401, &[(1, 1), (2001, 3)], &[13, 31]),
        (20401, &[(1, 1), (2001, 4)], &[13, 4]),
        (20411, &[(1, 2), (2001, 6)], &[13, 31]),
        (20600, &[(1, 2), (2001, 6)], &[13, 31]),
        (20607, &[(1, 2), (2001, 6)], &[13, 31]),
        (20412, &[(1, 3), (2001, 6)], &[13, 4]),
        (20601, &[(1, 3), (2001, 6)], &[13, 4]),
        (20412, &[(1, 3), (2001, 25)], &[13, 3]),
        (20601, &[(1, 3), (2001, 25)], &[13, 3]),
        (20606, &[(1, 0), (2001, 3)], &[13, 3]),
        (20612, &[(1, 2), (2001, 0)], &[13, 76]),
        (15201, &[(1, 5)], &[3, 3]),
        (15202, &[(1, 5)], &[3, 3]),
        (15203, &[(1, 5)], &[3, 3]),
        (15408, &[(1, 5)], &[3, 3]),
        (15501, &[(1, 6)], &[3, 3]),
        (15801, &[(1, 3)], &[3, 3]),
        (10404, &[(1, 8)], &[5]),
        (10403, &[(1, 5)], &[190]),
        (20604, &[(1, 18)], &[63]),
        (15606, &[(1, 2)], &[39]),
        (20301, &[(1, 1), (2001, 2), (2241, 16)], &[13, 3, 33]),
        (20414, &[(1, 1), (2001, 2), (2241, 16)], &[13, 3, 33]),
        (20405, &[(1, 0), (2001, 1)], &[13, 3]),
        (20405, &[(1, 0), (2001, 4)], &[13, 31]),
        (20405, &[(1, 0), (2001, 7)], &[13, 2]),
        (20405, &[(1, 0), (2001, 8)], &[13, 2]),
        (20405, &[(1, 0), (2001, 10)], &[13, 4]),
        (20404, &[(1, 14)], &[19, 24]),
        // 5434DA 拒绝状态 3。原 KEY 的第二条输入要等击退结束，届时 73FBDD 不再允许替身草人。
        (15401, &[(1, 10)], &[]),
        (15402, &[(1, 6)], &[]),
        (15404, &[(1, 6)], &[]),
        // 同角色同状态的阳性对照。直接提交一次角色输入，检查 734690 内外两次实际用技。
        (15401, &[], &[3, 3]),
        (15402, &[], &[3, 3]),
        (15404, &[], &[3, 3]),
    ];
    let mut errors = vec![];
    // 六个没有 KEY 字面引用且站立时未出现同号提交的位置，单独核对绑定。原 AI 不变。
    let manual_cases: &[(u16, &[(i32, i32)], &[i32])] = &[
        (610, &[(1, 190)], &[190]),
        (5603, &[(1, 190)], &[190]),
        (10613, &[(1, 79), (2001, 80)], &[79, 80]),
        (10613, &[(1, 79), (2001, 81)], &[79, 81]),
        (10614, &[(1, 20)], &[5]),
        (15207, &[(1, 3)], &[3, 3]),
    ];
    for mode in [3, 4, 6, 10] {
        let mut target =
            PlayerCharacter::load_job_in_mode(&pvf, 0, [1200., 350., 0.], 0, 0, 60, 0, mode)?;
        target.runtime.network_identity = Some([0x111, 22]);
        let inputs = cases
            .iter()
            .map(|case| (false, case))
            .chain(manual_cases.iter().map(|case| (true, case)));
        for (manual, &(index, keys, expected)) in inputs {
            let path = relative(list, &paths[&u32::from(index)])?;
            let scripts = Arc::new(Scripts::load(&pvf, &values, &path, 0)?);
            let info = MapMonster {
                prefix: 0,
                list_index: 0,
                monster_unique_id: 10000,
                monster_index: index,
                monster_level: scripts.character.profile.identity.level,
                monster_type: 5,
                is_box_monster: 0,
                box_index: 0,
            };
            let mut a = Apc::from_scripts_in_mode(
                &pvf,
                &catalog,
                &rules,
                scripts,
                info,
                [300, 300, 0],
                100,
                0,
                mode,
            )?;
            a.setMaster(11, 11);
            a.player.runtime.damage.clock = || 0;
            a.player.update(0, &Default::default(), Some(&map))?;
            let job = a.player.skill_environment.job;
            let mage = job == 3 && index != 15606;
            if expected == [190] {
                a.player.receive_state(&StateRequest {
                    state: CharacterState::Damage,
                    arguments: vec![4, 0, 0, 0, 1000],
                    priority: 3,
                    sent: true,
                })?;
            }
            if expected == [63] {
                a.player.receive_state(&StateRequest {
                    state: CharacterState::DashAttack,
                    arguments: vec![],
                    priority: 3,
                    sent: true,
                })?;
            }
            if index == 15606 {
                // 普攻第三段的命中回调会创建待机炫纹并打开该受体的发射窗口。
                use crate::action::{Candidate, Key, Kind};
                let id = [0x112, 2];
                let candidate = Candidate {
                    key: Key::Monster(id),
                    network: Some(id),
                    kind: Kind::Monster(1),
                    team: Some(1),
                    position: [400, 300, 0],
                    right: false,
                    level: 60,
                    hp: Some(100),
                    max: Some(100),
                    mp: None,
                    alive: true,
                    confused: false,
                    master: None,
                    ai_target: None,
                    attack: None,
                    velocity: None,
                };
                a.player
                    .objects
                    .install_scene(a.identity(), false, Arc::from([candidate]));
                a.player.objects.install_native_targets(Arc::from([
                    crate::passive_object::NativeTarget {
                        candidate,
                        state: 0,
                        height: 80,
                        sleeping: false,
                        grabbable: true,
                    },
                ]));
                a.player.runtime.action.state = CharacterState::NormalAttack;
                a.player.runtime.action.attack_index = 2;
                a.player.chaser_hit(id, false, 3)?;
                a.player.receive_state(&StateRequest {
                    state: CharacterState::Standing,
                    arguments: vec![],
                    priority: 3,
                    sent: true,
                })?;
            }
            if index == 617 {
                a.player.runtime.hp.value = 1;
            }
            if job == 1 && expected == [62] {
                use crate::character::state::{JumpMode, JumpPhase};
                a.player.runtime.physics.axes[2].position = 160.;
                a.player.receive_state(&StateRequest {
                    state: CharacterState::Jump,
                    arguments: JumpPhase::Airborne.arguments(JumpMode::Normal, 0).to_vec(),
                    priority: 3,
                    sent: true,
                })?;
            }
            if mage || matches!(index, 10621 | 25623) {
                a.player.receive_state(&StateRequest {
                    state: CharacterState::Knockback,
                    arguments: vec![4, 100, 0, 0, 1000],
                    priority: 3,
                    sent: true,
                })?;
            }
            if keys.is_empty() {
                assert!(mage);
                a.player.runtime.skill_input.pending_skill = Some(3);
            }
            let mut sent = vec![];
            let mut states = BTreeSet::new();
            let upper_frame = if expected == [63] {
                Some(
                    dnf_pvf::sd::Document::parse(&pvf.read("data/skill/priest.sd")?)?
                        .int("sp start frame index")?,
                )
            } else {
                None
            };
            let mut launched = false;
            for now in (1..=7001).step_by(20) {
                for &(_, key) in keys.iter().filter(|(at, _)| *at == now) {
                    if upper_frame.is_none() && expected != [190] {
                        activate(&mut a, key, now, manual)?;
                    }
                }
                // 4EE246 仅恢复阶段开放 190。冲击帧先按下又松开不会排队到恢复时。
                if expected == [190]
                    && !launched
                    && a.player.runtime.action.state == CharacterState::Damage
                    && crate::global::state::GetDownState(&a.player.runtime.action)
                        == crate::character::state::DamagePhase::Recovery
                {
                    activate(&mut a, keys[0].1, now, manual)?;
                    launched = true;
                }
                if let Some(frame) = upper_frame
                    && !launched
                    && a.player
                        .runtime
                        .resources
                        .motions
                        .motion_snapshot()
                        .is_some_and(|m| m.frame >= frame)
                {
                    // 只固定原 switch 的首个百分之十分支。按键和后续状态仍由程序执行。
                    let seed = (0..)
                        .find(|&seed| {
                            crate::random::SeededRandom { seed }.next_value() % 10000 < 1000
                        })
                        .unwrap();
                    a.player.runtime.damage.random.borrow_mut().seed = seed;
                    a.ai.select(keys[0].1, now).context("missing upper KEY")?;
                    launched = true;
                }
                // 套用角色的两次方向输入，让鬼影步自己计算跑动和无敌阶段。KEY 切换后重交当前方向。
                if expected == [18, 60]
                    && !matches!(index, 421 | 1301)
                    && (matches!(now, 2001 | 2041) || keys[1].0 == now)
                {
                    use dnf_pvf::monster::ai::key::{Input, Wait};
                    let right = Input {
                        code: 1,
                        hold: if now == 2001 { 1 } else { 500 },
                        check: 0,
                        wait: Wait::Pass,
                    };
                    a.ai.press(now, Some(right), true, None, || 0)
                        .for_each(drop);
                }
                if index == 603 && now == 1201 {
                    // 受击回调由技能自身更新挫折意志计数，不直接写入层数。
                    use crate::combat::character_hit::{DefenseHit, HitCharacter};
                    for _ in 0..3 {
                        a.player.before_defense(DefenseHit {
                            attack: &crate::attack::AttackInfo {
                                damage: 50.,
                                damage_reaction: 1,
                                ..Default::default()
                            },
                            direction: MovementDirection::Right,
                            contact: crate::collision::CollisionBox::from_bounds([
                                0, 0, 25, 20, 10, 30,
                            ]),
                            stuck: false,
                            seed: None,
                            attacker_flags: 0x211,
                        })?;
                        a.player.after_defense([0x211, 1])?;
                    }
                }
                let focus =
                    (expected == [18, 60] && a.ai.playing()).then_some(Target::Actor(&target));
                a.advance(focus, &map, now, true)?;
                states.insert(a.player.runtime.action.state.native_code());
                for msg in a.outgoing.drain(..) {
                    if msg.opcode == USE_SKILL {
                        sent.push(i32::from(UseSkillPacket::decode_body(&msg.body)?.skill));
                    }
                }
            }
            if mage {
                if expected.is_empty() {
                    assert!(states.contains(&3));
                }
                assert!(!a.ai.playing());
            }
            if sent != expected {
                errors.push(format!(
                    "{mode}/{index}/{keys:?} got {sent:?}, states {states:?}"
                ));
            }
        }
    }
    ensure!(errors.is_empty(), "{}", errors.join("\n"));
    Ok(())
}
