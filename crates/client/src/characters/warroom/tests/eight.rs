//! 八席收包回放。未指定真实频道记录时，以第八席晚入房、其他房间换波的固定次序复测。
use super::*;
use crate::{canvas::Canvas, dungeon::benchmark_room};
use dnf_protocol::{
    USERINFO,
    dungeon::{MONSTER_DIED, MonsterDied},
    inventory::{PROGRESS, UPDATE_ITEM_LIST},
    player::{CharacterDetails, CurrentCharacterInfo},
    town::FATIGUE,
};
use std::path::Path;
mod mobile;

type Packets = Vec<(u64, Frame)>;
const EMPTY: Seat = Seat {
    actor: u16::MAX,
    state: wire::OPEN,
};

/// 87 不推定准备开始时刻。重复广播、无效批次和其他房间转态不能重置已知时刻。
#[test]
fn warroom_ready_clock() -> Result<()> {
    let mut lobby = Lobby::default();
    let room = WarRoomInfo {
        room: 1,
        map: 45000,
        level_separation: 0,
        dungeon_kind: 0,
        list_index: 1,
        state: wire::READY,
        seats: [EMPTY; 8],
    };
    let other = WarRoomInfo {
        room: 2,
        map: 45001,
        level_separation: 1,
        ..room.clone()
    };
    lobby.update_directory(Notification::Rooms(vec![room, other]), 1000)?;
    assert!(lobby.ready_since.is_empty());
    lobby.update_directory(Notification::States(vec![(1, wire::WAIT)]), 2000)?;
    lobby.update_directory(Notification::States(vec![(1, wire::READY)]), 3000)?;
    lobby.update_directory(
        Notification::States(vec![(1, wire::READY), (2, wire::READY_LOCK)]),
        4000,
    )?;
    assert!(
        lobby
            .update_directory(
                Notification::States(vec![(1, wire::WAIT), (3, wire::READY)]),
                5000
            )
            .is_err()
    );
    assert_eq!(lobby.ready_since, BTreeMap::from([(1, 3000)]));
    lobby.update_directory(Notification::States(vec![(1, wire::READY_LOCK)]), 33000)?;
    assert!(lobby.ready_since.is_empty());
    Ok(())
}

/// 按连接拆开 Python 实测记录。只读频道协议正文，保留零长度通知及同毫秒内的先后次序。
fn read_trace(path: &Path) -> Result<[Packets; 8]> {
    let mut streams: [Packets; 8] = Default::default();
    for row in std::fs::read_to_string(path)?.lines() {
        let mut fields = row.split('\t');
        let at = fields.next().context("missing timestamp")?.parse()?;
        let seat: usize = fields.next().context("missing connection")?.parse()?;
        let kind = fields.next().context("missing kind")?.parse()?;
        let opcode = fields.next().context("missing opcode")?.parse()?;
        let raw = fields.next().context("missing body")?;
        ensure!(
            seat < streams.len() && fields.next().is_none() && raw.len() % 2 == 0 && raw.is_ascii()
        );
        if !matches!(
            (kind, opcode),
            (
                0,
                USERINFO | UPDATE_ITEM_LIST | FATIGUE | PROGRESS | MONSTER_DIED | 87..=96
            ) | (1, dnf_protocol::dungeon::USE_COIN | 93..=95)
        ) {
            continue;
        }
        let body = (0..raw.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&raw[i..i + 2], 16))
            .collect::<Result<_, _>>()?;
        streams[seat].push((at, Frame { kind, opcode, body }));
    }
    Ok(streams)
}

/// 首次 90 前要求八席齐员，房间编号和角色编号直接取自原通知，不能靠连接顺序推算。
fn members(packets: &Packets) -> Result<[u16; 8]> {
    let mut directory = Directory::default();
    for (_, f) in packets {
        match (f.kind, f.opcode) {
            (0, 87..=89) => directory.apply(Notification::parse(f)?)?,
            (0, 90) => {
                let room = directory
                    .rooms
                    .iter()
                    .find(|r| {
                        r.state == wire::BATTLE_SPAWN && r.members().iter().all(Option::is_some)
                    })
                    .context("start without eight occupied seats")?;
                return Ok(room.seats.map(|s| s.actor));
            }
            _ => {}
        }
    }
    anyhow::bail!("missing start")
}

/// 选角发生在记录开始前。本机角色使用同场其他连接最先收到的两份 USERINFO。
fn own_character(streams: &[Packets; 8], actor: u16) -> Result<(Character, CharacterDetails)> {
    let mut identity = None;
    for (_, f) in streams
        .iter()
        .flat_map(|frames| frames.iter().take_while(|(_, f)| f.opcode != 90))
        .filter(|(_, f)| f.opcode == USERINFO)
    {
        match f.body.first() {
            Some(0) => {
                if let Some(ch) = CurrentCharacterInfo::characters(&f.body)?.remove(&actor) {
                    identity = Some(ch);
                }
            }
            Some(1) => {
                if let Some(details) = CharacterDetails::parse(&f.body)?
                    .into_iter()
                    .find(|d| d.actor_id == actor)
                {
                    return Ok((identity.context("missing USERINFO0")?, details));
                }
            }
            _ => {}
        }
    }
    anyhow::bail!("missing USERINFO1")
}

/// 固定通知用来覆盖真实对局难以稳定安排的晚加入、另一房间同时开战和换波。
fn delayed_join(assets: &Assets) -> Result<[Packets; 8]> {
    let mut streams: [Packets; 8] = Default::default();
    let mut packets = Vec::new();
    let room = WarRoomInfo {
        room: 1,
        map: 45000,
        level_separation: 0,
        dungeon_kind: 0,
        list_index: 1,
        state: wire::WAIT,
        seats: [EMPTY; 8],
    };
    let other = WarRoomInfo {
        room: 2,
        map: 45001,
        level_separation: 1,
        ..room.clone()
    };
    packets.push((0, Notification::Rooms(vec![room, other]).frame()?));
    let mut now = 1000;
    for (index, name) in "甲乙丙丁戊己庚辛".chars().enumerate() {
        let seat = index as u8;
        let actor = 11 + index as u16;
        let ch = Character {
            slot: actor,
            name: format!("战场{name}"),
            job: 0,
            growth: 0,
            level: 20,
            pvp_grade: 0,
            appearance: dnf_protocol::default_appearance(0)?,
        };
        let identity = CurrentCharacterInfo::body(actor, &ch, &ch.appearance, 100, 1)?;
        let details = benchmark_room::swordman_details(assets, actor, 20)?.body()?;
        for body in [identity, details] {
            let f = Frame {
                kind: 0,
                opcode: USERINFO,
                body,
            };
            if seat == 7 {
                streams[0].push((now, f));
            } else {
                packets.push((now, f));
            }
        }
        packets.push((
            now,
            Notification::Seats(
                1,
                vec![(
                    seat,
                    Seat {
                        actor,
                        state: 1 + seat % 2,
                    },
                )],
            )
            .frame()?,
        ));
        if seat == 1 {
            packets.push((now, Notification::States(vec![(1, wire::READY)]).frame()?));
            now += 20_000;
        }
    }
    now += 10_000;
    packets.push((
        now,
        Notification::States(vec![(1, wire::READY_LOCK)]).frame()?,
    ));
    now += 3000;
    let mut scores = [0u32; 8];
    for wave in 0..10 {
        packets.push((
            now,
            Notification::States(vec![(1, wire::BATTLE_SPAWN)]).frame()?,
        ));
        if wave == 0 {
            packets.push((now, Notification::Start.frame()?));
        }
        let rows: Vec<_> = (0u8..8)
            .map(|i| Spawn {
                uid: 10000 + wave * 8 + u16::from(i),
                kind: i % 4,
                sequence: 0,
                position: i % 4,
                level: 30,
                interval: 16,
            })
            .collect();
        packets.push((now, Notification::Monsters(8, rows.clone()).frame()?));
        if wave == 0 {
            packets.push((
                now,
                Notification::Seats(
                    2,
                    vec![
                        (
                            0,
                            Seat {
                                actor: 91,
                                state: 1,
                            },
                        ),
                        (
                            7,
                            Seat {
                                actor: 92,
                                state: 2,
                            },
                        ),
                    ],
                )
                .frame()?,
            ));
        }
        packets.push((
            now,
            Notification::States(vec![(2, wire::BATTLE_SPAWN)]).frame()?,
        ));
        for (i, spawn) in rows.iter().enumerate() {
            now += 16;
            let body = MonsterDied {
                uid: spawn.uid,
                drops: vec![],
                marks: u8::MAX,
                boss: None,
            }
            .body()?;
            packets.push((
                now,
                Frame {
                    kind: 0,
                    opcode: MONSTER_DIED,
                    body,
                },
            ));
            packets.push((now, Notification::Kc(i as u8, 1).frame()?));
            scores[i] += 1;
        }
        packets.push((
            now,
            Notification::States(vec![(2, wire::BATTLE_PAUSE)]).frame()?,
        ));
        packets.push((
            now,
            Notification::States(vec![(1, wire::BATTLE_PAUSE)]).frame()?,
        ));
        now += 30_000;
    }
    packets.push((now, Notification::States(vec![(1, wire::RESULT)]).frame()?));
    packets.push((
        now,
        Notification::Fp((0..8).map(|i| (i as u8, scores[i])).collect()).frame()?,
    ));
    let result = WarRoomResult {
        finish_point: scores[7] as u8,
        sp: 0,
        original: 99,
        avatar: 0,
        premium: 0,
        channel: 0,
        member: 0,
    };
    packets.push((now, Notification::Result(result).frame()?));
    packets.push((
        now + 30_000,
        Notification::Seats(1, (0..8).map(|i| (i, EMPTY)).collect()).frame()?,
    ));
    streams[7] = packets;
    Ok(streams)
}

/// 与实际窗口相同的重建路径，把场景、HUD、战场弹窗合在同一宽屏上。
fn capture(
    flow: &mut CharacterFlow,
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    canvas: &mut Canvas,
    seat: usize,
    page: &str,
) -> Result<()> {
    let elapsed = scene.elapsed_ms;
    flow.war_clock(scene);
    let mut next = flow.rebuild(assets, font)?;
    if flow.pad.enabled {
        next.inherit_window_input(scene);
        flow.sync_touch_layout(&next);
        next.touch_pad = flow.pad.overlay()?;
    }
    *scene = next;
    scene.elapsed_ms = elapsed;
    scene.render(assets, font, canvas)?;
    if let Some(folder) = std::env::var_os("DNF_WARROOM_FRAMES") {
        let prefix = if flow.pad.enabled { "mobile" } else { "eight" };
        canvas.save(&Path::new(&folder).join(format!("{prefix}-{seat}-{page}.png")))?;
    }
    Ok(())
}

/// 驱动怪物工厂、角色、物品和复活公共更新。会话时间和地图时间分开传入。
fn tick(flow: &mut CharacterFlow, scene: &mut Scene, assets: &mut Assets, now: u64) -> Result<()> {
    let room = flow.dungeon.as_mut().context("missing war map")?;
    room.update(
        assets,
        flow.active.as_mut().unwrap(),
        now.try_into()?,
        now.checked_sub(flow.session_elapsed)
            .context("invalid room clock")?,
        true,
        &mut scene.audio,
        &mut flow.game_ui,
    )
}

/// 每一席都以自身为控制角色。比较 91 生成表与 38 计数、94/95 和 96 的整局总分。
fn replay(
    flow: &mut CharacterFlow,
    assets: &mut Assets,
    font: &mut Font,
    streams: &[Packets; 8],
    seat: usize,
    recorded: bool,
) -> Result<[u32; 8]> {
    let packets = &streams[seat];
    let ids = members(packets)?;
    let local = ids[seat];
    let (ch, details) = own_character(streams, local)?;
    let entry = AreaState {
        actor_id: local,
        town: 2,
        area: 6,
        position: [337, 239],
        direction: 5,
    };
    let before = details.experience;
    flow.game_ui.bind(PlayerData {
        actor_id: Some(local),
        current: Some(CurrentCharacterInfo {
            actor_id: local,
            job: ch.job,
            growth: ch.growth,
            level: ch.level,
            expert_job: 0,
            expert_experience: 0,
        }),
        progress: Some(dnf_protocol::inventory::Progress::new(
            ch.level, before, 0, 0,
        )),
        details: vec![details],
        skill_info: Some(Default::default()),
        ..Default::default()
    });
    flow.state.characters.push(ch);
    flow.state.selected = Some(0);
    flow.town = Some(TownScene::enter(assets, entry.clone())?);
    flow.install_town_player(assets, true)?;
    let mut scene = flow.town.as_ref().unwrap().scene(assets)?;
    let mut canvas = Canvas::desktop()?;
    assert_eq!((canvas.width, canvas.height), (854, 480));
    if flow.pad.enabled {
        mobile::initial_inventory(flow);
        if seat == 7 {
            mobile::menu(flow, &mut scene, assets, font, &mut canvas)?;
        }
    }
    let mut scores = [0u32; 8];
    let mut wave = 0;
    let mut killed = 0;
    let mut total = 0;
    let mut deaths = 0;
    let mut revived = 0;
    let mut pickups = 0;
    let mut balance = None;
    let mut clocks = Vec::new().into_iter().peekable();
    let mut result = None;
    let mut returned = false;
    let mut waiting = false;
    for (at, packet) in packets {
        let at = *at;
        scene.elapsed_ms = at
            .checked_sub(flow.session_elapsed)
            .context("non-monotonic trace")?;
        while let Some(now) = clocks.next_if(|n| *n <= at) {
            tick(flow, &mut scene, assets, now)?;
        }
        let was_inside = flow.war.joined();
        let op = (packet.kind, packet.opcode);
        let update = if matches!(op, (0, 87..=96)) {
            Some(Notification::parse(packet)?)
        } else {
            None
        };
        if !returned && result.is_some() && matches!(op, (0, 89)) {
            assert!(at >= flow.war.since + 19_500);
            scene.elapsed_ms = flow.war.since + 19_500 - flow.session_elapsed;
            capture(flow, &mut scene, assets, font, &mut canvas, seat, "result")?;
            if flow.pad.enabled {
                assert!(scene.touch_pad.is_none() && scene.find("war:score-toggle").is_err());
            }
            scene.elapsed_ms = at - flow.session_elapsed;
        }
        flow.channel_frames(assets, &mut scene, vec![packet.clone()])
            .with_context(|| format!("seat {seat} wave {wave} packet {op:?} at {at}"))?;
        if !was_inside && flow.war.joined() {
            assert!(flow.state.page == Page::Dungeon);
            scene = flow.rebuild(assets, font)?;
            if returned {
                assert_eq!(
                    flow.dungeon.as_ref().unwrap().war_points(),
                    Some(Default::default())
                );
                assert_eq!(flow.dungeon.as_ref().unwrap().war_progress(), Some((0, 10)));
                assert!(flow.war.result.is_none() && flow.war.fp.is_empty());
            }
        }
        if was_inside && !flow.war.joined() {
            assert!(result.is_some() && flow.state.page == Page::Town && !flow.war.blocked());
            assert_eq!(flow.town.as_ref().unwrap().entry, entry);
            assert!(flow.dungeon.is_none() && flow.war.result.is_none() && flow.war.fp.is_empty());
            assert_eq!(flow.active.as_ref().unwrap().player.runtime.pvp_group, None);
            if !returned {
                scene.elapsed_ms = 0;
                capture(flow, &mut scene, assets, font, &mut canvas, seat, "town")?;
                returned = true;
            }
        }
        if returned || !flow.war.joined() {
            continue;
        }
        let room = flow.dungeon.as_ref().unwrap();
        let current = flow.war.directory.find(local).unwrap();
        if current.state == wire::READY && current.members() == ids.map(Some) && !waiting {
            if !recorded {
                assert_eq!(flow.war.phase_elapsed, 20_000);
            }
            capture(flow, &mut scene, assets, font, &mut canvas, seat, "ready")?;
            if flow.pad.enabled {
                mobile::waiting(flow, &mut scene, assets, font, &mut canvas, seat)?;
            }
            waiting = true;
        } else if op == (0, MONSTER_DIED) {
            killed += 1;
            total += 1;
            assert_eq!(room.war_kills().unwrap().0, killed);
        } else if let Some(update) = update {
            match update {
                Notification::Start if recorded => {
                    let data = &flow.game_ui.data;
                    balance = data.inventory.currency(0);
                    assert_eq!(balance, Some(2500));
                    assert_eq!(data.fatigue.as_ref().unwrap().used, 3);
                }
                Notification::States(rows)
                    if rows.contains(&(current.room, wire::BATTLE_PAUSE)) =>
                {
                    assert_eq!(room.war_kills().unwrap().1, killed);
                    assert!(clocks.peek().is_none());
                    tick(flow, &mut scene, assets, at)?;
                    if flow.pad.enabled && wave == 1 {
                        mobile::truce(flow, &mut scene, assets, font, &mut canvas, seat)?;
                    }
                }
                Notification::States(rows) if rows.contains(&(current.room, wire::RESULT)) => {
                    assert!(flow.war.blocked() && flow.war.result.is_none());
                    assert_eq!(wave, 10);
                }
                Notification::Monsters(_, rows) => {
                    wave += 1;
                    killed = 0;
                    assert_eq!(room.war_progress(), Some((wave, 10)));
                    assert_eq!(room.war_kills(), Some((0, rows.len() as u32, None)));
                    let mut next = at;
                    clocks = rows
                        .windows(2)
                        .map(|pair| {
                            next += u64::from(pair[0].interval);
                            next
                        })
                        .collect::<Vec<_>>()
                        .into_iter()
                        .peekable();
                    tick(flow, &mut scene, assets, at)?;
                    let state = flow
                        .dungeon
                        .as_ref()
                        .unwrap()
                        .inspect(flow.active.as_ref().unwrap());
                    assert_eq!(state["warroom"]["local"], seat);
                    assert_eq!(state["warroom"]["members"], serde_json::json!(ids));
                    assert_eq!(state["others"].as_array().unwrap().len(), 7);
                    assert_eq!(state["controller"], seat == 0);
                    assert_eq!(state["battle"]["monsters"][0]["uid"], rows[0].uid);
                    assert_eq!(state["warroom"]["live"], true);
                    capture(
                        flow,
                        &mut scene,
                        assets,
                        font,
                        &mut canvas,
                        seat,
                        &format!("wave-{wave:02}"),
                    )?;
                    if flow.pad.enabled && wave == 1 {
                        mobile::battle(flow, &mut scene, assets, font, &mut canvas, seat)?;
                    }
                }
                Notification::Kc(i, points) => scores[usize::from(i)] += u32::from(points),
                Notification::Death {
                    seat: i,
                    live,
                    attacker,
                    kp,
                    coin,
                } => {
                    if live == 0 {
                        scores[ids
                            .iter()
                            .position(|&id| id == attacker)
                            .context("unseated attacker")?] += u32::from(kp);
                        deaths += 1;
                    } else {
                        assert_eq!(coin, 1);
                        revived += 1;
                    }
                    let dead = if usize::from(i) == seat {
                        flow.active.as_ref().unwrap().player.runtime.hp.dead
                    } else {
                        room.member_status(ids[usize::from(i)])
                            .context("missing remote combatant")?
                            .hp
                            .dead
                    };
                    assert_eq!(dead, live == 0);
                    if flow.pad.enabled && live == 0 {
                        mobile::rescue(
                            flow,
                            &mut scene,
                            assets,
                            font,
                            &mut canvas,
                            seat,
                            i,
                            deaths,
                        )?;
                    }
                }
                Notification::GetItem { actor, gain, .. } => {
                    pickups += 1;
                    if actor == local {
                        let Some(wire::Gain::Gold(gold)) = gain else {
                            anyhow::bail!("missing gold receipt")
                        };
                        *balance.as_mut().context("missing balance")? += gold;
                    } else {
                        assert!(gain.is_none());
                    }
                    assert_eq!(flow.game_ui.data.inventory.currency(0), balance);
                }
                Notification::Fp(order) => {
                    assert_eq!(order.len(), 8);
                    assert_eq!(order, flow.war.fp);
                    assert!(order.windows(2).all(|p| p[0].1 >= p[1].1));
                    for (i, points) in order {
                        assert_eq!(points, scores[usize::from(i)]);
                    }
                }
                Notification::Result(v) => {
                    assert_eq!(room.war_points(), Some((scores, scores)));
                    assert!(result.replace(v).is_none() && flow.war.blocked());
                    assert_eq!(flow.war.result, result);
                    assert_eq!(
                        u32::from(v.finish_point),
                        scores[seat].min(u32::from(u8::MAX))
                    );
                    if recorded {
                        let p = flow.game_ui.data.progress.as_ref().unwrap();
                        assert_eq!(
                            p.experience,
                            before + v.original + v.avatar + v.premium + v.channel + v.member
                        );
                        assert_eq!(u32::from(p.skill_points), v.sp);
                    }
                }
                _ => {}
            }
        }
    }
    assert!(waiting && returned && !flow.war.joined());
    assert_eq!(wave, 10);
    if recorded {
        assert_eq!((deaths, revived, pickups), (4, 3, 10));
        assert_eq!(flow.game_ui.data.inventory.currency(0), balance);
        let p = flow.game_ui.data.progress.as_ref().unwrap();
        assert_eq!(flow.state.characters[0].level, p.level);
        assert_eq!(
            flow.game_ui.data.local_details().unwrap().experience,
            p.experience
        );
    }
    eprintln!("战场席位 {seat}，{wave} 波，击杀 {total}，积分 {scores:?}，已回城");
    Ok(scores)
}

/// 默认复测迟到的末席，也可设置 DNF_WARROOM_TRACE 回放 warroom_eight.py 采集的八份实测收包。
#[test]
fn warroom_eight_ten_waves() -> Result<()> {
    run_eight(false)
}

/// 触屏走同一份通知、角色和场景，不借用桌面端的键盘事件。
#[test]
fn warroom_touch_eight() -> Result<()> {
    run_eight(true)
}

/// 两种输入的回放分别指定文件，避免只检查其中一个视角。
fn run_eight(touch: bool) -> Result<()> {
    crate::town::mobile::configure_desktop();
    let mut assets = Assets::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    assets.touch_controls = touch;
    let mut font = Font::new(assets.font()?)?;
    let trace = std::env::var_os(if touch {
        "DNF_WARROOM_TOUCH_TRACE"
    } else {
        "DNF_WARROOM_TRACE"
    });
    let streams = match &trace {
        Some(file) => read_trace(Path::new(file))?,
        None => delayed_join(&assets)?,
    };
    let mut maps = None;
    let mut totals = None;
    for seat in (0..8).rev().take(if trace.is_some() { 8 } else { 1 }) {
        let mut flow = CharacterFlow::new(&mut assets, &mut font, None)?;
        flow.pad.enabled = touch;
        benchmark_room::mount_battle_assets(&mut assets)?;
        assets.mount("ui-resources.json")?;
        assets.mount("party-resources.json")?;
        GameUi::mount(&mut assets)?;
        flow.maps = maps.take();
        let scores = replay(
            &mut flow,
            &mut assets,
            &mut font,
            &streams,
            seat,
            trace.is_some(),
        )
        .with_context(|| format!("replaying war seat {seat}"))?;
        if let Some(first) = totals.replace(scores) {
            assert_eq!(first, scores);
        }
        maps = flow.maps.take();
    }
    Ok(())
}
