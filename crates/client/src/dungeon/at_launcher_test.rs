//! 真实副本两个席位、逐消息接收及队友视角宽屏回放。物件与角色由各自的 05 推进。
use super::*;
use crate::{canvas::Canvas, font::Font, town::mobile};
use dnf_game::character::{attribute_record::AttributeRecord, movement::MovementDirection};
use dnf_protocol::{
    dungeon::Notification,
    party::Party,
    peer::{
        CHANGE_SKILL_EFFECT, CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, PassiveObjectHeader, SET_STATE,
        SkillEffectPacket, passive_network,
    },
    player::{CharacterStats, PlayerData},
};
use std::{path::Path, time::Instant};

#[path = "at_launcher/at_launcher_grenade_test.rs"]
mod at_launcher_grenade;
#[path = "at_launcher/at_launcher_laser_test.rs"]
mod at_launcher_laser;
#[path = "at_launcher/launcher_heavy_test.rs"]
mod launcher_heavy;
#[path = "at_launcher/apc_test.rs"]
mod ancient_apc;

/// 未优化的组队回放同时持有多份角色和 APC 房间。只预留测试栈，不改变游戏线程。
fn delivery(run: fn() -> Result<()>) -> Result<()> {
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(run)?
        .join()
        .unwrap_or_else(|error| std::panic::resume_unwind(error))
}

/// 施放者和观察者使用同版挂载清单。手炮 32257 对应手炮子类型 3。
fn sources() -> Result<(Assets, Font)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for name in [
        "gunner-skill",
        "gunner-launcher",
        "at_launcher",
        "ghost",
        "common-skill",
        "character-action",
        "dungeon-noirpera-apc",
        "dungeon-monster-actions",
        "dungeon-monster-objects",
        "dungeon-monsters",
        "dungeon-death-actions",
        "equipment-effect",
    ] {
        assets.mount(&format!("{name}-resources.json"))?;
    }
    let font = Font::new(assets.font()?)?;
    Ok((assets, font))
}

/// 复用正式的双席装配、角色注册、进入房间和战斗位置初始化。
fn setup(
    assets: &mut Assets,
    seat: u8,
    skill: i32,
) -> Result<(DungeonScene, ActiveCharacter, ActiveCharacter, u16, [u16; 2])> {
    setup_job(assets, seat, skill, 5)
}

/// 男、女枪炮共用队伍与场景，分别用职业原始 CHR、外观和技能表。
fn setup_job(
    assets: &mut Assets,
    seat: u8,
    skill: i32,
    job: u8,
) -> Result<(DungeonScene, ActiveCharacter, ActiveCharacter, u16, [u16; 2])> {
    assets.reset_replay_particles();
    let (mut room, local) =
        benchmark_room::setup_monsters(assets, 0, 0, benchmark_room::LORIEN)?;
    let sender = 11;
    let mut members = [None; 4];
    members[usize::from(seat)] = Some(sender);
    members[usize::from(1 - seat)] = Some(local.actor_id);
    let party = Party {
        id: 1,
        title: 0,
        capacity: 4,
        members,
        leader: 0,
    };
    let mut ch = room.view.character.clone();
    ch.level = 60;
    ch.job = job;
    ch.growth = 0x12;
    ch.appearance = dnf_protocol::default_appearance(job)?;
    let gun = ch
        .appearance
        .iter_mut()
        .find(|s| s.slot == 9)
        .context("gun missing")?;
    let weapon = 32257;
    gun.look = weapon;
    gun.item = gun.look;
    let mut details = benchmark_room::swordman_details(assets, sender, 60)?;
    let (_, doc) = dnf_pvf::character::Document::for_job(&assets.pvf, job)?;
    details.stats =
        CharacterStats::new(AttributeRecord::for_level(&doc, 60, ch.grow_type())?.wire(100))?;
    details.skills = if job == 5 {
        vec![[39, 5], [75, 5], [97, 1]]
    } else {
        vec![[12, 5], [39, 5], [40, 5], [75, 5]]
    };
    if job == 5 && matches!(skill, 39 | 71) {
        details.skills.extend([[41, 1], [62, 5], [71, 5], [93, 5]]);
    }
    if skill == 45 || job == 2 && matches!(skill, 36 | 73) {
        details.skills.push([skill as u8, 5]);
    }
    details.equipment[0].id = weapon;
    details.equipment[0].look = weapon;
    details.equipment[0].durability = 1;
    let mut actor = ActiveCharacter::enter(assets.equipment()?, &assets.pvf, &ch, &details, 0)?;
    let data = PlayerData {
        details: vec![details],
        ..Default::default()
    };
    room.install_party(
        assets,
        Some(party),
        local.actor_id,
        &[(sender, ch)].into(),
        &data,
        0,
    )?;
    room.await_finish()?;
    room.confirm(
        assets,
        &MapCatalog::load(&assets.pvf)?,
        &Notification::FinishLoading.frame()?,
        0,
    )?;
    let right = seat == 0;
    let mut pos = room.world.ground_position([300, 340]);
    pos[0] = room.world.collision_map().columns() as i32 * 8;
    room.world.follow_world(pos);
    let peer = &mut room.others[0].active.player;
    let id = peer.runtime.network_identity.context("missing peer")?;
    let p = &mut actor.player;
    p.runtime.network_identity = Some(id);
    p.runtime.controlling = true;
    p.runtime.physics.locally_controlled = true;
    p.objects.install_scene(id, false, [].into());
    for a in [&mut *p, peer] {
        // 退场时由角色的粒子场发射 PTL，两席保留各自的随机流，仅固定毫秒输入。
        a.runtime.damage.clock = assets.particle_random.clock;
        a.runtime.resources.facing = if right {
            MovementDirection::Right
        } else {
            MovementDirection::Left
        };
        assert!(
            a.runtime
                .teleport(room.world.collision_map(), [pos[0], pos[1], 0])
        );
        a.particles.quality = 2;
    }
    p.runtime.skill_input.entries[0] = Some(skill);
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 5,
            ..Default::default()
        });
    Ok((room, local, actor, sender, id))
}

/// 两端都进入洛兰空场，右向由队长施放，左向由队员施放，独立接收者保持本机相机。
fn replay(assets: &mut Assets, font: &mut Font, seat: u8, mobile: bool) -> Result<()> {
    let canvas = || {
        if mobile {
            Canvas::mobile()
        } else {
            Canvas::desktop()
        }
    };
    if mobile {
        assert_eq!(mobile::configure(2400, 1080), 1067);
    }
    let mut pad = crate::touch_pad::Pad::default();
    assets.touch_controls = mobile;
    if mobile {
        assets.mount("skill-quickslot-resources.json")?;
        for name in ["game-ui", "town-area", "job", "counted-gauge"] {
            assets.mount(&format!("{name}-resources.json"))?;
        }
    }
    let mut retained = canvas()?;
    let width = if mobile { 1067 } else { 854 };
    assert_eq!([retained.width, retained.height], [width, 480]);
    let (mut room, mut local, mut actor, sender, id) = setup(assets, seat, 97)?;
    let right = seat == 0;
    let (mut caster, _) = benchmark_room::setup_monsters(assets, 0, 0, benchmark_room::LORIEN)?;
    caster.view = ActorView::prepare(assets, &mut actor.player, room.others[0].view.character.clone())?;
    let mut own_retained = canvas()?;
    let mut local_glow = false;
    let mut keys = BindingInputContext::default();
    let mut out = vec![];
    let mut main = None;
    let mut effects = vec![];
    let mut marks = std::collections::BTreeSet::new();
    let mut created = None;
    let mut destroys = 0;
    let mut frames = vec![];
    let dir = std::env::var_os("DNF_AT_LAUNCHER_FRAMES").map(std::path::PathBuf::from);
    if let Some(d) = &dir {
        std::fs::create_dir_all(d)?;
    }
    for t in (0..=10000).step_by(20) {
        let p = &mut actor.player;
        let map = room.world.collision_map();
        local.player.update(t, &Default::default(), Some(map))?;
        room.others[0]
            .active
            .player
            .update(t, &Default::default(), Some(map))?;
        let b = &mut p.skill_environment.bindings;
        keys.primary.set_key(b.shortcuts[0], t == 20);
        keys.primary.set_key(
            b.keys[&5].key,
            main.is_some_and(|s| t > s && (t - s) % 80 == 0 && t - s <= 2000),
        );
        let held = b.sample(&mut keys, &mut p.runtime, true);
        p.update(t, &held, Some(map))?;
        p.apply_notifications(Some(&mut out))?;
        p.objects.publish_creations(seat, &mut out)?;
        out.extend(p.objects.take_messages());
        p.objects.publish_removals(&mut out)?;
        for e in out.drain(..) {
            let op = e.opcode;
            if op == CREATE_PASSIVE_OBJECT {
                let h = PassiveObjectHeader::decode(&e.body)?;
                assert_eq!(h.index, 22270);
                assert_eq!(h.owner, Some(id));
                assert_eq!(h.identity[0], passive_network(seat));
                assert!(created.replace(h.identity).is_none());
            } else if op == CHANGE_SKILL_EFFECT {
                let n = SkillEffectPacket::<0>::decode_body(&e.body)?;
                assert_eq!(Some(n.identity), created);
                effects.push(n.skill);
            } else if op == DESTROY_OBJECT {
                destroys += 1;
            }
            let ok = room.receive(sender, e.clone(), &mut local, &assets.pvf)?;
            if matches!(
                op,
                SET_STATE | CREATE_PASSIVE_OBJECT | CHANGE_SKILL_EFFECT | DESTROY_OBJECT
            ) {
                assert!(ok, "message {op:x} at {t}");
            }
            let object_state = op == SET_STATE
                && dnf_protocol::peer::SetStatePacket::decode_body(&e.body)?.network_id == passive_network(seat);
            if object_state || matches!(op, CREATE_PASSIVE_OBJECT | CHANGE_SKILL_EFFECT) {
                assert!(!room.receive(sender, e, &mut local, &assets.pvf)?);
            }
        }
        p.advance_particles(&assets.pvf)?;
        let remote = &mut room.others[0].active.player;
        remote.advance_particles(&assets.pvf)?;
        assert!(remote.objects.take_messages().is_empty());
        let mut layers = 0;
        let phase = if let Some(o) = p.objects.instances.iter().find(|o| !o.dead) {
            let other = remote
                .objects
                .instances
                .iter()
                .find(|v| v.network_identity() == created && !v.dead)
                .context("remote missing")?;
            assert_eq!(
                (other.received_state, other.position(), other.motion.right),
                (o.received_state, o.position(), right)
            );
            assert!(other.ancient_background().is_empty());
            local_glow |= o.ancient_background().len() == 2;
            layers = other.attached.len();
            match o.received_state {
                Some(2) => "pole",
                Some(3) if o.attack_enabled => "appear",
                Some(4) if o.attack_enabled => "sub",
                Some(5) if o.attack_enabled => {
                    let age = t - *main.get_or_insert(t);
                    if effects.contains(&3) && age > 2000 {
                        "full"
                    } else if age > 60 {
                        "main"
                    } else {
                        continue;
                    }
                }
                Some(6) => "finish",
                _ => continue,
            }
        } else if destroys == 1 && !remote.objects.effects.is_empty() {
            "vanish"
        } else if t == 10000 {
            "clear"
        } else {
            continue;
        };
        if !marks.insert(phase) {
            continue;
        }
        let mut scene = room.scene(assets, font, &local)?;
        let start = Instant::now();
        retained.begin_frame();
        scene.render_frame(assets, font, &mut retained)?;
        retained.finish_frame();
        let elapsed = start.elapsed().as_micros();
        let mut full = canvas()?;
        scene.render(assets, font, &mut full)?;
        assert!(
            retained.pixels == full.pixels,
            "retained {phase} {width} at {t}"
        );
        for x in [0, width - 1] {
            assert!(
                full.pixels
                    .chunks_exact(width)
                    .any(|row| row[x] != full.pixels[x]),
                "missing edge {x}"
            );
        }
        if let Some(d) = &dir {
            full.save(&d.join(format!("97-{width}-{seat}-{phase}.png")))?;
        }
        let [cx, cy, _] = actor.player.camera_position();
        caster.world.follow_world([cx,cy]);
        let mut own = caster.scene(assets, font, &actor)?;
        if mobile {
            own.mobile_wide = true;
            own.hud_layout.first = own.states.len();
            pad.enabled = true;
            pad.prepare(&own, Some(crate::touch_pad::Mode::Battle(5)), false, 5);
            pad.reserve_status_space(&mut own);
            crate::game_ui::CNRDBaseInterface::default().build(
                &mut own, assets, font, &Default::default(), None, false,
            )?;
            own.hud_layout.end = own.states.len();
            let (order, geometry) = pad.ring_layout();
            pad.rings.sync(&mut actor.player, true, order, geometry);
            pad.sync_context(&own, &mut actor.player, true);
            let slot = pad.rings.groups()[0].slots[0].as_ref().context("97 missing")?;
            assert_eq!(slot.id, 97);
            if matches!(phase, "main" | "full" | "clear") {
                assert_eq!(slot.reason.is_none(), phase != "clear");
                assert!(slot.remaining_ms > 0);
            }
            own.touch_pad = pad.overlay()?;
            assert!(own.touch_pad.is_some());
        }
        let started = Instant::now();
        own_retained.begin_frame();
        own.render_frame(assets, font, &mut own_retained)?;
        own_retained.finish_frame();
        let own_elapsed = started.elapsed().as_micros();
        let mut reference = canvas()?;
        own.render(assets, font, &mut reference)?;
        assert!(own_retained.pixels == reference.pixels, "caster {phase} {width} at {t}");
        if let Some(d) = &dir {
            reference.save(&d.join(format!("97-{width}-{seat}-{phase}-caster.png")))?;
        }
        frames.push(serde_json::json!({"phase":phase,"t":t,"layers":layers,
            "render_us":elapsed,"caster_us":own_elapsed,"camera":[cx,cy]}));
    }
    if let Some(d) = &dir {
        std::fs::write(
            d.join(format!("97-{width}-{seat}.json")),
            serde_json::to_vec_pretty(&frames)?,
        )?;
    }
    assert_eq!(effects, [1, 2, 3, 0]);
    assert_eq!(destroys, 1);
    assert_eq!(marks.len(), 8, "{marks:?}");
    assert!(local_glow);
    for a in [&actor.player, &room.others[0].active.player] {
        assert!(a.objects.instances.is_empty() && a.objects.effects.is_empty());
        assert!(dnf_game::character::grab::Grab::eligible(&a.runtime));
    }
    Ok(())
}

/// 将同一施放的队友画面按 854 和 1067 列分别全绘、局部重绘，比较每个像素。
#[test]
fn at_launcher_party_render() -> Result<()> {
    delivery(render_seats)
}

/// 只在同一线程内切换画布和视口，避免手机逻辑宽度跨帧变化。
fn render_seats() -> Result<()> {
    let (mut assets, mut font) = sources()?;
    for mobile in [false, true] {
        for seat in 0..=1 {
            replay(&mut assets, &mut font, seat, mobile)?;
        }
    }
    Ok(())
}
