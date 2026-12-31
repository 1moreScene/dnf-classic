//! 以原房间镜头和 854×480 宽屏核对施法、打击、猛毒之血和觉醒爆炸。
use super::*;
use dnf_game::{
    attack::AttackInfo,
    character::{
        StateRequest,
        state::{CharacterState, JumpMode, JumpPhase},
    },
    collision::CollisionBox,
    combat::{
        character_hit::{HitCharacter, receive_initial_character_hit},
        damage::DamageRules,
    },
    random::SeededRandom,
};
use dnf_protocol::peer::HitPacket;

/// 从原物品确认 18 经 NUDP 到两份 15，重复投递不重复创建。第三次投掷须等第二次冷却完毕。
#[test]
fn fighter_brawler_double_throw_peer() -> Result<()> {
    double_throw_peer(false)?;
    double_throw_peer(true)
}

/// 频道逐笔确认或同帧返回时，观察席每个 18 后面只接受相应的 15 和精通 11。
fn double_throw_peer(batch: bool) -> Result<()> {
    use crate::dungeon::equipment::tests::{party_room, transfer};
    use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, THROW_MASTERY, USE_ITEM, UseItemPacket};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut assets = fighter_resources(&root)?;
    let (mut room, mut local) = party_room(&mut assets, 9, 1)?;
    let (mut peer, mut other) = party_room(&mut assets, 10, 1)?;
    for (a, remote) in [(&mut local, false), (&mut peer.others[0].active, true)] {
        let mut p = PlayerCharacter::load_job(
            &assets.pvf,
            1,
            a.player.runtime.position().map(|x| x as f32),
            0,
            0,
            60,
            3,
        )?;
        let id = [0x111, 9];
        p.runtime.network_identity = Some(id);
        p.runtime.controlling = !remote;
        p.runtime.physics.locally_controlled = !remote;
        p.objects.install_scene(id, remote, [].into());
        let mut learned = vec![[43, 1], [65, 1]];
        if batch {
            learned.push([177, 1]);
        }
        p.install_skills(&assets.pvf, &learned)?;
        p.update(0, &Default::default(), None)?;
        for (state, arguments) in [
            (CharacterState::Buff, vec![43]),
            (CharacterState::Standing, vec![]),
        ] {
            p.receive_state(&StateRequest {
                state,
                arguments,
                priority: 1,
                sent: true,
            })?;
        }
        a.player = p;
    }
    let mut times = Default::default();
    room.outgoing.clear();
    let cell = dnf_protocol::avatar::Cell { slot: 3, id: 6001 };
    let stamps = [1000, 1200];
    for at in stamps {
        local.player.sent_throw(cell, at);
    }
    for now in stamps {
        assert!(local.player.finish_throw(cell, now, true));
        room.used_stackable(&mut local, &assets.pvf, 6001, now, &mut times)?;
        if batch && now == stamps[0] {
            continue;
        }
        let mut out = std::mem::take(&mut room.outgoing);
        out.extend(local.player.objects.take_messages());
        let packets = transfer(0, out)?;
        let order = if batch {
            vec![USE_ITEM, CREATE_PASSIVE_OBJECT, THROW_MASTERY].repeat(2)
        } else {
            vec![USE_ITEM, CREATE_PASSIVE_OBJECT]
        };
        assert_eq!(packets.iter().map(|m| m.opcode).collect::<Vec<_>>(), order);
        for packet in packets {
            let op = packet.opcode;
            ensure!(
                peer.receive(9, packet, &mut other, &assets.pvf)?,
                "复投 {now} 消息 {op} 被拒绝"
            );
        }
    }
    let third = UseItemPacket {
        identity: [0x111, 9],
        item: 6001,
        time: 1300,
    };
    assert!(!peer.receive(9, third.message(), &mut other, &assets.pvf)?);
    assert_eq!(local.player.objects.instances.len(), 2);
    assert_eq!(peer.others[0].active.player.objects.instances.len(), 2);
    if batch {
        for p in [&local.player, &peer.others[0].active.player] {
            for disk in &p.objects.instances {
                assert_eq!(disk.attack.as_ref().unwrap().damage_bonus, 10);
            }
        }
        return Ok(());
    }
    // 与两枚飞盘共用席位时，21020 的两份运动块仍需各自登记和收回。
    use dnf_protocol::peer::{
        DESTROY_OBJECT, DestroyObjectPacket, ParticleMovement, PassiveObjectPacket,
    };
    start(&mut local.player, 65)?;
    let mut out = vec![];
    local.player.objects.publish_creations(0, &mut out)?;
    let batch = transfer(0, out)?;
    assert_eq!(batch.len(), 1);
    let packet = &batch[0];
    let ids = PassiveObjectPacket::<ParticleMovement>::decode_burst(&packet.body)?
        .into_iter()
        .map(|p| p.identity)
        .collect::<Vec<_>>();
    assert_eq!(ids.len(), 2);
    assert!(peer.receive(9, packet.clone(), &mut other, &assets.pvf)?);
    assert!(!peer.receive(9, packet.clone(), &mut other, &assets.pvf)?);
    let copy = &mut peer.others[0].active.player;
    assert_eq!(copy.objects.instances.len(), 4);
    // 观察席房间已经开始，18 按该席本地角色的房间时钟创建飞盘，不能把已创建物件倒拨到零。
    let begin = other
        .player
        .runtime
        .resources
        .now_ms
        .max(local.player.runtime.resources.now_ms);
    for now in (begin..=begin + 8500).step_by(20) {
        for p in [&mut local.player, &mut *copy] {
            p.objects.advance(now, p.runtime.position(), true)?;
        }
    }
    // 652530 的控制位在动画终点之前检查。等待 17 时，观察端不能自行撤走任一身份。
    let awaiting = |p: &PlayerCharacter| {
        p.objects
            .instances
            .iter()
            .filter(|o| o.definition.index == 21020 && !o.dead)
            .map(|o| o.local_identity())
            .collect::<Vec<_>>()
    };
    assert_eq!(awaiting(copy), ids);
    let mut out = vec![];
    local.player.objects.publish_removals(&mut out)?;
    let mut retired = vec![];
    for msg in transfer(0, out)? {
        if msg.opcode == DESTROY_OBJECT {
            let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
            if ids.contains(&id) {
                assert!(peer.receive(9, msg, &mut other, &assets.pvf)?);
                retired.push(id);
                assert_eq!(
                    awaiting(&peer.others[0].active.player),
                    ids[retired.len()..]
                );
            }
        }
    }
    assert_eq!(retired, ids);
    assert!(
        peer.others[0]
            .active
            .player
            .objects
            .instances
            .iter()
            .filter(|o| o.definition.index == 21020)
            .all(|o| o.dead)
    );
    Ok(())
}

/// 仅在实际 ATK 与受体 CHR 的受击框相交时提交一次 13。受体只参与判定，不额外加入渲染队列。
fn contact(
    p: &mut PlayerCharacter,
    t: &mut PlayerCharacter,
    rules: &DamageRules,
    right: bool,
) -> Result<bool> {
    for b in p.runtime.resources.motions.current_attack_boxes() {
        let a = CollisionBox::from_bounds(b).in_world(p.runtime.position(), right);
        let bounds = t
            .runtime
            .resources
            .motions
            .current_frame()
            .context("missing fighter body")?
            .damage_boxes
            .clone();
        t.runtime.physics.axes[0].position = a.center()[0] as f32;
        for b in bounds {
            let Some(hit) =
                a.intersection(CollisionBox::from_bounds(b).in_world(t.runtime.position(), !right))
            else {
                continue;
            };
            let [x, y, z] = hit.origin;
            let [w, d, h] = hit.size;
            let packet = HitPacket {
                attacker: p.runtime.network_identity.unwrap(),
                target: t.runtime.network_identity.unwrap(),
                contact_x_bits: x.to_bits(),
                contact_remaining: [y as i16, z as i16, w as i16, d as i16, h as i16],
                stuck: false,
                random_seed: 123,
            };
            return Ok(receive_initial_character_hit(&packet, p, t, rules)?.received);
        }
    }
    Ok(false)
}

/// 同一快捷栏按键触发死亡毒雾和引爆，受击被动通过真实 946D55 回调发射。
fn start(p: &mut PlayerCharacter, skill: u8) -> Result<()> {
    if skill == 64 {
        p.runtime.physics.axes[2].position = 160.;
        p.receive_state(&StateRequest {
            state: CharacterState::Jump,
            arguments: JumpPhase::Airborne.arguments(JumpMode::Normal, 0),
            priority: 1,
            sent: false,
        })?;
    } else if skill == 65 {
        p.runtime.damage.clock = || 0;
        p.runtime.damage.random.borrow_mut().seed = (0..)
            .find(|&seed| SeededRandom { seed }.next_value() % 1000 == 100)
            .unwrap();
        let mut atk = AttackInfo::default();
        atk.absolute_damage = 1;
        p.receive_hit_appendages(&atk, false)?;
    }
    Ok(())
}

/// 三档画质独立测量 PTL。保存所有阶段整帧、差分像素和生成物计数，逐帧比对正式局部重绘。
#[test]
fn fighter_brawler_render_stages() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = root.join("artifacts/fighter-brawler/render");
    std::fs::create_dir_all(&out)?;
    let mut assets = fighter_resources(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let rules = DamageRules::load(&assets.pvf)?;
    let mut rows = vec![];
    for (skill, times) in [
        (38u8, [20, 320, 520, 61000]),
        (43, [20, 300, 520, 11000]),
        (44, [20, 560, 820, 2400]),
        // 前三帧共 650ms，主体和两条网层都保持图号零。后两次采样分别覆盖出网与收网。
        (52, [20, 800, 1220, 2600]),
        (60, [20, 320, 600, 2000]),
        (75, [20, 240, 440, 2400]),
        (65, [20, 500, 7600, 8500]),
        (76, [20, 1200, 4200, 5000]),
        (77, [20, 900, 6200, 12000]),
        (64, [20, 1640, 2300, 8000]),
        (64, [20, 6000, 6700, 10000]),
    ] {
        // 分别在烟雾刚生效和完整的大烟图层形成后按第二次技能键。
        let late = skill == 64 && times[1] == 6000;
        let ignite = if late { 6220 } else { 1820 };
        for right in [false, true] {
            for quality in 0..=if matches!(skill, 60 | 64 | 65) { 2 } else { 0 } {
                let (mut room, mut actor) = setup_job(&mut assets, skill, right, 3)?;
                let p = &mut actor.player;
                p.particles.quality = quality;
                p.runtime.skill_input.entries.fill(None);
                p.runtime.skill_input.entries[0] = Some(skill.into());
                p.skill_environment
                    .inventory
                    .observe(&dnf_protocol::inventory::Item {
                        slot: 73,
                        id: 3037,
                        additional: 50,
                        ..Default::default()
                    });
                let pos = p.runtime.position();
                let mut target =
                    PlayerCharacter::load_job(&assets.pvf, 1, pos.map(|n| n as f32), 0, 0, 60, 3)?;
                target.runtime.network_identity = Some([0x111, 77]);
                target.update(0, &Default::default(), None)?;
                let mut touched = false;
                let mut canvas = Canvas::desktop()?;
                assert_eq!((canvas.width, canvas.height), (854, 480));
                let mut input = BindingInputContext::default();
                let mut peaks = [0; 3];
                let mut visible = 0;
                for now in (0..=times[3]).step_by(20) {
                    let p = &mut actor.player;
                    if now == 20 {
                        start(p, skill)?;
                    }
                    input.primary.set_key(
                        p.skill_environment.bindings.shortcuts[0],
                        skill != 65 && (now == 20 || skill == 64 && now == ignite),
                    );
                    let held =
                        p.skill_environment
                            .bindings
                            .sample(&mut input, &mut p.runtime, true);
                    p.update(now, &held, Some(room.world.collision_map()))?;
                    p.apply_local_notifications()?;
                    if matches!(skill, 52 | 60 | 75) && !touched {
                        touched = contact(p, &mut target, &rules, right)?;
                    }
                    p.advance_particles(&assets.pvf)?;
                    let counts = [
                        p.objects.instances.len(),
                        p.particles.particles.len(),
                        p.objects.effects.len(),
                    ];
                    // 20ms 起手，700ms 投掷后每 640ms 一捶。第五枚在 3440ms 出生，七帧各 120ms。
                    if skill == 76 && now == 4200 {
                        ensure!(
                            counts[0] == 1 && p.objects.instances[0].definition.index == 21028,
                            "末枚毒雷提前消失或重复 {counts:?}"
                        );
                    }
                    if skill == 77 && now == 6200 {
                        ensure!(
                            p.runtime.action.state == CharacterState::from_native(46),
                            "街头风暴提前结束"
                        );
                    }
                    for i in 0..3 {
                        peaks[i] = peaks[i].max(counts[i]);
                    }
                    let Some(index) = times.iter().position(|&t| t == now) else {
                        continue;
                    };
                    let phase = ["start", "active", "end", "clean"][index];
                    let side = if right { "right" } else { "left" };
                    let prefix = if late { "mist-" } else { "" };
                    let file = format!("{prefix}{skill}-{side}-{quality}-{phase}.png");
                    if skill == 64 && index == 2 {
                        ensure!(
                            p.objects
                                .instances
                                .iter()
                                .any(|o| o.definition.index == 21019),
                            "缺少毒雾爆点 {file}"
                        );
                    }
                    let pixels = difference(
                        &mut room,
                        &mut actor,
                        &mut assets,
                        &mut font,
                        &mut canvas,
                        &out.join(&file),
                    )?;
                    if index < 3 {
                        visible += pixels;
                    }
                    if skill == 76 && now == 4200 {
                        ensure!(pixels > 0, "末枚毒雷缺少画面");
                    }
                    rows.push(serde_json::json!({"skill":skill,"right":right,"quality":quality,"phase":phase,"time":now,
                        "file":file,"pixels":pixels,"counts":counts,"peaks":peaks,"hit":touched,"late":late}));
                    if index == 3 {
                        ensure!(
                            counts == [0; 3] && pixels == 0,
                            "{file} 残留 {counts:?} {pixels}"
                        );
                    }
                }
                ensure!(visible > 0, "技能 {skill} 无可见差分");
                if matches!(skill, 52 | 60 | 75) {
                    ensure!(touched, "技能 {skill} 无碰撞");
                }
                if matches!(skill, 60 | 64 | 65 | 76 | 77) {
                    ensure!(peaks[0] > 0, "技能 {skill} 无物件");
                }
                if skill == 60 {
                    ensure!(peaks[1] > 0, "砖袭缺粒子");
                }
            }
        }
    }
    std::fs::write(out.join("frames.json"), serde_json::to_vec_pretty(&rows)?)?;
    Ok(())
}
