//! 原始 APC 双席回放。使用真实控制权、协议、重复数据报去重和目标端结算。
use super::*;
use dnf_game::{
    ai_character::{Controller, Scripts},
    character::equipment::EquipmentRules,
};
use dnf_protocol::{
    party::Party,
    peer::{HIT, HP_DAMAGE, USE_SKILL, UseSkillPacket},
};
use dnf_pvf::{equipment::Catalog, monster::ai::OperatingValues};
use serde_json::json;
use std::collections::BTreeMap;
use std::{io::Write, sync::Arc};

struct Seats {
    host: DungeonScene,
    owner: ActiveCharacter,
    peer: DungeonScene,
    other: ActiveCharacter,
    maps: MapCatalog,
    catalog: Catalog,
    rules: EquipmentRules,
}

#[derive(serde::Deserialize, serde::Serialize, Debug)]
struct Case {
    id: u16,
    path: String,
    mode: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tower: Option<u16>,
    difficulty: usize,
    keys: Vec<(i32, i32)>,
    distance: i32,
    ms: i32,
    #[serde(default)]
    expected: Option<Vec<i32>>,
    #[serde(default)]
    manual: bool,
}

impl Seats {
    /// 两个玩家分别持有自己的连接，房主控制 APC，另一端持有被击者。
    fn new(assets: &mut Assets) -> Result<Self> {
        let (host, owner) = equipment::tests::party_room(assets, 9, 0)?;
        let (peer, other) = equipment::tests::party_room(assets, 10, 0)?;
        Ok(Self {
            host,
            owner,
            peer,
            other,
            maps: MapCatalog::load(&assets.pvf)?,
            catalog: Catalog::load_runtime(&assets.pvf)?,
            rules: EquipmentRules::load(&assets.pvf)?,
        })
    }

    /// 仅复用静态地图和装扮资源，战斗、角色、物件和按键记录每例重建。
    fn replay(
        &mut self,
        assets: &Assets,
        case: &Case,
        values: &OperatingValues,
    ) -> Result<serde_json::Value> {
        let Self {
            host,
            owner,
            peer,
            other,
            maps,
            catalog,
            rules,
        } = self;
        let pvf = &assets.pvf;
        let scripts = Arc::new(Scripts::load(
            pvf,
            values,
            &case.path,
            case.difficulty.try_into()?,
        )?);
        // 控制碰撞地形不变，另按两座塔实际 DGN 启用职业、怪物和物件的塔内规则。
        let tower = if let Some(id) = case.tower {
            ensure!(case.mode == 10, "tower mode");
            let script = dnf_pvf::town::dungeon::DungeonScript::load(pvf, id.into())?;
            let table = dnf_pvf::parameter::TowerEqualization::load(pvf, &script)?;
            let difficulty =
                dnf_game::dungeon::battle::MonsterDifficulty::for_tower(&script, 0, id)?;
            let room = host.entry.room().unwrap();
            Some((
                table,
                dnf_game::dungeon::Room {
                    shadow_type: room.shadow_type,
                    monster_difficulty: difficulty,
                    start: room.start.clone(),
                    map_index: room.map_index,
                    gates: vec![],
                    collision: room.collision.clone(),
                    start_area: room.start_area,
                },
            ))
        } else {
            None
        };
        let point = host.world.ground_position([300, 340]);
        let party = Party {
            id: 1,
            title: 0,
            capacity: 2,
            members: [Some(9), Some(10), None, None],
            leader: 0,
        };
        for (scene, local, member) in [(&mut *host, &mut *owner, 9), (&mut *peer, &mut *other, 10)]
        {
            scene.combat.battle = Battle::load_with_equipment(
                pvf,
                maps,
                tower
                    .as_ref()
                    .map_or_else(|| scene.entry.room().unwrap(), |(_, room)| room),
                true,
                0,
                Some(catalog),
            )?;
            let battle = &mut scene.combat.battle;
            battle.monsters.clear();
            let info = dnf_protocol::dungeon::MapMonster {
                prefix: 0,
                list_index: 0,
                monster_unique_id: 30000,
                monster_index: case.id,
                monster_level: scripts.character.profile.identity.level,
                monster_type: 5,
                is_box_monster: 0,
                box_index: 0,
            };
            let mut a = Apc::from_scripts_in_mode(
                pvf,
                catalog,
                rules,
                scripts.clone(),
                info,
                [point[0], point[1], 0],
                100,
                0,
                case.mode,
            )?;
            if !case.keys.is_empty() || case.expected.is_some() {
                a.ai = Controller::new(scripts.clone(), case.ms + 1000);
            }
            if let Some((table, _)) = &tower {
                a.register_tower(table)?;
            }
            a.player.runtime.damage.clock = || 0;
            battle.apcs.clear();
            battle.apcs.push(a);
            battle.install_control(member, Some(party), 0);
            battle.apcs[0].player.update(0, &Default::default(), None)?;
            scene.outgoing.clear();
            scene.previous = None;
            if case.expected.is_some() {
                case.prepare(&mut battle.apcs[0])?;
            }
            scene.last_object_hit = Default::default();
            scene.last_object_stuck = Default::default();
            // party_room 的默认测试装备有自己的限时状态。与下方重新加载的无装备角色同步替换。
            local.attack_instances = Default::default();
            scene.others[0].active.attack_instances = Default::default();
            for (player, id) in [
                (&mut local.player, member),
                (&mut scene.others[0].active.player, 19 - member),
            ] {
                let x = if id == 9 {
                    point[0] - 200
                } else {
                    point[0] + case.distance
                };
                *player = PlayerCharacter::load_job_in_mode(
                    pvf,
                    0,
                    [x as f32, point[1] as f32, 0.],
                    0,
                    0,
                    60,
                    0,
                    case.mode,
                )?;
                if let Some((table, _)) = &tower {
                    player.install_tower_skills(pvf, table, &[])?;
                }
                player.runtime.controlling = member == id;
                player.runtime.network_identity = Some([0x111, id]);
                player.runtime.damage.clock = || 0;
                player.runtime.damage_box_enabled = id == 10;
                player.runtime.attributes.set_base("[hp max]", 100000)?;
                player.runtime.assign_hp(100000, true);
                player.update(0, &Default::default(), None)?;
            }
        }
        let mut launched = false;
        let upper_frame = if case.expected.as_deref() == Some(&[63]) {
            Some(
                dnf_pvf::sd::Document::parse(&pvf.read("data/skill/priest.sd")?)?
                    .int("sp start frame index")?,
            )
        } else {
            None
        };
        let mut hits = 0;
        let mut damage = 0;
        let mut used = vec![];
        let mut rejected = vec![];
        let mut reverse = vec![];
        let mut live_removals = vec![];
        let mut announced = std::collections::BTreeSet::new();
        let mut late_removals = 0;
        let mut counts = BTreeMap::new();
        for now in (1..=case.ms).step_by(20) {
            case.input(
                &mut host.combat.battle.apcs[0],
                now,
                &mut launched,
                upper_frame,
            )?;
            for player in [&mut owner.player, &mut other.player] {
                player.runtime.resources.now_ms = now;
                player.update(now, &Default::default(), Some(&host.world.collision_map))?;
            }
            // 与 DungeonScene::advance_battle 一致，先按上一帧的姿态判交，再推进角色与发布创建。
            host.collect_apc_contacts(owner, now)?;
            let b = &mut host.combat.battle;
            b.update(
                &mut owner.player,
                &host.world.collision_map,
                now,
                &[&host.others[0].active.player],
            )
            .with_context(|| format!("host {now}"))?;
            b.create_apc_objects(
                pvf,
                &host.world.collision_map,
                &mut owner.player,
                &[&host.others[0].active.player],
                now,
            )?;
            let mut messages = std::mem::take(&mut host.outgoing);
            host.combat.battle.collect_peer(
                [0x111, 9],
                host.combat.position,
                now,
                &mut messages,
            )?;
            if !messages.is_empty() {
                for msg in equipment::tests::transfer(0, messages)? {
                    let op = msg.opcode;
                    *counts.entry(op).or_insert(0) += 1;
                    if op == HIT {
                        hits += 1;
                    }
                    if op == USE_SKILL {
                        used.push(UseSkillPacket::decode_body(&msg.body)?.skill);
                    }
                    let raw = msg.body.clone();
                    let accepted = peer
                        .receive(9, msg, other, pvf)
                        .with_context(|| format!("peer {op:X} at {now} {raw:02X?}"))?;
                    // 不改变正式接收结果。单独核实注销拒收前是否有成功创建，以及双方是否尚存同号对象。
                    if accepted
                        && op == dnf_protocol::peer::CREATE_PASSIVE_OBJECT
                        && let Ok(header) = dnf_protocol::peer::PassiveObjectHeader::decode(&raw)
                    {
                        announced.insert(header.identity);
                    }
                    if op == dnf_protocol::peer::DESTROY_OBJECT {
                        let id = dnf_protocol::peer::DestroyObjectPacket::decode_body(&raw)?.0;
                        if !accepted {
                            if host.combat.battle.has_object(id)
                                || peer.combat.battle.has_object(id)
                            {
                                live_removals.push((now, id));
                            } else if announced.contains(&id) {
                                late_removals += 1;
                            }
                        }
                    }
                    if !accepted {
                        if std::env::var_os("APC_TRACE").is_some() {
                            for sc in [&*host, &*peer] {
                                let a = &sc.combat.battle.apcs[0];
                                eprintln!(
                                    "{} {now} {op:X} {raw:02X?} state={:?} {:?}",
                                    case.id,
                                    a.player.runtime.action.state,
                                    a.player
                                        .objects
                                        .instances
                                        .iter()
                                        .map(|o| (
                                            o.local_identity(),
                                            o.definition.index,
                                            o.dead,
                                            o.attack.is_some()
                                        ))
                                        .collect::<Vec<_>>()
                                );
                            }
                        }
                        rejected.push((now, op, raw));
                    }
                }
            }
            peer.collect_apc_contacts(other, now)?;
            peer.combat.battle.update(
                &mut other.player,
                &peer.world.collision_map,
                now,
                &[&peer.others[0].active.player],
            )?;
            let mut reports = other
                .player
                .runtime
                .damage
                .reports
                .drain(..)
                .map(|r| r.message())
                .collect::<Vec<_>>();
            // 角色的异常伤害、扣血等另经 0C 发送。帧末与正式客户端一样同步当前余额。
            peer.collect_status(other)?;
            peer.collect_motion(other, now)?;
            reports.extend(other.drain_notifications());
            reports.append(&mut peer.outgoing);
            if !reports.is_empty() {
                for msg in equipment::tests::transfer(1, reports)? {
                    if msg.opcode == HP_DAMAGE {
                        damage += 1;
                    }
                    let op = msg.opcode;
                    let body = msg.body.clone();
                    if !host
                        .receive(10, msg, owner, pvf)
                        .with_context(|| format!("host {op:X} at {now} {body:02X?}"))?
                    {
                        reverse.push((now, op, body));
                    }
                }
            }
        }
        let before = [
            other.player.runtime.hp.value,
            host.others[0].active.player.runtime.hp.value,
        ];
        let pending = other.player.runtime.hp.synchronization_started_ms;
        // 4CBD70 按首个待同步请求后一千毫秒的严格边界刷新。单独保留采样时余额。
        if pending != -1 {
            let player = &mut other.player;
            let at = case.ms + (pending + 1001 - player.runtime.elapsed_ms()).max(1);
            player.runtime.resources.now_ms = at;
            player.update(at, &Default::default(), None)?;
            let tail = other.drain_notifications();
            if !tail.is_empty() {
                for msg in equipment::tests::transfer(1, tail)? {
                    let op = msg.opcode;
                    let body = msg.body.clone();
                    if !host.receive(10, msg, owner, pvf)? {
                        reverse.push((at, op, body));
                    }
                }
            }
        }
        Ok(
            json!({"used":used,"before":before,"pending":pending,"hits":hits,"reports":damage,"counts":counts,"rejected":rejected,
            "reverse":reverse,"live_removals":live_removals,"late_removals":late_removals,
            "hp":[other.player.runtime.hp.value,host.others[0].active.player.runtime.hp.value]}),
        )
    }
}

/// 隔离写出每一组的输入与真实收包记录。由 Python 检查行数、异常和命中。
#[test]
#[ignore = "由 tests/test_apc_network.py 分片运行"]
fn apc_network_matrix() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut assets = Assets::open(&root.join("dnf-client"))?;
    let mut seats = Seats::new(&mut assets)?;
    let values = OperatingValues::load(&assets.pvf)?;
    let mut out = std::fs::File::create(std::env::var("APC_NETWORK_OUT")?)?;
    let cases: Vec<Case> =
        serde_json::from_slice(&std::fs::read(std::env::var("APC_NETWORK_IN")?)?)?;
    for case in cases {
        let result = seats
            .replay(&assets, &case, &values)
            .unwrap_or_else(|e| json!({"error":format!("{e:#}")}));
        writeln!(out, "{}", json!({"case":case,"result":result}))?;
    }
    Ok(())
}

use dnf_game::character::{StateRequest, movement::MovementDirection, state::CharacterState};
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

impl Case {
    /// 预置时双方同步受击、跳跃和派生阶段，后续走正式控制权。
    fn prepare(&self, a: &mut Apc) -> Result<()> {
        let index = self.id;
        let expected = self.expected.as_deref().unwrap_or_default();
        let keys = &self.keys;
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
            let id = [0x111, 10];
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
            use dnf_game::character::state::{JumpMode, JumpPhase};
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

        Ok(())
    }

    /// 伤害恢复帧与冲刺派生按当前播放进度取样。
    fn input(
        &self,
        a: &mut Apc,
        now: i32,
        started: &mut bool,
        upper_frame: Option<i32>,
    ) -> Result<()> {
        let manual = self.manual;
        let index = self.id;
        let keys = &self.keys;
        let expected = self.expected.as_deref().unwrap_or_default();
        let mut launched = *started;
        for &(_, key) in keys.iter().filter(|(at, _)| *at == now) {
            if upper_frame.is_none() && expected != [190] {
                activate(a, key, now, manual)?;
            }
        }
        // 4EE246 仅恢复阶段开放 190。冲击帧先按下又松开不会排队到恢复时。
        if expected == [190]
            && !launched
            && a.player.runtime.action.state == CharacterState::Damage
            && a.player.runtime.action.damage_phase
                == dnf_game::character::state::DamagePhase::Recovery
        {
            activate(a, keys[0].1, now, manual)?;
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
                .find(|&seed| dnf_game::random::SeededRandom { seed }.next_value() % 10000 < 1000)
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
        if self.expected.is_some() && index == 603 && now == 1201 {
            // 受击回调由技能自身更新挫折意志计数，不直接写入层数。
            use dnf_game::combat::character_hit::{DefenseHit, HitCharacter};
            for _ in 0..3 {
                a.player.before_defense(DefenseHit {
                    attack: &dnf_game::attack::AttackInfo {
                        damage: 50.,
                        damage_reaction: 1,
                        ..Default::default()
                    },
                    direction: MovementDirection::Right,
                    contact: dnf_game::collision::CollisionBox::from_bounds([0, 0, 25, 20, 10, 30]),
                    stuck: false,
                    seed: None,
                    attacker_flags: 0x211,
                })?;
                a.player.after_defense([0x211, 1])?;
            }
        }
        *started = launched;
        Ok(())
    }
}
