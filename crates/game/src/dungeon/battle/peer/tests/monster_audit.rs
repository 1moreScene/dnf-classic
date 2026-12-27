//! 由 Python 展开正式地下城目录。自然选招和指定原攻击槽分开记录，避免将强制发动算作 AI 成功。
use super::*;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io::Write;

/// 指定攻击槽的回放先走原唤醒阶段，不能把睡眠中的骑士直接当作活动攻击者。
pub(super) fn awaken_knight(m:&mut Monster)->Result<i32> {
    if !m.soldier_sleeping(){return Ok(0);}
    m.trigger_soldier(0);
    m.advance_knight_wake(0)?;
    let now=if m.info.monster_index==711 {m.data.idle.clip.duration_ms()} else {m.advance_knight_wake(5000)?;5000+m.data.attack_motion.extra[&if m.data.statue.is_some(){0}else{4}].clip.duration_ms()};
    m.advance_knight_wake(now)?;
    ensure!(!m.soldier_sleeping(),"wake did not finish");
    Ok(now)
}

impl Monster {
    /// 单槽主体与完整房间回放共用发动前置，出生后的等待时间不计入动作时长。
    pub(in crate::dungeon::battle) fn prepare_attack_replay(&mut self, slot: usize) -> Result<i32> {
        let mut start = awaken_knight(self)?;
        // 81FFEA 拒绝计时器小于或等于五秒的精神攻击。
        if self.lotus.is_some() && self.data.skills[slot].index == 16 {
            start = 5001;
        }
        // 823D20 的念气罩在出生后第一次间隔内会被取消。
        if let Some(params) = &self.data.leader && self.data.skills[slot].index == 5 {
            start = params.guard_interval;
        }
        // 从闭眼冷却期间开始，避免到期的状态 20 在下一帧中断被测动作。
        if native_rtti::evil_eye(self.info.monster_index) {
            self.native.eye_cycle = Some(start);
        }
        Ok(start)
    }
}

/// 保留实际出生点、地形和怪物等级。测试目标依次位于远处、近处和背后，关闭受击以免提前死亡。
fn simulate(
    pvf: &Archive,
    room: &Room,
    battle: &mut Battle,
    player: &mut PlayerCharacter,
    forced: Option<(usize, bool)>,
    probe: Option<(u32, i32, i32)>,
) -> Result<Value> {
    simulate_room(pvf, room, battle, player, forced, probe, false)
}

/// 受击组独立建房，允许目标正常受到攻击，主怪在指定时刻跨过各生命比例。保留 AI 自行选招。
fn simulate_room(
    pvf: &Archive,
    room: &Room,
    battle: &mut Battle,
    player: &mut PlayerCharacter,
    forced: Option<(usize, bool)>,
    probe: Option<(u32, i32, i32)>,
    reactions: bool,
) -> Result<Value> {
    battle.install_control(11, None, 0);
    let origin = battle.monsters.first().map_or_else(
        || battle.apcs[0].player.runtime.position(),
        Monster::position,
    );
    battle.summons.emitted.clear();
    let mut states = BTreeSet::new();
    let mut objects = BTreeMap::new();
    let mut last_actions = BTreeMap::new();
    let mut summoned = BTreeMap::new();
    let mut circles = BTreeSet::new();
    let mut moved = BTreeSet::new();
    let mut throw_slots = BTreeSet::new();
    // 完整房间回放还要执行 15 的子对象链，粒子推进本身只消费 PARTICLE。
    let mut room_effects = std::env::var_os("MONSTER_ROOM_REPLAY")
        .map(|_| crate::particle_scene::ParticleScene::default());
    let mut graphics = 0;
    let mut boxes = false;
    let mut displacement = [0; 3];
    let mut elapsed = 0;
    let mut exit = None;
    let mut start=0;
    if let Some((slot, right)) = forced {
        let m = &mut battle.monsters[0];
        start = m.prepare_attack_replay(slot)?;
        m.right = right;
        m.control.target = Some(crate::action::Key::Character([0x111, 11]));
        m.switch(State::Attack(slot), start)?;
    }
    let palace = std::env::var_os("PALACE_PROBES").is_some();
    let bounded = palace || std::env::var_os("UNDERFOOT_PROBES").is_some() || std::env::var_os("BLOODHELL_PROBES").is_some();
    if bounded {player.runtime.damage.clock=||0;}
    player.runtime.damage.random.borrow_mut().seed = probe.map_or(123, |p| p.0);
    player.runtime.hit_enabled = reactions;
    if reactions {
        player.runtime.attributes.set_base("[hp max]", 1_000_000)?;
        player.runtime.assign_hp(1_000_000, true);
    }
    let initial_hp = player.runtime.hp.value;
    player.runtime.attack_enabled = false;
    player.particles = Default::default();
    player.objects = Default::default();
    // 入场时间由 MOB 主体给出。56112 的 Come.ani 第二帧本身就长达 34000 毫秒。
    let entrance = battle
        .monsters
        .first()
        .filter(|m| m.state == State::ComeIn)
        .map_or(0, |m| m.animation.clip.duration_ms());
    // 61109 的 Suicide 主体含 15 秒单帧。长动作按自身总长延长窗口，循环不能无限等待。
    let duration = forced.map_or(0, |_| {
        let a = &battle.monsters[0].animation;
        if a.clip.looping {
            return 0;
        }
        (a.clip.duration_ms().max(0) as f32 * 100. / a.speed_percent.max(1.)).ceil() as i32
    });
    let end = 20000 + entrance + duration.min(120000);
    for now in (start..=start+end).step_by(20) {
        elapsed = now;
        if reactions {
            player.update(now, &Default::default(), Some(&room.collision))?;
            // 依次测试高、中、低生命分支。直接调整生命不冒充 DAMAGE 或人工指定攻击。
            if now > entrance && (now - entrance) % 5000 < 20
                && let Some(&percent) = [100, 65, 40, 15].get(((now - entrance) / 5000) as usize)
                && let Some(m) = battle.monsters.first_mut()
                && m.hp > 0
            {
                m.hp = m.hp.min(((i64::from(m.max_hp()) * percent / 100) as i32).max(1));
            }
        }
        for m in &mut battle.monsters {
            m.state_changed = false;
        }
        let dx = forced.map_or(
            [300, 90, 30, -60, -250][((now - entrance).max(0) / 4000).min(4) as usize],
            |(_, r)| if r { 90 } else { -90 },
        );
        let position = if let Some((_, distance, dy)) = probe {
            let m = &battle.monsters[0];
            let [x, y, _] = m.position();
            let max_x=room.collision.columns() as i32*16-1;
            let max_y=room.collision.rows() as i32*12-1;
            let point=[x + if m.right { distance } else { -distance }, y+dy, 0];
            if bounded {
                [point[0].clamp(0,max_x),point[1].clamp(0,max_y),0]
            } else {point}
        } else {
            // 出生点靠墙时仍把被瞄准的角色留在本房，避免地面预警的目标越界。
            [
                (origin[0] + dx).clamp(0, room.collision.columns() as i32 * 16 - 1),
                origin[1],
                0,
            ]
        };
        for (axis, n) in player.runtime.physics.axes.iter_mut().zip(position) {
            axis.position = n as f32;
        }
        player.runtime.resources.now_ms = now;
        let candidate = super::scasa::character(11, 0, position);
        player
            .objects
            .install_scene([0x111, 11], false, Arc::from([candidate]));
        if exit.is_none() {
            battle
                .update(player, &room.collision, now, &[])
                .with_context(|| format!("更新 {now}ms"))?;
        } else {
            let m = &mut battle.monsters[0];
            let mut party = PartyFrame {
                // 攻击结束后独立推进在场对象，不让 AI 再次选招。
                before: &[],
                after: &[],
                others: &[],
                seat: 0,
                controller: true,
                map_targets: &[],
                monster_hit: None,
                player_object_count: 0,
                projectile_count: 0,
                target_hit: &mut battle.target_hit,
                equipment_hits: &mut battle.equipment_hits,
                hits: &mut battle.hits,
                score: &mut battle.score,
                summons: &mut battle.summons,
                winds: &mut battle.winds,
            };
            m.advance_projectiles(player, &mut party, &room.collision, now)?;
        }
        if let Some(scene) = &mut room_effects {
            battle.resolve_monster_summons(pvf, &room.collision, player, scene, now)?;
            battle.resolve_zealots(pvf, &room.collision, player, now)?;
            battle.create_apc_objects(pvf, &room.collision, player, &[], now)?;
        } else {
            battle.resolve_zealots(pvf, &room.collision, player, now)?;
            battle.resolve_act_summons(pvf, &room.collision, player, now)?;
            battle.advance_revival_actors(now)?;
        }
        for c in battle.monster_circles() {
            circles.insert(c.id);
        }
        for m in battle.monsters.iter().skip(1) {
            summoned.entry(m.identity()).or_insert(m.info.monster_index);
        }
        player
            .particles
            .advance_instances(&mut player.objects, now)?;
        let pos = if let Some(m) = battle.monsters.first_mut() {
            if exit.is_none()
                && let State::Attack(i) = m.state
            {
                let skill = &m.data.skills[i];
                states.insert(skill.index as i32);
                // 靠墙时对象可能在首次推进就被回收。单独记录投掷槽的消费，不能将其算成已经观察到位移。
                for (t, &used) in skill.throws.iter().zip(&m.thrown) {
                    if used { throw_slots.insert(t.object.definition.index); }
                }
                if let Some(f) = m.animation.frame {
                    boxes |= skill.attack_at(m.attack_body(), f).is_some()
                        && !m.animation.clip.frames[f].attack_boxes.is_empty();
                }
            }
            player.particles.advance_monster_particles(
                pvf,
                &mut m.objects,
                &mut m.object_particles,
                now,
            )?;
            graphics = graphics.max(player.particles.particles.len());
            for obj in &m.objects.instances {
                if obj.definition.is_pooled() {
                    last_actions.insert(obj.id, obj.definition.index);
                    continue;
                }
                let start = objects.entry(obj.id).or_insert((
                    obj.definition.index,
                    obj.position(),
                    obj.particle.is_some(),
                ));
                if start.1 != obj.position() {
                    moved.insert(obj.definition.index);
                }
                boxes |= obj.attack.is_some() && !obj.attack_box_slice().is_empty();
            }
            m.position()
        } else {
            let r = &battle.apcs[0].player.runtime;
            states.insert(r.action.state.native_code());
            r.position()
        };
        for k in 0..3 {
            displacement[k] = displacement[k].max((pos[k] - origin[k]).abs());
        }
        if forced.is_some_and(|(i, _)| {
            !matches!(battle.monsters[0].state, State::Custom(_))
                && (battle.monsters[0].state != State::Attack(i)
                    || (battle.monsters[0].state_changed
                        && !battle.monsters[0].eye_laser()
                        && !battle.monsters[0].burrowing()))
        }) {
            exit.get_or_insert(now);
        }
        if exit.is_some()
            && battle.monster_circles().is_empty()
            && battle.monsters[0].objects.instances.is_empty()
        {
            break;
        }
    }
    Ok(
        json!({"exited":exit.is_some(),"states":states,"delta":displacement,"ms":exit.unwrap_or(elapsed),"observed_ms":elapsed,"attack_boxes":boxes,
        "player_hp_loss":initial_hp.saturating_sub(player.runtime.hp.value),
        "objects":objects.into_values().collect::<Vec<_>>(),"last_actions":last_actions.into_values().collect::<Vec<_>>(),"throw_slots":throw_slots,"emitted":battle.summons.emitted,"moving":moved,"graphics":graphics,"summoned":summoned.into_values().collect::<Vec<_>>(),"circles":circles.len()}),
    )
}

/// 复用通知 29 的单行摆放、原图碰撞和对应档位的地下城参数，保留模板原始攻击序号。
pub(super) fn audit_room(
    pvf: &Archive,
    maps: &MapCatalog,
    case: [u16; 6],
    rank: u8,
) -> Result<(Room, MapMonster)> {
    let [dungeon, map_index, row, id, level, kind] = case;
    let entry = &maps.maps[&map_index];
    let script = dnf_pvf::town::dungeon::DungeonScript::load(pvf, dungeon.into())?;
    let mut difficulty = MonsterDifficulty::new(&script, rank)?;
    difficulty.dungeon_index = Some(dungeon);
    let info = MapMonster {
        prefix: 0,
        list_index: row.try_into()?,
        monster_unique_id: 10000,
        monster_index: id,
        monster_level: level.try_into()?,
        monster_type: kind.try_into()?,
        is_box_monster: 0,
        box_index: 0,
    };
    let room = Room {
        shadow_type: Default::default(),
        monster_difficulty: difficulty,
        map_index,
        gates: vec![],
        start_area: None,
        collision: CNRDMap::load(pvf, &entry.path, &entry.map)?,
        start: StartMap {
            position: [0; 2],
            map_random_seed: 0,
            dungeon_flags: 0,
            info: MapInfo::Create(MapCreateInfo {
                map_index,
                monsters: vec![info.clone()],
                items: vec![],
                hell_enabled: 0,
            }),
        },
    };
    Ok((room, info))
}

/// 同一模板复用只读资源。每次指定动作重新建立独立实例，避免上一个动作的物件残留。
pub(super) fn inspect(
    pvf: &Archive,
    maps: &MapCatalog,
    player: &mut PlayerCharacter,
    case: [u16; 6],
) -> Result<Value> {
    let (room, info) = audit_room(pvf, maps, case, 0)?;
    let mut battle = Battle::load(pvf, maps, &room, false, 0)?;
    let mut slots = vec![];
    if let Some(m) = battle.monsters.first() {
        let (data, pos, hostile) = (m.data.clone(), m.position(), m.hostile);
        for (i, s) in data.skills.iter().enumerate() {
            let mut plays = vec![];
            for right in [false, true] {
                battle.monsters =
                    vec![Monster::spawn(data.clone(), info.clone(), pos, hostile, 0)?];
                plays.push(
                    simulate(pvf, &room, &mut battle, player, Some((i, right)), None)
                        .with_context(|| format!("攻击 {} 朝右 {right}", s.index))?,
                );
            }
            slots.push(json!({"slot":s.index,"enabled":s.enabled,"body":s.motion.body,"bindings":s.motion.creations.len(),"plays":plays}));
        }
        battle = Battle::load(pvf, maps, &room, false, 0)?;
    }
    let natural = simulate(pvf, &room, &mut battle, player, None, None)?;
    let mut probes = Vec::new();
    let mut reactions = Vec::new();
    // 旧式 MOB 的发动率和前后外框分别判定。保留第一轮结果，另测不同距离和种子。
    let expanded=std::env::var_os("UNDERFOOT_PROBES").is_some() && !battle.monsters.is_empty();
    // 领主按原槽统计，满血的固定距离只走真实 update，已观察到的槽无需重试。
    let palace = std::env::var_os("PALACE_PROBES").is_some()
        || (std::env::var_os("BLOODHELL_PROBES").is_some() && case[3] == 1043);
    let mut missing: BTreeSet<_> = slots.iter()
        .filter(|s| s["enabled"] == true)
        .filter_map(|s| s["slot"].as_u64()).collect();
    let record = |missing: &mut BTreeSet<u64>, result: &Value| {
        for n in result["states"].as_array().into_iter().flatten().filter_map(Value::as_u64) {
            missing.remove(&n);
        }
    };
    record(&mut missing, &natural);
    if (expanded || (palace && !missing.is_empty()) || natural["states"] == json!([])) && !slots.is_empty() {
        let mut samples=vec![(17,40,0),(79,120,0),(219,10,0),(321,60,0)];
        if expanded {samples.extend([(53,160,45),(149,140,-45)]);}
        if std::env::var_os("CHARNAK_REACTIONS").is_some() {
            for &(seed, distance, dy) in &samples {
                let mut copy = Battle::load(pvf, maps, &room, false, 0)?;
                let mut target = actor(pvf, 11, [0; 3])?;
                let mut play = simulate_room(pvf, &room, &mut copy, &mut target, None,
                    Some((seed, distance, dy)), true)
                    .with_context(|| format!("距离 {distance} 纵向 {dy} 种子 {seed}"))?;
                play["seed"] = json!(seed);
                play["distance"] = json!(distance);
                play["dy"] = json!(dy);
                reactions.push(play);
            }
        }
        if palace {
            samples.extend([(7,210,0),(31,260,0),(181,195,0),(43,90,0),(411,75,0),(8,60,0),(9,70,0)]);
            samples.extend((1..=24).flat_map(|seed| [(seed, 100, 0), (seed, 220, 0)]));
        }
        for (seed, distance, dy) in samples {
            battle = Battle::load(pvf, maps, &room, false, 0)?;
            let mut target = actor(pvf, 11, [0; 3])?;
            let retry = simulate(
                pvf,
                &room,
                &mut battle,
                &mut target,
                None,
                Some((seed, distance,dy)),
            )?;
            probes.push(json!({"seed":seed,"distance":distance,"dy":dy,"states":retry["states"]}));
            record(&mut missing, &retry);
            if !expanded && (if palace { missing.is_empty() } else { retry["states"] != json!([]) }) {
                break;
            }
        }
    }
    Ok(json!({"case":case,"natural":natural,"probes":probes,"reactions":reactions,"slots":slots}))
}

/// 每行独立输出，单个模板失败时仍继续检查后续地图。
#[test]
#[ignore = "由 tests/test_monster_audit.py 传入目录和结果路径"]
fn monster_action_audit() -> Result<()> {
    let dir = std::path::PathBuf::from(std::env::var("MONSTER_AUDIT")?);
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let maps = MapCatalog::load(&pvf)?;
    let mut player = actor(&pvf, 11, [0; 3])?;
    let cases: Vec<[u16; 6]> = serde_json::from_slice(&std::fs::read(dir.join("cases.json"))?)?;
    let mut output = std::fs::File::create(dir.join("combat.jsonl"))?;
    let mut failures = vec![];
    for case in cases {
        let report = inspect(&pvf, &maps, &mut player, case)
            .unwrap_or_else(|e| json!({"case":case,"error":format!("{e:#}")}));
        writeln!(output, "{report}")?;
        if report.get("error").is_some() {
            failures.push(report);
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
    Ok(())
}

/// 真实地图上的两席回放。收包前先篡改一项参数，再用同一身份重放，核对原槽、分组和子对象。
#[test]
fn monster_salvo_peer() -> Result<()> {
    for (map, row, level, slot, expected) in [
        (2001, 2, 25, 0, vec![30022]),
        (2001, 3, 25, 0, vec![30022]),
        (2001, 4, 25, 1, vec![30009]),
        (2009, 2, 25, 3, vec![30026]),
        (5013, 2, 49, 2, vec![48043]),
        (6615, 4, 54, 6, vec![30543;4]),
        (6604, 0, 54, 4, vec![30540]),
        (4037, 0, 37, 12, vec![48012, 48012, 30028, 30028]),
        (3423, 4, 34, 2, vec![30003]),
        (3423, 4, 34, 3, vec![30003; 3]),
        (4420, 6, 45, 0, vec![30100; 3]),
        (4420, 6, 45, 1, vec![30200; 2]),
        (7007, 5, 47, 2, vec![343, 343, 343, 343, 343, 340]),
        (2805, 3, 17, 3, vec![30023, 30024]),
        (7007, 5, 47, 1, vec![340]),
        (5402, 6, 46, 3, vec![48012]),
        (5402, 6, 46, 5, vec![30402; 2]),
        (2005, 3, 25, 2, vec![30068; 4]),
        (
            1418,
            7,
            11,
            1,
            vec![48012; 4].into_iter().chain([30059; 4]).collect(),
        ),
        (4609, 8, 27, 0, vec![30305]),
        (4609, 9, 27, 0, vec![30305]),
        (4609, 8, 27, 1, vec![48029, 30301]),
        (4609, 9, 27, 2, vec![30302; 5]),
        (4609, 8, 27, 3, vec![48012, 30303, 30304]),
        (5605, 0, 43, 0, vec![30058]),
        (9001, 4, 45, 0, vec![30058]),
        (4605, 3, 28, 1, vec![30079; 24]),
        (4605, 3, 28, 2, vec![30077, 30078]),
        (13018, 2, 49, 0, vec![48012, 8546]),
    ] {
        let (pvf, room, mut host, group) = placement_fixture(map, row, level)?;
        let (_, _, mut peer, _) = placement_fixture(map, row, level)?;
        host.install_control(11, Some(group), 0);
        peer.install_control(22, Some(group), 0);
        let [x, y, _] = host.monsters[0].position();
        let dx = if x > room.collision.columns() as i32 * 8 {
            -90
        } else {
            90
        };
        let pos = [x + dx, y, 0];
        let mut local = actor(&pvf, 11, pos)?;
        let mut remote = actor(&pvf, 22, [x + dx * 2, y, 0])?;
        let scene: Arc<[_]> = Arc::from([
            super::scasa::character(11, 0, pos),
            super::scasa::character(22, 1, remote.runtime.position()),
        ]);
        for (id, player, m) in [
            (11, &mut local, &mut host.monsters[0]),
            (22, &mut remote, &mut peer.monsters[0]),
        ] {
            player.runtime.hit_enabled = false;
            player
                .objects
                .install_scene([0x111, id], false, scene.clone());
            m.set_master(Some(11), 0);
            m.control.target = Some(scene[0].key);
            m.right = dx > 0;
            if native_rtti::evil_eye(m.info.monster_index) {
                m.native.eye_cycle = Some(0);
            }
            m.switch(
                State::Attack(m.data.attack_slot(slot).context("missing attack")?),
                0,
            )?;
        }
        let mut seen = vec![];
        let mut angles = vec![];
        let mut launched = false;
        let mut underground = false;
        for now in (0..=6500).step_by(20) {
            local.runtime.resources.now_ms = now;
            remote.runtime.resources.now_ms = now;
            host.update(&mut local, &room.collision, now, &[&remote])?;
            host.resolve_zealots(&pvf, &room.collision, &mut local, now)?;
            peer.update(&mut remote, &room.collision, now, &[&local])?;
            if !launched && host.monsters[0].state_packet().state == 17 {
                let packet = host.monsters[0].state_packet();
                assert!(peer.monsters[0].receive(&room.collision, ObjectMessage::State(packet))?);
                launched = true;
            }
            if map == 5402
                && slot == 3
                && !underground
                && host.monsters[0].state_packet().state == 18
            {
                assert!(launched);
                let packet = host.monsters[0].state_packet();
                assert!(peer.monsters[0].receive(&room.collision, ObjectMessage::State(packet))?);
                assert_eq!(peer.monsters[0].attack_motion.extra, Some(1));
                underground = true;
            }
            for msg in std::mem::take(&mut host.summons.created) {
                if msg.opcode != CREATE_PASSIVE_OBJECT {
                    continue;
                }
                if let Ok(packet) = WarningChild::decode(&msg.body) {
                    assert!(peer.receive_monster_warning_child(11, &packet, now)?);
                    assert!(!peer.receive_monster_warning_child(11, &packet, now)?);
                } else if let Ok(p) = StationaryObjectPacket::<127>::decode_body(&msg.body) {
                    assert!(peer.receive_monster_creation(
                        11,
                        p.owner.unwrap(),
                        p.identity,
                        &msg,
                        now,
                        &remote.objects
                    )?);
                } else if let Ok(p) = StationaryObjectPacket::<24>::decode_body(&msg.body) {
                    assert!(peer.receive_monster_warning(&pvf, 11, &p, &room.collision, now)?);
                } else if let Ok(mut p) = StationaryObjectPacket::<0>::decode_body(&msg.body) {
                    if p.index == 340 && p.owner != Some(peer.monsters[0].identity()) {
                        p.position[1] += 100;
                        assert_eq!(peer.receive_impact(11, &p, now)?, Some(false));
                        p.position[1] -= 100;
                        assert_eq!(peer.receive_impact(11, &p, now)?, Some(true));
                        assert_eq!(peer.receive_impact(11, &p, now)?, None);
                    } else if matches!(p.index, 30304 | 30078 | 30024) {
                        assert!(
                            peer.receive_followup(11, &p, now)?,
                            "child {} at {now}",
                            p.index
                        );
                        assert!(!peer.receive_followup(11, &p, now)?);
                    } else {
                        if p.index==30022 {assert_eq!(peer.receive_get_up(11,&p,now)?,None);}
                        p.parameter += 1;
                        assert!(!peer.receive_laser(11, &p, &room.collision, now)?);
                        p.parameter -= 1;
                        assert!(peer.receive_laser(11, &p, &room.collision, now)?);
                        assert!(!peer.receive_laser(11, &p, &room.collision, now)?);
                    }
                } else {
                    let mut p =
                        PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)?;
                    if p.index == 30058 {
                        // 850B9F 在等级区间之外取右端点。改变参数或翻转朝向都不能占用弹体身份。
                        assert_eq!(p.parameter, 16);
                        p.parameter = 15;
                        assert!(!peer.receive_native_throw(11, &p, &room.collision, now)?);
                        p.parameter = 16;
                        p.motion.right = !p.motion.right;
                        assert!(!peer.receive_native_throw(11, &p, &room.collision, now)?);
                        p.motion.right = !p.motion.right;
                    }
                    if p.index == 30200 {
                        assert_eq!(p.parameter, pos[1]);
                        p.parameter = -1;
                        assert!(!peer.receive_native_throw(11, &p, &room.collision, now)?);
                        p.parameter = pos[1];
                    }
                    angles.push(p.motion.rotation[0]);
                    p.motion.gravity += 1;
                    assert!(!peer.receive_native_throw(11, &p, &room.collision, now)?);
                    p.motion.gravity -= 1;
                    assert!(peer.receive_native_throw(11, &p, &room.collision, now)?);
                    assert!(!peer.receive_native_throw(11, &p, &room.collision, now)?);
                }
                let child = peer.monsters[0]
                    .objects
                    .instances
                    .last()
                    .context("missing remote child")?;
                seen.push(child.definition.index);
                if map == 4609 {
                    let eye = &peer.monsters[0];
                    match child.definition.index {
                        48029 => assert_eq!(eye.native.guide, Some(child.id)),
                        30301 | 30305 | 48012 => assert!(eye.native.fired),
                        _ => {}
                    }
                    if matches!(child.definition.index, 48029 | 30301 | 30304 | 30305) {
                        assert!(!child.locally_controlled());
                    }
                }
                if child.definition.index == 30305 {
                    // 两眼没有倒地动作，震波由攻击槽零发出，命中时读取震波自己的 ATK。
                    let eye = &host.monsters[0];
                    assert!(eye.data.down.is_none());
                    assert!(matches!(eye.state, State::Attack(i) if eye.data.skills[i].index == 0));
                    assert!(eye.animation.frame.is_some_and(|frame| frame >= 5));
                    assert_eq!(child.attack.as_ref().unwrap().hit_wav, "LASER_HIT");
                }
                if child.definition.index == 30077 {
                    // 两名敌人在场，直接重入槽 2 不得将第二个目标作为一次新齐射。
                    let aim = host.monsters[0].native.aim;
                    assert_eq!(aim.unwrap().0, scene[0].key);
                    for m in [&mut host.monsters[0], &mut peer.monsters[0]] {
                        assert_eq!(m.thrown, [true]);
                        m.switch(m.state, now)?;
                        assert_eq!(m.thrown, [true]);
                    }
                    assert_eq!(host.monsters[0].native.aim, aim);
                }
            }
            for msg in host.monsters[0].objects.take_messages() {
                if msg.opcode == SET_PARTICLE {
                    let packet = SetParticlePacket::decode_body(&msg.body)?;
                    assert!(peer.monsters[0].objects.receive_monster_particle(
                        &packet,
                        &room.collision,
                        now
                    )?);
                    assert!(!peer.monsters[0].objects.receive_monster_particle(
                        &packet,
                        &room.collision,
                        now
                    )?);
                }
            }
            if map == 4037 && seen.contains(&30028) {
                break;
            }
            if seen.len() >= expected.len() {
                break;
            }
        }
        if map == 4037 {
            let count = seen.iter().filter(|&&id| id == 48012).count();
            assert!((1..=2).contains(&count));
            assert_eq!(seen, [vec![48012; count], vec![30028; count]].concat());
        } else if expected[0] == 343 {
            assert!(
                seen.starts_with(&expected) && seen[5..].iter().all(|&n| n == 340),
                "{seen:?}"
            );
        } else {
            assert_eq!(seen, expected, "{map}/{row} slot {slot}");
        }
        match expected[0] {
            30077 => {
                let m = &mut host.monsters[0];
                m.switch(State::Waiting, 6501)?;
                assert!(m.native.aim.is_none());
                m.switch(State::Attack(m.data.attack_slot(2).unwrap()), 6502)?;
                assert_eq!(m.thrown, [false]);
            }
            30302 => assert_eq!(angles, [0, -75, 75, -45, 45]),
            30079 => assert_eq!(angles, (0..24).map(|i| i * 15).collect::<Vec<_>>()),
            30303 | 48029 | 48012 if matches!(seen.last(), Some(30301 | 30304)) => {
                let o = peer.monsters[0].objects.instances.last().unwrap();
                assert_eq!(o.laser_segments().count(), 2 * o.level as usize);
            }
            _ => (),
        }
    }
    Ok(())
}

/// 同一模板的两只虫王不共享类别，远处地下追踪和近处现身走不同触发器。
#[test]
fn monster_salvo_burrow() -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(6806, 0, 56)?;
    battle.install_control(11, None, 0);
    let m = &mut battle.monsters[0];
    let [x, y, _] = m.position();
    let mut local = actor(&pvf, 11, [x - 400, y, 0])?;
    let twin = Monster::spawn(m.data.clone(), m.info.clone(), m.position(), true, 0)?;
    let old = twin.display().categories.clone();
    m.switch(State::Attack(m.data.attack_slot(13).unwrap()), 0)?;
    for (now, dx) in [(0, -400), (10, -400), (160, -400), (180, -10)] {
        let p = [x + dx, y, 0];
        local.runtime.physics.axes[0].position = p[0] as f32;
        local.runtime.resources.now_ms = now;
        local.objects.install_scene(
            [0x111, 11],
            false,
            Arc::from([super::scasa::character(11, 0, p)]),
        );
        let m = &mut battle.monsters[0];
        m.control.target = Some(crate::action::Key::Character([0x111, 11]));
        if now == 10 {
            m.switch(State::Attack(m.data.attack_slot(2).unwrap()), now)?;
        }
        battle.update(&mut local, &room.collision, now, &[])?;
        let m = &battle.monsters[0];
        assert_eq!(m.display().categories.contains(&24), now == 0);
        assert_eq!(twin.display().categories, old);
        if now == 160 {
            assert!(m.position()[0] < x, "{:?} {x}", m.position());
        }
        if now == 180 {
            assert!(m.state == State::Attack(m.data.attack_slot(3).unwrap()));
        }
    }
    Ok(())
}

/// 从 PVF 触发范围 HP，检查离场、到期与 8260 销毁，避免把循环跳帧当成重复起手。
#[test]
fn monster_salvo_aura() -> Result<()> {
    for dx in [100, 450] {
        let (pvf, room, mut battle, _) = placement_fixture(7104, 3, 58)?;
        battle.install_control(11, None, 0);
        let m = &mut battle.monsters[0];
        let [x, y, _] = m.position();
        let pos = [x - dx, y, 0];
        let mut local = actor(&pvf, 11, pos)?;
        let before = local.runtime.hp.value;
        local.objects.install_scene(
            [0x111, 11],
            false,
            Arc::from([super::scasa::character(11, 0, pos)]),
        );
        m.control.target = Some(crate::action::Key::Character([0x111, 11]));
        let slot = m.data.attack_slot(2).unwrap();
        m.switch(State::Attack(slot), 0)?;
        let mut count = 0;
        let mut destroyed = false;
        let mut ticks = vec![];
        for now in (0..=6000).step_by(20) {
            local.runtime.resources.now_ms = now;
            let hp = local.runtime.hp.value;
            battle.update(&mut local, &room.collision, now, &[])?;
            let m = &battle.monsters[0];
            if hp != local.runtime.hp.value {
                ticks.push(now);
            }
            destroyed |= m.animation.frame == Some(12)
                && m.objects
                    .instances
                    .iter()
                    .any(|o| o.dead && o.definition.index == 8260);
            count = count.max(m.objects.instances.len());
            if m.state != State::Attack(slot) {
                break;
            }
        }
        assert_eq!(local.runtime.hp.value < before, dx == 100, "{ticks:?}");
        assert_eq!(count, 1);
        assert!(destroyed);
        assert!(
            battle.monsters[0]
                .objects
                .instances
                .iter()
                .all(|o| o.definition.is_pooled())
        );
        if dx == 100 {
            assert_eq!(ticks, [820, 1720, 2620, 3520, 4420]);
            assert_eq!(local.runtime.hp.value, before - 10);
        } else {
            assert!(ticks.is_empty());
        }
    }
    Ok(())
}

/// 以真实攻击帧的成功回调测试角色可抓取与不可抓取分支，含强制位置和抛出。
#[test]
fn monster_salvo_grab() -> Result<()> {
    for (map, row, level, slot, frame, obj) in [
        (9304, 2, 57, 0, 2, 8613),
        (9304, 2, 57, 7, 2, 8617),
        (6803, 3, 56, 4, 0, 8634),
    ] {
        for eligible in [true, false] {
            let (pvf, room, mut battle, _) = placement_fixture(map, row, level)?;
            battle.install_control(11, None, 0);
            let m = &mut battle.monsters[0];
            let [x, y, _] = m.position();
            let pos = [x - 300, y, 0];
            let mut local = actor(&pvf, 11, pos)?;
            local.update(0, &Default::default(), Some(&room.collision))?;
            local.runtime.skill_effects.ungrabbable = !eligible;
            local.objects.install_scene(
                [0x111, 11],
                false,
                Arc::from([super::scasa::character(11, 0, pos)]),
            );
            m.control.target = Some(crate::action::Key::Character([0x111, 11]));
            let slot = m.data.attack_slot(slot).unwrap();
            m.switch(State::Attack(slot), 0)?;
            let (mut hit, mut hold, mut moved, mut released, mut emitted) =
                (false, false, false, false, false);
            for now in (0..=8000).step_by(10) {
                local.runtime.resources.now_ms = now;
                battle.update(&mut local, &room.collision, now, &[])?;
                let m = &mut battle.monsters[0];
                if m.state != State::Attack(slot) {
                    break;
                }
                if !hit && m.animation.frame == Some(frame) {
                    m.actor_event(&local, ai::Event::Attack(false), now)?;
                    hit = true;
                }
                emitted |= m
                    .objects
                    .instances
                    .iter()
                    .any(|o| o.definition.index == obj);
                let control = battle.monster_control([0x111, 11]);
                hold |= control.held;
                moved |= control.position.is_some();
                released |= control.down == Some([4, 1, 1, 0, 200]);
            }
            assert_eq!(
                (hit, hold, moved, released, emitted),
                (true, eligible, eligible, eligible, eligible),
                "{map} {slot} {eligible}"
            );
        }
    }
    Ok(())
}

/// 单体回放没有其他怪物和装置。补入原 CHECKUP 所需的身份，命中类从成功回调进入。
#[test]
fn monster_salvo_conditionals() -> Result<()> {
    use crate::action::{Key, Kind};
    for (map, row, level, slot, condition, expected) in [
        (10073, 3, 63, 1, 0, vec![40002]),
        (10073, 3, 63, 3, 0, vec![40002]),
        (11217, 3, 59, 4, 0, vec![8036]),
        (13013, 1, 50, 8, 0, vec![8508, 8508]),
        (13013, 1, 50, 9, 0, vec![8508, 8508]),
        (13013, 1, 50, 11, 60115, vec![30560, 30560, 30561, 30561]),
        (13031, 5, 50, 0, 8536, vec![8535]),
        (13031, 5, 50, 1, 8536, vec![8537]),
        (13031, 5, 50, 2, 8536, vec![8539]),
        (13031, 5, 50, 3, 8536, vec![8539]),
        (13032, 1, 50, 0, 8517, vec![8548]),
        (13038, 3, 53, 1, 0, vec![8609, 8610, 8611]),
        (6805, 0, 56, 0, 61147, vec![8642]),
    ] {
        let (pvf, room, mut battle, _) = placement_fixture(map, row, level)?;
        battle.install_control(11, None, 0);
        let m = &mut battle.monsters[0];
        let [x, y, _] = m.position();
        let pos = [x - 90, y, 0];
        let mut local = actor(&pvf, 11, pos)?;
        local.runtime.hit_enabled = false;
        let mut target = super::scasa::character(11, 0, pos);
        if condition > 0 {
            let id = [0x211, 10001];
            target.network = Some(id);
            (target.key, target.kind) = if condition > 60000 {
                (Key::Monster(id), Kind::Monster(condition))
            } else {
                (Key::Passive(None, 1), Kind::Passive(condition))
            };
        }
        local
            .objects
            .install_scene([0x111, 11], false, Arc::from([target]));
        m.control.target = Some(target.key);
        let n = m.data.attack_slot(slot).unwrap();
        m.switch(State::Attack(n), 0)?;
        if matches!(condition, 0 | 61147) {
            m.act_movement.as_mut().unwrap().hit = Some(target.key);
            m.action_trigger(crate::action::Event::AttackSuccess, 0);
        }
        let mut shots = BTreeMap::new();
        for now in (0..=8000).step_by(20) {
            local.runtime.resources.now_ms = now;
            battle.update(&mut local, &room.collision, now, &[])?;
            let m = &battle.monsters[0];
            for o in &m.objects.instances {
                if !o.definition.is_pooled() {
                    shots.insert(o.id, o.definition.index);
                }
            }
            if m.state != State::Attack(n) || shots.len() >= expected.len() {
                break;
            }
        }
        assert_eq!(
            shots.into_values().collect::<Vec<_>>(),
            expected,
            "{map} {slot}"
        );
    }
    Ok(())
}

/// 4BACF0 读条由原帧启动，换动作立即撤下。
#[test]
fn monster_salvo_casting() -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(13018, 2, 49)?;
    battle.install_control(11, None, 0);
    let m = &mut battle.monsters[0];
    let mut local = actor(&pvf, 11, m.position())?;
    local.runtime.hit_enabled = false;
    m.switch(State::Attack(m.data.attack_slot(2).unwrap()), 0)?;
    let mut widths = vec![];
    for now in (0..=2000).step_by(20) {
        local.runtime.resources.now_ms = now;
        battle.update(&mut local, &room.collision, now, &[])?;
        let m = &mut battle.monsters[0];
        if let Some(width) = m.casting_gauge_width() {
            widths.push(width);
            if width >= 25 {
                m.switch(State::Waiting, now)?;
                assert!(m.casting_gauge_width().is_none());
                break;
            }
        }
    }
    assert_eq!(widths.first(), Some(&0));
    assert_eq!(widths.last(), Some(&25));
    Ok(())
}

/// 不注入成功事件。以真实攻击框相交建立拘束，经过角色公共状态九、姿态切换和释放请求。
#[test]
fn monster_salvo_grab_contact() -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(9304, 2, 57)?;
    battle.install_control(11, None, 0);
    let m = &mut battle.monsters[0];
    let [x, y, _] = m.position();
    let mut local =
        PlayerCharacter::load_job(&pvf, 0, [(x - 120) as f32, y as f32, 0.], 0, 0, 60, 0)?;
    local.runtime.network_identity = Some([0x111, 11]);
    local.runtime.damage.clock = || 0;
    local.update(0, &Default::default(), Some(&room.collision))?;
    let before = local.runtime.hp.value;
    m.control.target = Some(crate::action::Key::Character([0x111, 11]));
    let slot = m.data.attack_slot(0).unwrap();
    m.right = false;
    m.switch(State::Attack(slot), 0)?;
    let mut held = false;
    let mut posed = false;
    let mut thrown = false;
    for now in (0..=4000).step_by(10) {
        let r = &mut local.runtime;
        r.resources.now_ms = now;
        local.objects.install_scene(
            [0x111, 11],
            false,
            Arc::from([super::scasa::character(11, 0, r.position())]),
        );
        battle.update(&mut local, &room.collision, now, &[])?;
        let control = battle.monster_control([0x111, 11]);
        if local
            .runtime
            .update_object_hold(control.held, false, control.down)
        {
            local.apply_state_notification(None)?;
        }
        if control.held && control.overturn {
            crate::character::grab::Grab::overturn(&mut local.runtime)?;
            posed |= local
                .runtime
                .resources
                .motions
                .current_path()
                .is_some_and(|p| p.to_lowercase().contains("overturn"));
        }
        local
            .runtime
            .apply_forced_position(control.position, &room.collision, &[])?;
        held |= control.held && local.runtime.action.state == CharacterState::Down;
        thrown |= control.down.is_some();
        if battle.monsters[0].state != State::Attack(slot) {
            break;
        }
    }
    assert!(
        held && posed && thrown && local.runtime.hp.value < before,
        "{held} {posed} {thrown} {before} -> {}",
        local.runtime.hp.value
    );
    Ok(())
}

/// Grap 的末尾 DAMAGE 未被任何触发器引用。命中后必须先牵引再切到 Upper。
#[test]
fn monster_salvo_grab_upper() -> Result<()> {
    let (pvf, room, mut battle, group) = placement_fixture(10073, 3, 63)?;
    let (_, _, mut peer, _) = placement_fixture(10073, 3, 63)?;
    battle.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let [x, y, _] = battle.monsters[0].position();
    let pos = [x - 250, y, 0];
    let mut local = actor(&pvf, 11, pos)?;
    let mut remote = actor(&pvf, 22, pos)?;
    let candidate = super::scasa::character(11, 0, pos);
    for (owner, actor, m) in [
        (11, &mut local, &mut battle.monsters[0]),
        (22, &mut remote, &mut peer.monsters[0]),
    ] {
        actor.runtime.hit_enabled = false;
        actor
            .objects
            .install_scene([0x111, owner], false, Arc::from([candidate]));
        m.set_master(Some(11), 0);
        m.control.target = Some(candidate.key);
        m.switch(State::Attack(m.data.attack_slot(0).unwrap()), 0)?;
    }
    let m = &mut battle.monsters[0];
    m.actor_event(&local, ai::Event::Attack(false), 0)?;
    let mut pulled = false;
    let mut received = false;
    for now in (0..=2000).step_by(10) {
        local.runtime.resources.now_ms = now;
        remote.runtime.resources.now_ms = now;
        battle.update(&mut local, &room.collision, now, &[&remote])?;
        for msg in std::mem::take(&mut battle.summons.created) {
            if msg.opcode == DO_BEHAVIOR {
                let p = BehaviorPacket::decode_body(&msg.body)?;
                assert!(peer.receive_wind(11, &p, &remote, now));
                assert!(!peer.receive_wind(11, &p, &remote, now));
                received = true;
            }
        }
        peer.update(&mut remote, &room.collision, now, &[&local])?;
        let control = battle.monster_control([0x111, 11]);
        if control.held && control.position.is_some() {
            pulled = true;
            assert!(peer.monster_control([0x111, 11]).held);
        }
        let m = &battle.monsters[0];
        if m.state == State::Attack(m.data.attack_slot(1).unwrap()) {
            assert!(pulled && received && !control.held);
            return Ok(());
        }
    }
    anyhow::bail!("Grap 未切到 Upper")
}

/// 7102 的军团长由同一行为创建两个阵，远端只按 15、16 和 17 登记及撤销。
#[test]
fn monster_salvo_summon_circle() -> Result<()> {
    let (pvf, room, mut host, group) = placement_fixture(7102, 6, 58)?;
    let (_, _, mut peer, _) = placement_fixture(7102, 6, 58)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let map = &room.collision;
    let pos = host.monsters[0].position();
    let mut local = actor(&pvf, 11, pos)?;
    let other = actor(&pvf, 22, pos)?;
    for m in [&mut host.monsters[0], &mut peer.monsters[0]] {
        assert_eq!(m.info.monster_index, 56000);
        m.set_master(Some(11), 0);
        m.switch(State::Attack(m.data.attack_slot(3).unwrap()), 0)?;
    }
    let mut count = [0; 3];
    for now in (0..=5000).step_by(20) {
        if count[0] == 0 {
            host.update(&mut local, map, now, &[&other])?;
        }
        host.resolve_act_summons(&pvf, map, &mut local, now)?;
        for msg in std::mem::take(&mut host.summons.created) {
            match msg.opcode {
                CREATE_PASSIVE_OBJECT => {
                    let (p, data) = SummonCircleData::decode(&msg.body)?;
                    assert_eq!((data.index, data.level), (61003, 58));
                    assert_eq!((i32::from(p.position[0]) - pos[0]).abs(), 100);
                    let mut moved = p.clone();
                    moved.position[1] += 1;
                    assert!(!peer.receive_monster_circle(&pvf, 11, &moved, data, now)?);
                    assert!(!peer.receive_monster_circle(&pvf, 22, &p, data, now)?);
                    assert!(peer.receive_monster_circle(&pvf, 11, &p, data, now)?);
                    assert!(!peer.receive_monster_circle(&pvf, 11, &p, data, now)?);
                    count[0] += 1;
                }
                SUMMON_MONSTER => {
                    assert_eq!(count[0], 2);
                    assert!(
                        host.monster_circles()
                            .iter()
                            .all(|c| c.layers[1].1.frame.unwrap() >= 9)
                    );
                    let packet = SummonPacket::decode_body(&msg.body)?;
                    assert!(peer.receive_summon(&pvf, map, &local, packet.clone(), now)?);
                    assert!(!peer.receive_summon(&pvf, map, &local, packet, now)?);
                    count[1] += 1;
                }
                DESTROY_OBJECT => {
                    assert_eq!(count[1], 2);
                    let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
                    assert!(!peer.remove_monster_circle(22, id));
                    assert!(peer.remove_monster_circle(11, id));
                    count[2] += 1;
                }
                _ => {}
            }
        }
    }
    assert_eq!(count, [2, 2, 2]);
    for b in [&host, &peer] {
        assert_eq!(b.monsters.len(), 3);
        assert!(b.monster_circles().is_empty());
        assert!(
            b.monsters[1..]
                .iter()
                .all(|m| m.info.monster_index == 61003
                    && m.source() == Some(b.monsters[0].identity()))
        );
    }
    Ok(())
}

/// 主体没有攻击框的冰霜克拉赫。只在武器有效帧命中，翻向后同一攻击框应随角色镜像。
#[test]
fn monster_salvo_weapon_contact() -> Result<()> {
    for right in [false, true] {
        let (pvf, room, mut battle, _) = placement_fixture(1418, 7, 11)?;
        battle.install_control(11, None, 0);
        let m = &mut battle.monsters[0];
        let [x, y, _] = m.position();
        let pos = [x + if right { 65 } else { -65 }, y, 0];
        let mut local = actor(&pvf, 11, pos)?;
        local.update(0, &Default::default(), Some(&room.collision))?;
        let hp = local.runtime.hp.value;
        let slot = m.data.attack_slot(0).unwrap();
        let skill = &m.data.skills[slot];
        let base =
            AnimationClip::from_animation(&Animation::parse(&pvf.read(&skill.motion.body)?)?)?;
        assert!(base.frames.iter().all(|f| f.attack_boxes.is_empty()));
        assert!(!skill.motion.clip.frames[4].attack_boxes.is_empty());
        assert!(m.data.attack_kinds[0].ranges[0][0] >= 128);
        m.right = right;
        m.switch(State::Attack(slot), 0)?;
        for now in (0..=3000).step_by(10) {
            local.runtime.resources.now_ms = now;
            battle.update(&mut local, &room.collision, now, &[])?;
            if local.runtime.hp.value < hp {
                assert_eq!(battle.monsters[0].animation.frame, Some(4));
                break;
            }
        }
        assert!(local.runtime.hp.value < hp, "weapon contact right={right}");
    }
    Ok(())
}

/// 封印石的间隔按严格大于比较。接收席不能替换精灵编号，同队在场数量达到十时停止出招。
#[test]
fn monster_salvo_seal() -> Result<()> {
    let (pvf, room, mut host, group) = placement_fixture(7007, 8, 47)?;
    let (_, _, mut peer, _) = placement_fixture(7007, 8, 47)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let mut local = actor(&pvf, 11, [100, 100, 0])?;
    let mut remote = actor(&pvf, 22, [120, 100, 0])?;
    local.runtime.hit_enabled = false;
    remote.runtime.hit_enabled = false;
    for m in [&mut host.monsters[0], &mut peer.monsters[0]] {
        m.set_master(Some(11), 0);
    }
    for now in (0..=40000).step_by(20) {
        local.runtime.resources.now_ms = now;
        host.update(&mut local, &room.collision, now, &[&remote])?;
        host.resolve_act_summons(&pvf, &room.collision, &mut local, now)?;
        if now == 3020 {
            assert_eq!(host.monsters.len(), 1);
        }
        if now == 3040 {
            assert_eq!(host.monsters.len(), 2);
        }
        for msg in std::mem::take(&mut host.summons.created) {
            if msg.opcode != SUMMON_MONSTER {
                continue;
            }
            let packet = SummonPacket::decode_body(&msg.body)?;
            let mut bad = packet.clone();
            bad.monsters[0].index = 604;
            assert!(!peer.receive_summon(&pvf, &room.collision, &local, bad, now)?);
            assert!(peer.receive_summon(&pvf, &room.collision, &local, packet, now)?);
        }
    }
    for b in [&host, &peer] {
        assert_eq!(b.monsters.len(), 11);
    }
    Ok(())
}

/// 原槽单独附加的能力必须跨过攻击收招。持续时间为零与一万毫秒分别验证两端时钟。
#[test]
fn monster_salvo_attributes() -> Result<()> {
    for (map, row, level, slot, changes) in [
        // 5B0A9E 先舍入 -30 × 0.01f32，再交给 46F2F0 与 1 相加，得到 0.70000005。
        (
            9210,
            2,
            47,
            3,
            [(0, 120), (11, 120), (3, 70)],
        ),
        (13005, 0, 48, 4, [(5, 300), (12, 150), (32, 300)]),
    ] {
        let (pvf, room, mut battle, _) = placement_fixture(map, row, level)?;
        battle.install_control(11, None, 0);
        let mut local = actor(&pvf, 11, [100, 100, 0])?;
        let m = &mut battle.monsters[0];
        let i = m
            .data
            .attack_slot(slot)
            .context("missing attribute skill")?;
        m.switch(State::Attack(i), 0)?;
        let mut start = None;
        for now in (0..=5000).step_by(20) {
            battle.update(&mut local, &room.collision, now, &[])?;
            let m = &battle.monsters[0];
            if m.act_attributes.is_some() {
                start.get_or_insert(now);
            }
            if m.state != State::Attack(i) {
                break;
            }
        }
        let start = start.context("ACT modifiers not applied")?;
        let m = &mut battle.monsters[0];
        assert_ne!(m.state, State::Attack(i));
        m.advance_equipment(start + 9999, true)?;
        for (kind, value) in changes {
            assert_eq!(m.equipment_value(kind, 100), value, "{map} kind {kind}");
        }
        m.advance_equipment(start + 10000, true)?;
        for (kind, value) in changes {
            assert_eq!(
                m.equipment_value(kind, 100),
                if map == 9210 { 100 } else { value }
            );
        }
    }
    Ok(())
}

/// 无主体的命令只派发一次。使用同房真实的蛇模板，保留控制者、命令时长与指定目标。
#[test]
fn monster_salvo_order() -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(16017, 2, 49)?;
    let maps = MapCatalog::load(&pvf)?;
    let mut info = battle.monsters[0].info.clone();
    info.monster_index = 61330;
    info.monster_unique_id += 1;
    let data = Arc::new(Template::load(
        &pvf,
        &Doc::paths(&pvf)?,
        &info,
        &maps.monster_tables,
        &maps.monster_resources,
        Origin::Map(room.monster_difficulty, room.start.map_random_seed),
    )?);
    let pos = battle.monsters[0].position();
    battle
        .monsters
        .push(Monster::spawn(data, info, pos, true, 0)?);
    battle.install_control(11, None, 0);
    let mut player = actor(&pvf, 11, pos)?;
    for (index, command, start, duration) in [(2, 2, 0, 3000), (4, 1, 4000, 5000)] {
        let m = &mut battle.monsters[0];
        m.control.target = Some(crate::action::Key::Character([0x111, 11]));
        m.switch(State::Attack(m.data.attack_slot(index).unwrap()), start)?;
        assert!(m.command_pending());
        player.runtime.resources.now_ms = start;
        battle.update(&mut player, &room.collision, start, &[])?;
        let target = &mut battle.monsters[1];
        assert_eq!(target.order.as_ref().map(|o| o.command), Some(command));
        assert_eq!(
            target.command_focus(start + duration - 1),
            Some([0x111, 11])
        );
        assert_eq!(target.command_focus(start + duration), None);
    }
    Ok(())
}

/// 81FD00 的 19 状态只在精神攻击内接收。中断、错误终止符和手镯免疫都不能安装异常。
#[test]
fn monster_salvo_mind() -> Result<()> {
    use crate::character::active_status::ActiveStatus;
    let (pvf, _, mut battle, _) = placement_fixture(4037, 0, 37)?;
    let m = &mut battle.monsters[0];
    let mut player = actor(&pvf, 11, m.position())?;
    let slot = m.data.attack_slot(16).unwrap();
    let args = vec![0x111, 11, 15, 0xffff];
    assert!(!m.receive_lotus_mind(args.clone()));
    m.switch(State::Attack(slot), 5000)?;
    assert!(!m.receive_lotus_mind(args.clone()));
    m.switch(State::Attack(slot), 5001)?;
    assert_eq!(
        m.attached.iter().map(|(a, _)| a.layer).collect::<Vec<_>>(),
        [-500, -400, -300, -200, -100, -100, 400]
    );
    assert!(!m.receive_lotus_mind(vec![0x111, 11, 15]));
    assert!(!m.receive_lotus_mind(vec![0x111, 11, 1, 0xffff]));
    assert!(m.receive_lotus_mind(args.clone()));
    assert!(!m.receive_lotus_mind(args.clone()));
    player.runtime.resources.worn_ids[17] = 22053;
    m.apply_lotus_mind(&mut player, true)?;
    assert!(!player.runtime.has_active_status(ActiveStatus::Confuse));
    player.runtime.resources.worn_ids[17] = 0;
    m.switch(State::Waiting, 5020)?;
    m.switch(State::Attack(slot), 10021)?;
    assert!(m.receive_lotus_mind(args));
    m.apply_lotus_mind(&mut player, true)?;
    assert!(player.runtime.has_active_status(ActiveStatus::Confuse));
    m.switch(State::Waiting, 10040)?;
    m.switch(State::Attack(slot), 15041)?;
    assert!(m.receive_lotus_mind(vec![0x111, 11, 3, 0xffff]));
    m.apply_lotus_mind(&mut player, true)?;
    assert!(!player.runtime.has_active_status(ActiveStatus::Stun));
    Ok(())
}

/// 5F0E80、60D690。命中只能启动报警，零贯穿不应抢在附层或主体之前销毁。
#[test]
fn monster_salvo_pressure() -> Result<()> {
    for (map, row, level, slot, mine, child) in [
        (7007, 5, 47, 2, 340, 40002),
        (7007, 5, 47, 1, 340, 40002),
        (2805, 3, 17, 4, 30043, 30044),
    ] {
        let (pvf, room, mut battle, _) = placement_fixture(map, row, level)?;
        battle.install_control(11, None, 0);
        let m = &mut battle.monsters[0];
        let mut player = actor(&pvf, 11, m.position())?;
        player.runtime.hit_enabled = false;
        m.switch(State::Attack(m.data.attack_slot(slot).unwrap()), 0)?;
        let mut pressed = None;
        let mut fired = false;
        for now in (0..=5000).step_by(20) {
            player.runtime.resources.now_ms = now;
            battle.update(&mut player, &room.collision, now, &[])?;
            let world = &mut battle.monsters[0].objects;
            if let Some(o) = world
                .instances
                .iter_mut()
                .find(|o| o.definition.index == mine && !o.dead)
                && pressed.is_none()
            {
                o.hit(now)?;
                o.resolve_piercing(0, || 0)?;
                assert!(!o.dead && !o.attack_enabled);
                assert!(o.followup(true).is_none());
                pressed = Some(now);
            }
            if let Some(o) = world.instances.iter().find(|o| o.definition.index == child) {
                assert!(now > pressed.unwrap());
                assert_eq!(o.level, if mine == 340 { 100 } else { 0 });
                fired = true;
                break;
            }
        }
        assert!(fired, "MOB mine {mine}");
    }
    Ok(())
}

/// 852600 的近距离落雷不借用槽 1 或槽 2。校验友方、远处、抽取边界和一次性 05。
#[test]
fn monster_salvo_kinol() -> Result<()> {
    let (pvf, room, mut battle, group) = placement_fixture(618, 2, 8)?;
    let (_, _, mut peer, _) = placement_fixture(618, 2, 8)?;
    battle.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    for m in [&mut battle.monsters[0], &mut peer.monsters[0]] {
        m.set_master(Some(11), 0);
        m.switch(State::Waiting, 0)?;
    }
    let m = &mut battle.monsters[0];
    let [x, y, _] = m.position();
    let mut player = actor(&pvf, 11, [x, y, 0])?;
    let other = actor(&pvf, 22, [x, y, 0])?;
    let target = |dx, team| events::AttackTarget {
        team,
        position: [x + dx, y, 0],
        size: [0; 2],
        flags: 0x111,
    };
    let enemy = m.team() ^ 1;
    let targets = [
        target(0, m.team()),
        target(301, enemy),
        target(0, enemy),
        target(0, enemy),
    ];
    let mut rolls = [49, 50, 0, 49].into_iter();
    let mut party = PartyFrame {
        before: &[],
        after: &[],
        others: &[&other],
        seat: 0,
        controller: true,
        map_targets: &[],
        monster_hit: None,
        player_object_count: 0,
        projectile_count: 0,
        target_hit: &mut battle.target_hit,
        equipment_hits: &mut battle.equipment_hits,
        hits: &mut battle.hits,
        score: &mut battle.score,
        summons: &mut battle.summons,
        winds: &mut battle.winds,
    };
    m.kinol_targets(&targets, &mut party, || rolls.next().unwrap())?;
    assert_eq!(m.native.markers, [[x - 25, y + 24]]);
    assert_eq!(m.native.sounds, ["BEFORE_THUNDER"]);
    assert!(m.state == State::Waiting);
    battle.resolve_zealots(&pvf, &room.collision, &mut player, 0)?;
    let messages = &battle.summons.created;
    assert_eq!(messages.len(), 2);
    let state = ObjectMessage::decode(&messages[0], [0; 2], [0x111, 11], |_| None)?.unwrap();
    let mut marker = StationaryObjectPacket::<24>::decode_body(&messages[1].body)?;
    assert!(!peer.receive_monster_warning(&pvf, 11, &marker, &room.collision, 0)?);
    assert!(peer.monsters[0].receive(&room.collision, state)?);
    assert!(peer.monsters[0].state == State::Waiting);
    assert!(peer.receive_monster_warning(&pvf, 11, &marker, &room.collision, 0)?);
    marker.identity[1] += 1;
    assert!(!peer.receive_monster_warning(&pvf, 11, &marker, &room.collision, 0)?);
    Ok(())
}

/// 81FA76 先检查已有海星数。分别验证两个独立机会、三只时不抽取、空中出生和两端参数。
#[test]
fn monster_salvo_starfish() -> Result<()> {
    let (pvf, room, mut host, group) = placement_fixture(4037, 0, 37)?;
    let (_, _, mut peer, _) = placement_fixture(4037, 0, 37)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let mut local = actor(&pvf, 11, [300, 200, 0])?;
    for m in [&mut host.monsters[0], &mut peer.monsters[0]] {
        m.set_master(Some(11), 0);
        m.switch(State::Attack(m.data.attack_slot(14).unwrap()), 0)?;
    }
    let m = &mut host.monsters[0];
    assert!(!m.draw_starfish([300, 200, 0], 3, |_| panic!()));
    assert!(m.draw_starfish([300, 200, 0], 2, |n| if n == 3 { 2 } else { 0 }));
    host.resolve_zealots(&pvf, &room.collision, &mut local, 0)?;
    for msg in std::mem::take(&mut host.summons.created) {
        if msg.opcode != SUMMON_MONSTER {
            continue;
        }
        let packet = SummonPacket::decode_body(&msg.body)?;
        let mut bad = packet.clone();
        bad.monsters[0].index = 251;
        assert!(!peer.receive_summon(&pvf, &room.collision, &local, bad, 0)?);
        assert!(peer.receive_summon(&pvf, &room.collision, &local, packet.clone(), 0)?);
        assert!(!peer.receive_summon(&pvf, &room.collision, &local, packet, 0)?);
    }
    for battle in [&mut host, &mut peer] {
        assert_eq!(battle.monsters.len(), 3);
        let owner = battle.monsters[0].identity();
        for child in &mut battle.monsters[1..] {
            assert_eq!(child.source(), Some(owner));
            assert_eq!(child.info.monster_index, 253);
            assert_eq!(child.info.monster_level, 36);
            assert_eq!(child.position(), [280, 190, 500]);
            for _ in 0..100 {
                if !child.advance_launch(&room.collision, 20)? {
                    break;
                }
            }
            assert_eq!(child.position()[2], 0);
        }
    }
    Ok(())
}

/// 30401 记录进入范围时的 MP，恢复不发射，低于初值才由控制席在目标坐标创建 30391。
#[test]
fn monster_salvo_mirror() -> Result<()> {
    let (pvf, room, mut host, group) = placement_fixture(5402, 6, 46)?;
    let (_, _, mut peer, _) = placement_fixture(5402, 6, 46)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let [x, y, _] = host.monsters[0].position();
    let pos = [x + 60, y, 0];
    let mut local = actor(&pvf, 11, pos)?;
    let mut remote = actor(&pvf, 22, pos)?;
    local.runtime.hit_enabled = false;
    remote.runtime.hit_enabled = false;
    for m in [&mut host.monsters[0], &mut peer.monsters[0]] {
        m.set_master(Some(11), 0);
        m.right = true;
        m.switch(State::Attack(m.data.attack_slot(4).unwrap()), 0)?;
    }
    let mut start = None;
    let mut got = false;
    for now in (0..=6000).step_by(20) {
        let elapsed = now - start.unwrap_or(now);
        local.runtime.resources.now_ms = now;
        remote.runtime.resources.now_ms = now;
        // 正式库存从两名玩家的实际 MP 取样。两席基准同为 100，只让第一席消耗。
        local.usage.mp.value = if elapsed >= 100 {80} else if elapsed >= 60 {120} else {100};
        remote.usage.mp.value = 100;
        host.update(&mut local, &room.collision, now, &[&remote])?;
        peer.update(&mut remote, &room.collision, now, &[&local])?;
        for msg in std::mem::take(&mut host.summons.created) {
            if msg.opcode != CREATE_PASSIVE_OBJECT {
                continue;
            }
            let p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
            if p.index == 30401 {
                assert!(peer.receive_laser(11, &p, &room.collision, now)?);
                start = Some(now);
            } else if p.index == 30391 {
                assert!(!got);
                assert_eq!(elapsed, 100);
                assert_eq!(p.position.map(i32::from), pos);
                assert_eq!(p.parameter, 20);
                let mut bad = p.clone();
                bad.parameter = 101;
                assert!(!peer.receive_followup(11, &bad, now)?);
                assert!(peer.receive_followup(11, &p, now)?);
                assert!(!peer.receive_followup(11, &p, now)?);
                for b in [&host, &peer] {
                    let spark = b.monsters[0]
                        .objects
                        .instances
                        .iter()
                        .find(|o| o.definition.index == 30391)
                        .unwrap();
                    assert_eq!(spark.attack.as_ref().unwrap().damage, 80.);
                }
                got = true;
            }
        }
        if elapsed >= 5000 {
            assert!(
                host.monsters[0]
                    .objects
                    .instances
                    .iter()
                    .all(|o| o.dead || !matches!(o.definition.index, 30401 | 30391))
            );
            break;
        }
    }
    assert!(got);
    Ok(())
}

/// 30028 必须由实际碰撞进入状态九，收紧循环结束或来源移除后解除角色拘束。
#[test]
fn monster_salvo_lotus_grab() -> Result<()> {
    for (escape, interrupt) in [(false, false), (true, false), (false, true)] {
        lotus_grab_case(escape, interrupt)?;
    }
    Ok(())
}

/// 连续输入按三次一包换算，角色离开拘束后关掉对象挣脱入口。
fn lotus_grab_case(escape: bool, interrupt: bool) -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(4037, 0, 37)?;
    battle.install_control(11, None, 0);
    let m = &mut battle.monsters[0];
    let [x, y, _] = m.position();
    let mut local =
        PlayerCharacter::load_job(&pvf, 0, [(x - 120) as f32, y as f32, 0.], 0, 0, 60, 0)?;
    let target = [0x111, 11];
    local.runtime.network_identity = Some(target);
    local.runtime.damage.clock = || 0;
    local.update(0, &Default::default(), Some(&room.collision))?;
    let hp = local.runtime.hp.value;
    m.control.target = Some(crate::action::Key::Character(target));
    m.switch(State::Attack(m.data.attack_slot(12).unwrap()), 0)?;
    let mut grabbed = false;
    let mut suspended = false;
    let mut tightened = 0;
    let mut trace = Vec::new();
    for now in (0..=10000).step_by(10) {
        local.runtime.resources.now_ms = now;
        local.objects.install_scene(
            target,
            false,
            Arc::from([super::scasa::character(11, 0, local.runtime.position())]),
        );
        let before = local.runtime.hp.value;
        battle.update(&mut local, &room.collision, now, &[])?;
        battle.resolve_zealots(&pvf, &room.collision, &mut local, now)?;
        let hold = battle.lotus_hold(target);
        if before > local.runtime.hp.value && grabbed {
            tightened += 1;
        }
        if local
            .runtime
            .update_body_hold(hold, &room.collision, hold.is_some(), false, None)
        {
            local.apply_state_notification(None)?;
        }
        if let Some(o) = battle.monsters[0]
            .objects
            .instances
            .iter()
            .find(|o| o.definition.index == 30028)
        {
            if now % 200 == 0 {
                trace.push((
                    now,
                    o.position()[2],
                    o.animation.as_ref().and_then(|a| a.frame),
                    local.runtime.hp.value,
                ));
            }
            if hold.is_some() {
                assert!(local.runtime.action.state == CharacterState::Down);
                if escape && !grabbed {
                    for _ in 0..2 {
                        local.runtime.input_shake();
                    }
                    assert!(local.runtime.resources.statuses.outgoing_shakes.is_empty());
                    local.runtime.input_shake();
                    assert_eq!(local.runtime.resources.statuses.outgoing_shakes.len(), 1);
                }
                if escape {
                    local.runtime.input_shake();
                }
                grabbed = true;
                if o.position()[2] == 150 {
                    suspended |= local.runtime.position()[2] == 150 - local.runtime.height / 2
                        && o.attached.iter().any(|a| a.layer == -100);
                }
            }
        }
        if interrupt && suspended && hold.is_some() {
            let mut rescuer = actor(&pvf, 22, [x - 80, y, 0])?;
            rescuer.runtime.attack_enabled = true;
            let attack = &mut rescuer.runtime.resources.motions.attack;
            attack.attack_enemy = true;
            attack.weapon_damage_apply = true;
            let o = battle.monsters[0]
                .objects
                .instances
                .iter_mut()
                .find(|o| o.leg_target() == Some(target))
                .unwrap();
            o.hit_grabbing_leg(false, now)?;
            assert_eq!(o.leg_target(), Some(target));
            assert!(!o.damage_boxes().is_empty());
            let packet = hit::contact_packet(
                &mut rescuer,
                [0x111, 22],
                o.peer_id.unwrap(),
                crate::collision::CollisionBox {
                    origin: o.position().map(|v| v as f32),
                    size: [1.; 3],
                },
                false,
            );
            assert_eq!(battle.receive_leg_hit(&mut rescuer, &packet)?, Some(true));
            assert!(battle.lotus_hold(target).is_none());
            assert!(
                !battle
                    .receive_leg_hit(&mut rescuer, &packet)?
                    .unwrap_or(false)
            );
        }
        if grabbed && hold.is_none() {
            assert!(suspended, "{trace:?}");
            assert_eq!(
                tightened,
                if interrupt {
                    0
                } else if escape {
                    1
                } else {
                    4
                },
                "{trace:?}"
            );
            assert!(!local.runtime.resources.statuses.accepts_shake());
            // GrabTry.atk 只有反应和 STUCK 字段，提前打断时没有任何一次 Grab.atk 收紧。
            if interrupt {
                assert_eq!(local.runtime.hp.value, hp);
            } else {
                assert!(local.runtime.hp.value < hp);
            }
            assert!(local.runtime.action.state != CharacterState::Down);
            return Ok(());
        }
    }
    anyhow::bail!("grab={grabbed}, lift={suspended}, ticks={tightened}: {trace:?}")
}

/// 56408 的两组指令分别要求真正的 61422 切入爆炸和冲刺，不以发送消息本身代替接收验证。
#[test]
fn monster_salvo_spirit_orders() -> Result<()> {
    for (index, expected) in [(1, 0), (3, 2)] {
        let (pvf, room, mut battle, _) = placement_fixture(7106, 0, 58)?;
        let (_, _, mut portal, _) = placement_fixture(7106, 1, 58)?;
        let mut gate = portal.monsters.remove(0);
        assert_eq!(gate.info.monster_index, 61004);
        gate.info.monster_unique_id += 1;
        let [x, y, _] = battle.monsters[0].position();
        gate.hp = gate.max_hp() / 2;
        let before = gate.hp;
        battle.monsters.push(gate);
        battle.install_control(11, None, 0);
        let mut local = actor(&pvf, 11, [x - 250, y, 0])?;
        local.runtime.hit_enabled = false;
        for m in &mut battle.monsters {
            m.set_master(Some(11), 0);
            m.control.target = Some(crate::action::Key::Character([0x111, 11]));
        }
        let gate = &mut battle.monsters[1];
        gate.switch(State::Attack(gate.data.attack_slot(2).unwrap()), 0)?;
        battle.update(&mut local, &room.collision, 0, &[])?;
        battle.resolve_act_summons(&pvf, &room.collision, &mut local, 0)?;
        assert!(battle.monsters.len() > 2);
        // 只保留一只实际召出的 61422，固定边界内的起点以分别观察牵引与恢复。
        battle.monsters.truncate(3);
        let receiver = &mut battle.monsters[2];
        assert!(receiver.summon.is_some() && receiver.info.monster_index == 61422);
        receiver.position = [(x - 180) as f32, y as f32, 0.];
        receiver.set_master(Some(11), 0);
        let m = &mut battle.monsters[0];
        m.switch(State::Attack(m.data.attack_slot(index).unwrap()), 0)?;
        let mut gas = false;
        let mut mark = false;
        let mut explosion = false;
        let mut dash = false;
        let mut removed = false;
        let mut states = BTreeSet::new();
        let mut pulled = false;
        let mut observed = false;
        for now in (20..=8000).step_by(20) {
            local.runtime.resources.now_ms = now;
            let mut scene: Vec<_> = battle
                .monsters
                .iter()
                .filter_map(Monster::object_candidate)
                .collect();
            scene.push(super::scasa::character(11, 0, local.runtime.position()));
            local
                .objects
                .install_scene([0x111, 11], false, scene.into());
            battle.update(&mut local, &room.collision, now, &[])?;
            battle.resolve_zealots(&pvf, &room.collision, &mut local, now)?;
            let Some(receiver) = battle.monsters.get(2) else {
                break;
            };
            pulled |= receiver
                .act_attributes
                .as_ref()
                .is_some_and(|a| a.pulling());
            if matches!(receiver.state,State::Attack(i) if receiver.data.skills[i].index==expected)
            {
                observed = true;
                if index == 3 && !dash {
                    let position = receiver.position;
                    battle.monsters[1].position = position;
                    dash = true;
                }
            }
            let receiver = &battle.monsters[2];
            if let State::Attack(n) = receiver.state {
                states.insert(receiver.data.skills[n].index);
            }
            removed |= receiver.acknowledged;
            mark |= receiver
                .objects
                .instances
                .iter()
                .any(|o| o.definition.index == 48012);
            explosion |= receiver
                .objects
                .instances
                .iter()
                .any(|o| o.definition.index == 8857 && !o.attack_boxes().is_empty());
            let receiver = &mut battle.monsters[2];
            local.particles.advance_monster_particles(
                &pvf,
                &mut receiver.objects,
                &mut receiver.object_particles,
                now,
            )?;
            gas |= !local.particles.particles.is_empty();
            if explosion && gas {
                break;
            }
        }
        assert!(
            removed && mark && explosion && gas,
            "{index} {states:?} pull={pulled} removed={removed} warning={mark} explosion={explosion} gas={gas} hp={} -> {}",
            before,
            battle.monsters[1].hp
        );
        if index == 3 {
            assert!(
                states.contains(&3)
                    && battle.monsters[1].hp >= before + battle.monsters[1].max_hp() / 10
            );
        }
        assert!(observed, "{index} -> {expected}, pulled={pulled}");
        if index == 3 {
            assert!(pulled)
        }
    }
    Ok(())
}

/// 范哲利斯的命令由原 MAP 的行为表解释。验证实际的行号、来源、房主交付和重复包。
#[test]
fn monster_salvo_vangelis() -> Result<()> {
    use crate::action::Command;
    use crate::passive_object::ObjectDefinition;
    use dnf_protocol::peer::{BehaviorPacket, DO_BEHAVIOR, MAP_OBJECT_NETWORK};
    for slot in [2, 3] {
        let (pvf, room, mut host, party) = placement_fixture(13038, 3, 53)?;
        let (_, _, mut peer, _) = placement_fixture(13038, 3, 53)?;
        host.install_control(11, Some(party.clone()), 0);
        peer.install_control(22, Some(party), 0);
        let mut local = actor(&pvf, 11, [410, 284, 0])?;
        local.runtime.hit_enabled = false;
        let mut world = ObjectWorld::default();
        let mut remote = ObjectWorld::default();
        for (w, replica) in [(&mut world, false), (&mut remote, true)] {
            w.install_map_control(Arc::from([]), replica);
            for (row, &[id, x, y, z]) in MapCatalog::load(&pvf)?.maps[&13038]
                .map
                .passive_objects
                .iter()
                .enumerate()
            {
                if !matches!(id, 8517..=8532 | 8551) {
                    continue;
                }
                let d = ObjectDefinition::load(&pvf, id as u32)?;
                w.create_stationary(
                    Arc::new(d),
                    [x, y, z],
                    true,
                    0,
                    0,
                    (MAP_OBJECT_NETWORK, Some(row as u16)),
                )?;
            }
            assert_eq!(w.instances.len(), 9);
        }
        let m = &mut host.monsters[0];
        m.set_master(Some(11), 0);
        m.switch(State::Attack(m.data.attack_slot(slot).unwrap()), 0)?;
        let mut sent = vec![];
        for now in (0..=20000).step_by(20) {
            local.runtime.resources.now_ms = now;
            world.advance(now, [0; 3], false)?;
            let scene: Vec<_> = world
                .instances
                .iter()
                .filter(|o| !o.dead)
                .map(|o| o.candidate())
                .collect();
            local
                .objects
                .install_scene([0x111, 11], false, scene.into());
            host.update(&mut local, &room.collision, now, &[])?;
            host.advance_revival_actors(now)?;
            host.resolve_map_last_actions(&pvf, &room.collision, &mut world, &mut local, now)?;
            for msg in world
                .take_messages()
                .into_iter()
                .filter(|p| p.opcode == DO_BEHAVIOR)
            {
                let p = BehaviorPacket::decode_body(&msg.body)?;
                assert_eq!(
                    (p.source[0], p.trigger, p.behavior),
                    (MAP_OBJECT_NETWORK, u16::MAX, 0)
                );
                assert_eq!(p.targets, [p.source]);
                assert!(peer.receive_map_behavior(&mut remote, &p, now)?);
                sent.push(p.source);
            }
            if !sent.is_empty() && (host.monsters.len() > 1 || !world.directed.is_empty()) {
                break;
            }
        }
        if slot == 2 {
            assert_eq!(sent.len(), 8);
            let mut ids = vec![];
            for m in &host.monsters[1..] {
                let s = m.summon.as_ref().unwrap();
                assert!(sent.contains(&s.source.unwrap()));
                assert_eq!((m.info.monster_level, m.team()), (49, 100));
                ids.push(m.info.monster_index);
            }
            ids.sort();
            assert_eq!(
                ids,
                [61100, 61100, 61100, 61101, 61101, 61101, 61104, 61104]
            );
            assert!(world.directed.is_empty());
            let mut out = vec![];
            host.collect_peer([0x111, 11], [0; 2], 20000, &mut out)?;
            for msg in out
                .iter()
                .filter(|m| m.opcode == dnf_protocol::peer::SUMMON_MONSTER)
            {
                let p = dnf_protocol::peer::SummonPacket::decode_body(&msg.body)?;
                assert!(peer.receive_map_summon(
                    &pvf,
                    &room.collision,
                    &local,
                    &mut remote,
                    p.clone(),
                    20000
                )?);
                assert!(!peer.receive_map_summon(
                    &pvf,
                    &room.collision,
                    &local,
                    &mut remote,
                    p,
                    20001
                )?);
            }
            assert_eq!(peer.monsters.len(), 9);
        } else {
            assert_eq!(sent.len(), 1);
            if let Command::SpawnSummon(s) = &world.directed[0].2 {
                use crate::character::equipment_effects::summon::{SummonRequest, Summons};
                let mut summons = Summons::default();
                let req = SummonRequest {
                    owner: [0x111, 11],
                    target: s.position,
                    right: s.right,
                    kind: s.kind,
                    index: s.index,
                    level: s.level,
                    limit: 0,
                    duration: s.duration,
                };
                assert!(summons.create_at(&pvf, req, 20000, s.team, s.circle)?);
                assert_eq!(summons.0[0].kind, dnf_pvf::summon::Kind::Apc);
                assert!(summons.0[0].waiting.is_some());
            }
            assert!(
                matches!(&world.directed[..],[(o,_,Command::SpawnSummon(s))] if o.network==Some(sent[0]) && s.index==20606 && s.level==51)
            );
        }
    }
    Ok(())
}

/// 8432D0 抓取后双端按 17 的原参数安装 ThrowCharacter。仅一次状态四，不能重新抓回。
#[test]
fn monster_salvo_throw_character() -> Result<()> {
    for right in [false, true] {
        let (pvf, room, mut host, group) = placement_fixture(5206, 0, 55)?;
        let (_, _, mut peer, _) = placement_fixture(5206, 0, 55)?;
        host.install_control(11, Some(group), 0);
        peer.install_control(22, Some(group), 0);
        let id = [0x111, 11];
        let m = &mut host.monsters[0];
        let [x, y, _] = m.position();
        let mut player = actor(&pvf, 11, [x + if right { 50 } else { -50 }, y, 0])?;
        player.update(0, &Default::default(), Some(&room.collision))?;
        let slot = m.data.attack_slot(4).unwrap();
        assert!(!m.data.skills[slot].enabled);
        m.right = right;
        m.switch(State::Attack(slot), 0)?;
        assert!(m.try_bite(&room.collision, &mut player, 0)?);
        let p = m.state_packet();
        assert_eq!((p.state, p.arguments.as_slice()), (17, &[0x111, 11][..]));
        let r = &mut peer.monsters[0];
        assert!(r.receive(&room.collision, ObjectMessage::State(p.clone()))?);
        assert!(!r.receive(&room.collision, ObjectMessage::State(p))?);
        for a in [m, r] {
            assert!(a.biting(id));
            let c = a.take_act_control(id).unwrap();
            assert_eq!(
                c.ground_x,
                Some((a.position()[0] + if a.right { 75 } else { -75 }, !a.right))
            );
            assert!(c.held);
            a.animation.advance(420)?;
            assert!(!a.biting(id));
            assert_eq!(
                a.take_act_control(id).unwrap().down,
                Some([4, 0, 1, 100, 1000])
            );
            assert!(a.take_act_control(id).is_none());
        }
    }
    Ok(())
}

/// 7EF140 的两个粒子沿不同初始轨迹飞行，修正取发射时的 Y，烟雾来自独立发射器。
#[test]
fn monster_salvo_spider_guide() -> Result<()> {
    let (pvf, _, battle, _) = placement_fixture(4420, 6, 45)?;
    let m = &battle.monsters[0];
    let n = m.data.attack_slot(1).unwrap();
    for right in [false, true] {
        for shot in &m.data.skills[n].throws {
            let mut objects = ObjectWorld::default();
            let mut player = actor(&pvf, 11, [410, 284, 0])?;
            let o = shot
                .object
                .fire(&mut objects, 0, [400, 200, 30], right, shot.life, [0; 2])?;
            o.level = 350;
            for t in [0, 20, 99, 100, 200] {
                objects.advance(t, [0; 3], true)?;
                let o = &mut objects.instances[0];
                o.native_particles(&mut player.particles, t)?;
                if t < 100 {
                    assert_eq!(o.motion.velocity[1], 0.);
                }
                if t == 100 {
                    assert_eq!(o.motion.velocity[1], 150.);
                }
                if t == 200 {
                    assert!(!player.particles.particles.is_empty());
                    let x = player
                        .particles
                        .particles
                        .last()
                        .unwrap()
                        .motion
                        .spawn
                        .position[0] as i32;
                    assert_eq!(x, o.position()[0] + if right { -24 } else { 24 });
                }
            }
        }
    }
    Ok(())
}

/// 6CB990 的两组粒子只发一次，地面两层和闪光共用一个受击历史。
#[test]
fn monster_salvo_bomb_sub() -> Result<()> {
    use crate::passive_object::ObjectDefinition;
    let (pvf, _, _, _) = placement_fixture(4605, 3, 28)?;
    for id in [30024, 30035, 30064, 30078, 30371] {
        for z in [0, 30] {
            let mut objects = ObjectWorld::default();
            let mut player = actor(&pvf, 11, [400, 200, 0])?;
            objects.create_at_level(
                ObjectDefinition::load(&pvf, id)?.into(),
                [400., 200., z as f32],
                true,
                0,
                0,
            )?;
            let o = &mut objects.instances[0];
            assert_eq!(
                o.attached
                    .iter()
                    .map(|a| (a.layer, a.ground))
                    .collect::<Vec<_>>(),
                if z == 0 {
                    vec![(1, true), (1, false), (2, true)]
                } else {
                    vec![]
                }
            );
            o.native_particles(&mut player.particles, 0)?;
            player.particles.advance_instances(&mut player.objects, 0)?;
            let n = player.particles.particles.len();
            assert_eq!(
                player
                    .particles
                    .particles
                    .iter()
                    .map(|p| Arc::as_ptr(&p.document))
                    .collect::<BTreeSet<_>>()
                    .len(),
                2,
                "{id} {n}"
            );
            o.native_particles(&mut player.particles, 20)?;
            player
                .particles
                .advance_instances(&mut player.objects, 20)?;
            assert_eq!(player.particles.particles.len(), n);
        }
    }
    Ok(())
}

/// 61305 受击 ACT 的三个阈值按声明次序挂层。Y 区间倒序，切换攻击也不能丢掉火焰。
#[test]
fn monster_salvo_bunker_layers() -> Result<()> {
    for (percent, count) in [(100, 0), (98, 1), (65, 2), (32, 3)] {
        let (pvf, room, mut battle, _) = placement_fixture(11122, 3, 55)?;
        battle.install_control(11, None, 0);
        let m = &mut battle.monsters[0];
        let mut local = actor(&pvf, 11, m.position())?;
        local.runtime.hit_enabled = false;
        m.hp = m.max_hp() * percent / 100;
        m.switch(State::Knockback(0), 0)?;
        assert!(m.data.layer_motions.contains_key(&0));
        for now in [0, 20, 40] {
            local.runtime.resources.now_ms = now;
            battle.update(&mut local, &room.collision, now, &[])?;
            let m = &battle.monsters[0];
            let layers = m
                .attached
                .iter()
                .filter(|(a, _)| a.path.ends_with("/fire.ani"))
                .collect::<Vec<_>>();
            assert_eq!(layers.len(), count, "hp={percent} t={now}, {:?}", m.state);
            for (a, [x, y]) in layers {
                assert_eq!(a.layer, 100);
                assert!((-50..=50).contains(x) && (-50..=-20).contains(y));
            }
        }
    }
    Ok(())
}

/// 4A8B4D 推进当前 ACT，AE7AB8 指针相等时不进入完成行为。
#[test]
fn monster_salvo_current_cast() -> Result<()> {
    for (map, row, level, slot) in [(13018, 2, 49, 2), (16019, 0, 52, 7)] {
        let (pvf, room, mut battle, _) = placement_fixture(map, row, level)?;
        battle.install_control(11, None, 0);
        let m = &mut battle.monsters[0];
        let mut local = actor(&pvf, 11, m.position())?;
        local.runtime.hit_enabled = false;
        let state = State::Attack(m.data.attack_slot(slot).unwrap());
        m.switch(state, 0)?;
        let mut seen = false;
        let mut gone = false;
        for now in (0..=8000).step_by(20) {
            local.runtime.resources.now_ms = now;
            battle.update(&mut local, &room.collision, now, &[])?;
            let m = &battle.monsters[0];
            seen |= m.casting_gauge_width().is_some();
            gone |= seen && m.casting_gauge_width().is_none();
            assert!(
                m.objects
                    .instances
                    .iter()
                    .all(|o| o.definition.index != 8547)
            );
            assert!(m.action_files.is_empty() && m.act_attributes.is_none());
            if m.state != state {
                break;
            }
        }
        assert!(seen && gone, "{map} {seen} {gone}");
    }
    Ok(())
}

/// 61708 的 8172 只在第六帧仍能选到 8169 时生成，首个标记已自行消失。
#[test]
fn monster_salvo_rocket_mark() -> Result<()> {
    use crate::action::{Key, Kind};
    for extra in [false, true] {
        let (pvf, room, mut battle, _) = placement_fixture(11123, 3, 58)?;
        battle.install_control(11, None, 0);
        let m = &mut battle.monsters[0];
        let [x, y, _] = m.position();
        let pos = [x - 90, y, 0];
        let mut local = actor(&pvf, 11, pos)?;
        local.runtime.hit_enabled = false;
        let target = super::scasa::character(11, 0, pos);
        m.control.target = Some(target.key);
        let state = State::Attack(m.data.attack_slot(10).unwrap());
        m.switch(state, 0)?;
        let mut born = None;
        let mut died = None;
        let mut next = None;
        for now in (0..=10000).step_by(20) {
            local.runtime.resources.now_ms = now;
            let mut scene = vec![target];
            if extra && died.is_some() {
                let mut mark = target;
                mark.key = Key::Passive(None, 1);
                mark.kind = Kind::Passive(8169);
                mark.network = Some([0x211, 10001]);
                scene.push(mark);
            }
            local
                .objects
                .install_scene([0x111, 11], false, scene.into());
            battle.update(&mut local, &room.collision, now, &[])?;
            let m = &battle.monsters[0];
            if m.objects
                .instances
                .iter()
                .any(|o| !o.dead && o.definition.index == 8169)
            {
                born.get_or_insert(now);
            } else if born.is_some() {
                died.get_or_insert(now);
            }
            if m.objects
                .instances
                .iter()
                .any(|o| o.definition.index == 8172)
            {
                next = Some(now);
                break;
            }
            if m.state != state {
                break;
            }
        }
        assert!(born.is_some() && died.is_some(), "{born:?} {died:?}");
        assert_eq!(next.is_some(), extra, "{born:?} {died:?} {next:?}");
        if let Some(t) = next {
            assert!(t > died.unwrap());
        }
    }
    Ok(())
}

/// 6C9F90 以报告命中的角色为受体，旁观席不能代报，重复 13 不重启动画。
#[test]
fn monster_salvo_leg_peer() -> Result<()> {
    use crate::passive_object::ObjectDefinition;
    let (pvf, room, mut peer, group) = placement_fixture(4037, 0, 37)?;
    peer.install_control(22, Some(group), 0);
    let target = [0x111, 11];
    let owner = [dnf_protocol::peer::passive_network(0), 17];
    let [x, y, _] = peer.monsters[0].position();
    let mut other = actor(&pvf, 11, [x, y, 0])?;
    other.update(0, &Default::default(), Some(&room.collision))?;
    other.runtime.controlling = false;
    peer.monsters[0].objects.create_stationary(
        ObjectDefinition::load(&pvf, 30028)?.into(),
        [x, y, 150],
        true,
        37,
        0,
        (owner[0], Some(owner[1])),
    )?;
    let p = hit::contact_packet(
        &mut other,
        owner,
        target,
        crate::collision::CollisionBox {
            origin: [x as f32, y as f32, 0.],
            size: [1.; 3],
        },
        false,
    );
    let mut bad = p.clone();
    bad.target[1] = 22;
    assert!(!peer.receive_hit(&mut other, bad)?);
    assert!(peer.receive_hit(&mut other, p.clone())?);
    assert!(!peer.receive_hit(&mut other, p)?);
    assert!(peer.lotus_hold(target).is_some());
    assert!(peer.lotus_hold([0x111, 22]).is_none());
    Ok(())
}

/// 61001 自己没有 SUMMON MASTER。原槽 10 创建的 61002 从第 2 帧起只治疗主人的控制副本。
#[test]
fn monster_salvo_direzie_heal() -> Result<()> {
    let (pvf, room, mut host, group) = placement_fixture(7107, 0, 58)?;
    let (_, _, mut peer, _) = placement_fixture(7107, 0, 58)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let mut local = actor(&pvf, 11, host.monsters[0].position())?;
    let mut remote = actor(&pvf, 22, peer.monsters[0].position())?;
    for m in [&mut host.monsters[0], &mut peer.monsters[0]] {
        m.set_master(Some(11), 0);
        m.switch(State::Attack(m.data.attack_slot(10).unwrap()), 0)?;
    }
    let mut start = 0;
    for now in (0..=4000).step_by(20) {
        local.runtime.resources.now_ms = now;
        host.update(&mut local, &room.collision, now, &[&remote])?;
        host.resolve_act_summons(&pvf, &room.collision, &mut local, now)?;
        for msg in std::mem::take(&mut host.summons.created) {
            if msg.opcode == SUMMON_MONSTER {
                let packet = SummonPacket::decode_body(&msg.body)?;
                assert!(peer.receive_summon(&pvf, &room.collision, &local, packet, now)?);
            }
        }
        if host.monsters.len() > 1 {
            start = now;
            break;
        }
    }
    for (battle, player, controller) in [
        (&mut host, &mut local, true),
        (&mut peer, &mut remote, false),
    ] {
        assert_eq!(battle.monsters.len(), 2);
        let owner = battle.monsters[0].identity();
        let child = &mut battle.monsters[1];
        assert_eq!(child.info.monster_index, 61002);
        assert_eq!(child.source(), Some(owner));
        child.set_master(Some(11), start);
        child.switch(State::Attack(child.data.attack_slot(13).unwrap()), start)?;
        let max = battle.monsters[0].max_hp();
        for now in (start + 20..=start + 4000).step_by(20) {
            player.runtime.resources.now_ms = now;
            battle.monsters[0].hp = max / 2;
            let scene: Vec<_> = battle
                .monsters
                .iter()
                .filter_map(Monster::object_candidate)
                .collect();
            player.objects.install_scene(
                player.runtime.network_identity.unwrap(),
                false,
                scene.into(),
            );
            battle.update(player, &room.collision, now, &[])?;
            if battle.monsters[1].animation.frame == Some(2) {
                assert_eq!(
                    battle.monsters[0].hp,
                    max / 2 + if controller { max * 5 / 100 } else { 0 }
                );
                break;
            }
            assert!(now < start + 4000);
        }
    }
    Ok(())
}

/// 真实受击状态四经过物理上升、静止、队伍落点、身体碰撞、预警及落地清理。
#[test]
fn monster_salvo_throw_landing() -> Result<()> {
    let (pvf, room, mut host, group) = placement_fixture(5206, 0, 55)?;
    let (_, _, mut peer, _) = placement_fixture(5206, 0, 55)?;
    let map = &room.collision;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let [x, y, _] = host.monsters[0].position();
    let mut thrown = actor(&pvf, 11, [x - 50, y, 0])?;
    let mut replica = actor(&pvf, 11, [x - 50, y, 0])?;
    let mut other = actor(&pvf, 22, [x - 100, y, 0])?;
    other.update(0, &Default::default(), Some(map))?;
    let initial_hp = other.runtime.hp.value;
    let id = [0x111, 11];
    for p in [&mut thrown, &mut replica] {
        p.update(0, &Default::default(), Some(map))?;
    }
    let m = &mut host.monsters[0];
    m.right = false;
    m.switch(State::Attack(m.data.attack_slot(4).unwrap()), 0)?;
    assert!(m.try_bite(map, &mut thrown, 0)?);
    assert!(peer.monsters[0].receive(map, ObjectMessage::State(m.state_packet()))?);
    assert!(m.take_act_control(id).unwrap().held);
    assert!(thrown.runtime.update_object_hold(true, false, None));
    thrown.apply_state_notification(None)?;
    m.animation.advance(420)?;
    m.last = Some(420);
    let down = m.take_act_control(id).unwrap().down;
    for p in [&mut thrown, &mut replica] {
        p.runtime.resources.now_ms = 420;
        assert!(p.runtime.update_object_hold(false, false, down));
        p.apply_state_notification(None)?;
    }
    m.switch(State::Waiting, 420)?;
    let mut body_contact = false;
    let mut peak = None;
    let mut shots = vec![];
    for now in (440..=10000).step_by(20) {
        thrown.update(now, &Default::default(), Some(map))?;
        thrown.apply_state_notification(None)?;
        host.advance_thrown(&mut thrown, &[&other], map, now)?;
        if thrown.runtime.throw_hidden {
            let pos = thrown.runtime.position();
            assert!(pos[2] > 480);
            assert_eq!(pos, *peak.get_or_insert(pos));
        }
        for msg in std::mem::take(&mut host.summons.created) {
            if msg.opcode != CREATE_PASSIVE_OBJECT {
                continue;
            }
            let p = dnf_protocol::peer::PassiveObjectHeader::decode(&msg.body)?;
            assert!(now >= 7420);
            assert_eq!(
                peer.receive_thrown(&mut replica, 0, &msg.body, map, now)?,
                Some(true),
                "{:?} {:?} {:?} {:?} {} {}",
                msg.body,
                replica.runtime.action.state,
                thrown.runtime.position(),
                id,
                map.columns(),
                map.rows()
            );
            assert!(
                !peer
                    .receive_thrown(&mut replica, 0, &msg.body, map, now)?
                    .unwrap_or(false)
            );
            shots.push(p.index);
        }
        if !shots.is_empty() && shots.len() == 2 && thrown.runtime.position()[2] > 0 {
            let o = thrown
                .objects
                .instances
                .iter()
                .find(|o| o.definition.index == 30250);
            if let Some(o) = o {
                assert_eq!(o.position(), thrown.runtime.position());
                if !o.dead {
                    let boxes = thrown
                        .runtime
                        .resources
                        .motions
                        .current_frame()
                        .map(|f| f.damage_boxes.as_slice())
                        .unwrap_or_default();
                    assert_eq!(o.attack_boxes(), boxes);
                    body_contact |= !boxes.is_empty();
                    if other.runtime.hp.value == initial_hp
                        && o.attack_enabled
                        && o.can_attack_team(0, 0)
                        && let Some(f) = other.runtime.resources.motions.current_frame()
                        && let Some(contact) = crate::collision::intersect_animation_boxes(
                            boxes,
                            o.position(),
                            o.motion.right,
                            &f.damage_boxes,
                            other.runtime.position(),
                            other.runtime.resources.facing == MovementDirection::Right,
                        )
                    {
                        // 直接交付真实相交处的非 STUCK 命中，受体角色走组队伤害消费者。
                        let source = o.local_identity();
                        let packet =
                            hit::contact_packet(&mut thrown, source, [0x111, 22], contact, false);
                        let mut objects = std::mem::take(&mut thrown.objects.instances);
                        let body = objects
                            .iter_mut()
                            .find(|o| o.definition.index == 30250)
                            .unwrap();
                        other.runtime.resources.now_ms = now;
                        let received = crate::combat::character_hit::receive_party_hit(
                            &packet,
                            &mut thrown,
                            &mut other,
                            &host.rules,
                            Some(body),
                        )?;
                        thrown.objects.instances = objects;
                        assert!(received.received);
                    }
                }
            }
        }
    }
    assert!(body_contact);
    assert!(other.runtime.hp.value < initial_hp);
    assert!(peak.is_some());
    assert_eq!(shots, [30250, 48012]);
    assert!(!thrown.runtime.throw_hidden);
    assert_eq!(thrown.runtime.position()[2], 0);
    assert!(
        thrown
            .objects
            .instances
            .iter()
            .all(|o| o.dead || !matches!(o.definition.index, 30250 | 48012)),
        "{:?}",
        thrown
            .objects
            .instances
            .iter()
            .map(|o| (
                o.definition.index,
                o.dead,
                o.animation.as_ref().map(|a| (a.frame, a.finished))
            ))
            .collect::<Vec<_>>()
    );
    Ok(())
}

/// 实际按键施放技能 38，另外登记一个不可驱散的限时项。
pub(super) fn dispel_target(pvf:&Archive,x:i32,y:i32)->Result<PlayerCharacter>{
        let mut p = PlayerCharacter::load_job(pvf, 0, [x as f32, y as f32, 0.], 5, 0, 60, 1)?;
        p.runtime.network_identity = Some([0x111, 11]);
        p.install_skills(pvf, &[[1, 5], [38, 1]])?;
        let entries = &mut p.runtime.skill_input.entries;
        let slot = entries.iter().position(|v| *v == Some(38)).unwrap();
        entries.swap(0, slot);
        let key = p.skill_environment.bindings.shortcuts[0];
        let mut devices = crate::input::BindingInputContext::default();
        for (now, pressed) in [(10, true), (100, false), (1510, false), (1520, false)] {
            devices.primary.set_key(key, pressed);
            let keys = p
                .skill_environment
                .bindings
                .sample(&mut devices, &mut p.runtime, true);
            p.update(now, &keys, None)?;
            p.apply_notifications(None)?;
        }
        assert!(p.runtime.common_skills.active(38));
        p.runtime
            .common_skills
            .timed_changes(39, 1520, 10000, vec![]);
    Ok(p)
}

/// 让泰坦实际施放 48043，检查地面半径边界、只触发一次和不可驱散的限时效果。
#[test]
fn monster_salvo_dispel() -> Result<()> {
    for (map, row, level, dx) in [(5013, 2, 49, 300), (5012, 7, 48, 301)] {
        let (pvf, room, mut battle, group) = placement_fixture(map, row, level)?;
        battle.install_control(11, Some(group), 0);
        let m = &mut battle.monsters[0];
        let [x, y, _] = m.position();
        let x = x + if x > room.collision.columns() as i32 * 8 {
            -dx
        } else {
            dx
        };
        let mut p=dispel_target(&pvf,x,y)?;
        let pos = p.runtime.position();
        let scene: Arc<[_]> = Arc::from([super::scasa::character(11, 0, pos)]);
        p.objects.install_scene([0x111, 11], false, scene.clone());
        m.set_master(Some(11), 1520);
        m.control.target = Some(scene[0].key);
        m.switch(State::Attack(m.data.attack_slot(2).unwrap()), 1520)?;
        let mut created = false;
        for now in (1520..=8020).step_by(20) {
            p.runtime.resources.now_ms = now;
            battle.update(&mut p, &room.collision, now, &[])?;
            if battle.monsters[0]
                .objects
                .instances
                .iter()
                .any(|o| o.definition.index == 48043)
            {
                created = true;
                break;
            }
        }
        assert!(created);
        assert_eq!(p.runtime.common_skills.active(38), dx > 300);
        assert!(p.runtime.common_skills.active(39));
        p.runtime.physics.axes[0].position = battle.monsters[0].position()[0] as f32;
        battle.resolve_disenchant(&mut p)?;
        assert_eq!(p.runtime.common_skills.active(38), dx > 300);
    }
    Ok(())
}

/// 56112 召出的 61148 移动动作第 1 帧对 120 范围内的角色安装恢复反扣，检查取样、临界帧和回收。
#[test]
fn monster_salvo_hell_of_heal() -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(6803, 0, 56)?;
    battle.install_control(11, None, 0);
    let m = &mut battle.monsters[0];
    let mut p = actor(&pvf, 11, m.position())?;
    m.set_master(Some(11), 0);
    m.switch(State::Moving, 0)?;
    let mut random = crate::random::SeededRandom { seed: 0 };
    m.advance_act_movement(&room.collision, 0, 0, &mut vec![], true, &[], &mut random)?;
    battle.resolve_act_summons(&pvf, &room.collision, &mut p, 0)?;
    let m = &mut battle.monsters[1];
    assert_eq!(m.info.monster_index, 61148);
    let [x, y, z] = m.position();
    let me = super::scasa::character(11, 0, [x - 120, y, z]);
    m.switch(State::Moving, 0)?;
    let mut random = crate::random::SeededRandom { seed: 0 };
    m.advance_act_movement(
        &room.collision,
        0,
        0,
        &mut vec![1],
        true,
        &[me],
        &mut random,
    )?;
    assert!(m.aura.is_some(), "no aura");
    assert!(!m.objects.directed.is_empty(), "no directed");
    battle.resolve_act_targets(&mut p, &room.collision, 0)?;
    let r = &mut p.runtime;
    assert!(r.appendages.checks_healing());
    for (now, current, after) in [
        (0, 100, 100),
        (50, 120, 80),
        (100, 90, 90),
        (1000, 100, 80),
        (1001, 110, 110),
    ] {
        r.hp.value = current;
        r.advance_common_frame(now, &mut p.usage.mp, &mut p.skill_environment)?;
        assert_eq!(r.hp.value, after);
    }
    assert!(!r.appendages.checks_healing());
    Ok(())
}

/// 从 343 的落点移入真实角色受击框，命中后延迟至报警结束才创建 40002。
#[test]
fn monster_salvo_step_mine() -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(7007, 5, 47)?;
    battle.install_control(11, None, 0);
    let m = &mut battle.monsters[0];
    let mut player = actor(&pvf, 11, m.position())?;
    player.update(0, &Default::default(), Some(&room.collision))?;
    player.runtime.hit_enabled = false;
    m.switch(State::Attack(m.data.attack_slot(2).unwrap()), 0)?;
    let mut start = None;
    let mut alarm = None;
    for now in (0..=6500).step_by(20) {
        player.runtime.resources.now_ms = now;
        battle.update(&mut player, &room.collision, now, &[])?;
        let world = &battle.monsters[0].objects;
        if let Some(o) = world
            .instances
            .iter()
            .find(|o| o.definition.index == 340 && !o.dead)
        {
            if start.is_none() {
                for (a, x) in player.runtime.physics.axes.iter_mut().zip(o.position()) {
                    a.position = x as f32;
                }
                player.runtime.hit_enabled = true;
                start = Some(now);
            } else if !o.attack_enabled && alarm.is_none() {
                alarm = Some(now);
            }
        }
        if world.instances.iter().any(|o| o.definition.index == 40002) {
            assert!(alarm.is_some_and(|t| t < now));
            return Ok(());
        }
    }
    anyhow::bail!("343 → 340 起点 {start:?} 报警 {alarm:?}，未出现 40002")
}

/// 7D8E1A…7D8ED5 四个派生类落地才恢复两个可选槽，其他原槽不受影响。
#[test]
fn monster_salvo_burrow_height() -> Result<()> {
    for row in 6..=9 {
        let (_, _, mut battle, _) = placement_fixture(5402, row, 46)?;
        let m = &mut battle.monsters[0];
        let first = m.data.attack_slot(0).unwrap();
        m.attack_timers[first] = AttackTimer::Disabled;
        for height in [0, 1, 150, 0] {
            m.position[2] = height as f32;
            m.update_burrow_attacks();
            for index in [2, 3] {
                let i = m.data.attack_slot(index).unwrap();
                assert_eq!(
                    matches!(m.attack_timers[i], AttackTimer::Ready),
                    height == 0
                );
            }
            assert!(matches!(m.attack_timers[first], AttackTimer::Disabled));
        }
    }
    Ok(())
}
