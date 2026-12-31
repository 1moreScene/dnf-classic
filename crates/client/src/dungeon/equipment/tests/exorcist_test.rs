//! 洛兰两席重放驱魔师。技能环、直接技能键和摇杆互不抢占触点，武器和物件来自原装备与 15h。
#[path = "exorcist/exchange_test.rs"]
mod exchange;
use super::*;
use crate::{canvas::Canvas, touch_pad::Fingers};
use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, SET_STATE, SetStatePacket};

/// 双席共用真实职业属性和五种武器，空手则清除第九槽。
fn exorcist(a: &Assets, seat: u16, item: u32) -> Result<(Character, CharacterDetails)> {
    let (mut role, mut details) = priest_common::priest(a, seat, item, 50)?;
    if seat == 9 {
        role.growth = 0x13;
        details.skills.push([66, 1]);
        let (_, doc) = dnf_pvf::character::Document::for_job(&a.pvf, 4)?;
        details.stats = CharacterStats::new(AttributeRecord::for_level(&doc, 60, 3)?.wire(100))?;
    }
    Ok((role, details))
}

/// 在实际屏幕宽度按物件锚点核对整帧、增量和裁剪三种输出。
fn render(
    room: &DungeonScene,
    owner: &ActiveCharacter,
    a: &mut Assets,
    font: &mut Font,
    retained: &mut Canvas,
    phase: &str,
) -> Result<()> {
    let mut scene = room.scene(a, font, owner)?;
    // 4A74D2 按地面高度投影。扑击过程中，只有主体随朝向和高度改变。
    if phase == "field-69-jump" {
        let o = owner
            .player
            .objects
            .instances
            .iter()
            .find(|o| o.definition.index == 24019)
            .unwrap();
        let [x, y, z] = o.position();
        assert!(z > 0);
        let floor = room.world.screen_position([x, y, 0], Layer::Normal);
        let mut count = 0;
        for (i, control) in scene.document().controls.iter().enumerate() {
            if control
                .strings
                .first()
                .is_some_and(|p| p.contains("hyunmoofloor"))
            {
                assert_eq!(scene.states[i].position, floor);
                assert!(!scene.mirrored_animations.contains(&i));
                count += 1;
            }
        }
        assert_eq!(count, 2);
    }
    let mut full = if a.touch_controls {
        Canvas::mobile()?
    } else {
        Canvas::desktop()?
    };
    assert_eq!(
        (full.width, full.height),
        (if a.touch_controls { 1067 } else { 854 }, 480)
    );
    // 只计实际渲染路径，区域对照、PNG 编码和写盘都在取样之后。
    let start = std::time::Instant::now();
    scene.render(a, font, &mut full)?;
    let full_time = start.elapsed();
    let start = std::time::Instant::now();
    retained.begin_frame();
    scene.render_frame(a, font, retained)?;
    retained.finish_frame();
    let retained_time = start.elapsed();
    if full.pixels != retained.pixels {
        let count = full
            .pixels
            .iter()
            .zip(&retained.pixels)
            .filter(|(a, b)| a != b)
            .count();
        anyhow::bail!("增量绘制 {phase} 与整帧相差 {count} 像素");
    }
    let pos = owner
        .player
        .objects
        .instances
        .iter()
        .find(|o| {
            matches!(
                o.definition.index,
                24009 | 24010 | 24011 | 24014 | 24019 | 24020 | 24030 | 24033 | 24034
            )
        })
        .map_or_else(|| owner.player.runtime.position(), |o| o.position());
    let [x, y] = room.world.screen_position(pos, Layer::Normal);
    let left = (x - 135).clamp(
        -full.ime_origin_x(),
        full.width as i32 - full.ime_origin_x() - 270,
    );
    crate::dungeon::wide_effects_test::check_region(
        &mut scene,
        a,
        font,
        &full,
        [left, (y - 170).clamp(0, 240), 270, 240],
    )?;
    if let Some(dir) = std::env::var_os("DNF_EXORCIST_FRAMES") {
        let root = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&root)?;
        use std::io::Write;
        let mut timings = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(root.join("render-us.tsv"))?;
        writeln!(
            timings,
            "{}\t{}\t{}\t{}\t{}",
            full.width,
            owner.player.getWeaponSubType(),
            phase,
            full_time.as_micros(),
            retained_time.as_micros()
        )?;
        full.save(&root.join(format!(
            "{}-{}-{phase}.png",
            full.width,
            owner.player.getWeaponSubType()
        )))?;
    }
    Ok(())
}

/// 与正式角色入口共用先行组，资源重包去重后仍应按真实目录取武器、投射物及附层。
fn exorcist_assets() -> Result<Assets> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut a = Assets::open(&root)?;
    for name in [
        "equipment-apc",
        "career",
        "character-effects",
        "priest_common",
        "priest_monk",
        "priest_area",
        "at_mechanic",
        "at_spitfire",
        "bloodcolumn",
        "striker-skill",
        "dungeon-noirpera-apc",
        "passive-special",
        "exorcist",
        "job",
        "throw",
        "dungeon-monster-objects",
        "grappler",
        "common-skill",
        "character-action",
        "skill-quickslot",
        "personalcast",
    ] {
        a.mount(&format!("{name}-resources.json"))?;
    }
    Ok(a)
}

/// 手机上划长按和独立技能键的提前松开、系统取消均走绑定层。控制席经可靠队列重复投递，远端只建一次武器。
#[test]
fn exorcist_party_weapon_touch() -> Result<()> {
    let mut a = exorcist_assets()?;
    let mut font = Font::new(a.font()?)?;
    for mobile in [false, true] {
        for (i, item) in [35001, 35300, 35600, 35900, 36200, 0]
            .into_iter()
            .enumerate()
        {
            let instance = if item == 0 {
                dnf_protocol::default_weapon(4)?
            } else {
                item
            };
            // 空槽和真实十字架的角色子类均为零，另用装备编号区分两次采样。
            let sample = |stage: &str| format!("throw-{item}-{stage}");
            a.touch_controls = mobile;
            let mut retained = if mobile {
                crate::town::mobile::configure(2400, 1080);
                Canvas::mobile()?
            } else {
                Canvas::desktop()?
            };
            let load = |a: &Assets, seat| exorcist(a, seat, item);
            let (mut room, mut owner) = party_with_loadout(&mut a, 9, 1, load)?;
            let (mut peer, mut other) = party_with_loadout(&mut a, 10, 1, load)?;
            let role = load(&a, 9)?.0;
            room.view = ActorView::prepare(&mut a, &mut owner.player, role)?;
            for (scene, local) in [(&mut room, &mut owner), (&mut peer, &mut other)] {
                let [x, y] = scene.world.ground_position([420, 340]);
                scene.world.follow_world([x, y]);
                for c in [&mut *local, &mut scene.others[0].active] {
                    let dx = if c.actor_id == 9 { 0 } else { 64 };
                    assert!(
                        c.player
                            .runtime
                            .teleport(scene.world.collision_map(), [x + dx, y, 0])
                    );
                    if c.actor_id == 9 {
                        assert_eq!(c.player.getWeaponSubType(), (i % 5) as i32);
                        c.player.runtime.resources.facing = if mobile {
                            MovementDirection::Left
                        } else {
                            MovementDirection::Right
                        };
                    }
                }
                scene.update_auras(local, &a.pvf, 100)?;
            }
            owner.player.update(110, &Default::default(), None)?;
            owner.player.apply_local_notifications()?;
            let mut touch = Fingers::for_job(!mobile, 4);
            if !owner.player.runtime.skill_input.entries.contains(&Some(50)) {
                owner.player.runtime.skill_input.entries[0] = Some(50);
            }
            touch.sync(&mut owner.player, 50);
            touch.skill(true, false);
            let mut out = vec![];
            let mut states = vec![];
            let mut released = false;
            let mut created = 0;
            let mut deadlines = [0; 2];
            for now in (120..=5000).step_by(10) {
                let p = &mut owner.player;
                if !released && now >= if mobile { 1600 } else { 200 } {
                    touch.skill(false, i == 2);
                    released = true;
                }
                touch.sync(p, 50);
                let stick = match now {
                    120 => Some(if mobile { -60 } else { 60 }),
                    240 => Some(0),
                    _ => None,
                };
                let devices = touch.sample(p, stick, None);
                let held = p
                    .skill_environment
                    .bindings
                    .sample(devices, &mut p.runtime, true);
                p.runtime
                    .set_stick(touch.stick.filter(|_| !held.is_empty()));
                p.update(now, &held, None)?;
                p.apply_notifications(Some(&mut out))?;
                p.objects.advance(now, p.runtime.position(), true)?;
                p.objects.publish_creations(0, &mut out)?;
                if now == 120 {
                    render(
                        &room,
                        &owner,
                        &mut a,
                        &mut font,
                        &mut retained,
                        &sample("begin"),
                    )?;
                }
                if !out.is_empty() {
                    let messages = priest_common::udp(std::mem::take(&mut out))?;
                    other.player.runtime.resources.now_ms = now;
                    for msg in messages {
                        if msg.opcode == SET_STATE {
                            states.push(SetStatePacket::decode_body(&msg.body)?.arguments);
                        }
                        if msg.opcode == CREATE_PASSIVE_OBJECT {
                            use dnf_protocol::peer::{ParticleMovement, PassiveObjectPacket};
                            let packet = PassiveObjectPacket::<ParticleMovement>::decode_particle(
                                &msg.body,
                            )?;
                            assert_eq!(packet.index, 24014);
                            assert_eq!(packet.data.len(), 12);
                            assert_eq!(&packet.data[6..10], &instance.to_le_bytes());
                            if item == 0 {
                                assert_eq!(&packet.data[10..], &[0, 0]);
                            }
                            let flight =
                                i32::from(u16::from_le_bytes(packet.data[0..2].try_into()?));
                            let stay = i32::from(u16::from_le_bytes(packet.data[2..4].try_into()?));
                            deadlines = [now + flight, now + flight + stay];
                            created += 1;
                        }
                        let opcode = msg.opcode;
                        assert!(
                            peer.receive(9, msg, &mut other, &a.pvf)?,
                            "{item} at {now} opcode {opcode}"
                        );
                    }
                }
                if created > 0 {
                    render(
                        &room,
                        &owner,
                        &mut a,
                        &mut font,
                        &mut retained,
                        &sample("flight"),
                    )?;
                    break;
                }
            }
            assert_eq!(created, 1, "{item} {states:?}");
            assert!(states.contains(&vec![0]));
            assert_eq!(states.contains(&vec![2]), mobile, "{item} {states:?}");
            let local = owner
                .player
                .objects
                .instances
                .iter()
                .find(|o| o.definition.index == 24014)
                .context("missing local weapon")?;
            let remote = &peer.others[0].active.player.objects.instances;
            assert_eq!(remote.len(), 1);
            assert_eq!(remote[0].network_identity(), local.network_identity());
            assert_eq!(
                local.thrown_weapon().map(|v| (v.0, v.3)),
                Some((instance, i % 5))
            );
            assert_eq!(remote[0].thrown_weapon(), local.thrown_weapon());
            assert_eq!(remote[0].position(), local.position());
            assert_eq!(remote[0].body_scale(), local.body_scale());
            assert_eq!(
                remote[0].attack.as_ref().unwrap().damage_bonus,
                local.attack.as_ref().unwrap().damage_bonus
            );
            // 飞行、原地和消失共用物件时钟。两端读 15 的两个期限，不能按施术者是否站立判断。
            let mut next = owner.player.runtime.resources.now_ms;
            for (t, phase, enabled) in [(deadlines[0], "stay", true), (deadlines[1], "end", false)]
            {
                while next < t {
                    next = (next + 16).min(t);
                    let source = &mut owner.player;
                    source.update(next, &Default::default(), None)?;
                    source.apply_local_notifications()?;
                    for c in [source, &mut peer.others[0].active.player] {
                        c.objects.advance(next, c.runtime.position(), true)?;
                    }
                }
                let local = owner
                    .player
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.definition.index == 24014 && !o.dead)
                    .context("local throw phase")?;
                let remote = peer.others[0]
                    .active
                    .player
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.definition.index == 24014 && !o.dead)
                    .context("remote throw phase")?;
                assert_eq!(local.attack_enabled, enabled, "{item} {phase}");
                assert_eq!(remote.attack_enabled, enabled);
                assert_eq!(local.position(), remote.position());
                assert_eq!(local.thrown_weapon(), remote.thrown_weapon());
                assert_eq!(local.thrown_weapon().is_some(), enabled);
                render(
                    &room,
                    &owner,
                    &mut a,
                    &mut font,
                    &mut retained,
                    &sample(phase),
                )?;
            }
            // 空手的消失动作首帧能与原地阶段像素相同。两端都以正式的 17h 作为完全消失的依据。
            let mut removed = vec![];
            for _ in 0..200 {
                next += 16;
                for c in [&mut owner.player, &mut peer.others[0].active.player] {
                    c.objects.advance(next, c.runtime.position(), true)?;
                }
                owner.player.objects.publish_removals(&mut removed)?;
                if !removed.is_empty() {
                    break;
                }
            }
            assert_eq!(removed.len(), 1);
            other.player.runtime.resources.now_ms = next;
            for msg in priest_common::udp(removed)? {
                assert_eq!(msg.opcode, dnf_protocol::peer::DESTROY_OBJECT);
                assert!(peer.receive(9, msg, &mut other, &a.pvf)?);
            }
            for c in [&owner.player, &peer.others[0].active.player] {
                assert!(
                    !c.objects
                        .instances
                        .iter()
                        .any(|o| !o.dead && o.definition.index == 24014)
                );
            }
            render(
                &room,
                &owner,
                &mut a,
                &mut font,
                &mut retained,
                &sample("gone"),
            )?;
        }
    }
    Ok(())
}

#[path = "exorcist/aura_test.rs"]
mod aura;
#[path = "exorcist/fields_test.rs"]
mod fields;
#[path = "exorcist/magic_test.rs"]
mod magic;
#[path = "exorcist/strike_test.rs"]
mod strike;

#[path = "exorcist/physical_test.rs"]
mod physical;

/// 真实快捷键发出阶段三后在第九槽换装，分别让穿戴详情先到、后到及发射后再换一次。
#[test]
fn exorcist_party_throw_exchange() -> Result<()> {
    let mut a = exorcist_assets()?;
    a.touch_controls = true;
    crate::town::mobile::configure(2400, 1080);
    let canvas = Canvas::mobile()?;
    assert_eq!((canvas.width, canvas.height), (1067, 480));
    for (item, late, again) in [
        (35900, false, false),
        (0, true, false),
        (36200, false, true),
    ] {
        let load = |a: &Assets, seat| exorcist(a, seat, 35001);
        let (_room, mut owner) = party_with_loadout(&mut a, 9, 1, load)?;
        let (mut peer, mut other) = party_with_loadout(&mut a, 10, 1, load)?;
        let (role, mut changed) = exorcist(&a, 9, item)?;
        if let Some(weapon) = changed.equipment.first_mut() {
            weapon.attribute = 11;
        }
        let mut touch = Fingers::for_job(false, 4);
        let mut switched = false;
        let mut shot = false;
        let p = &mut owner.player;
        p.update(110, &Default::default(), None)?;
        p.apply_local_notifications()?;
        if !p.runtime.skill_input.entries.contains(&Some(50)) {
            p.runtime.skill_input.entries[0] = Some(50);
        }
        touch.sync(p, 50);
        touch.skill(true, false);
        for now in (120..=4500).step_by(10) {
            let p = &mut owner.player;
            if now == 420 {
                touch.skill(false, false);
            }
            touch.sync(p, 50);
            let devices = touch.sample(p, None, None);
            let held = p
                .skill_environment
                .bindings
                .sample(devices, &mut p.runtime, true);
            let mut out = vec![];
            p.update(now, &held, None)?;
            p.apply_notifications(Some(&mut out))?;
            p.objects.advance(now, p.runtime.position(), true)?;
            p.objects.publish_creations(0, &mut out)?;
            let q = &mut peer.others[0].active.player;
            q.update(now, &Default::default(), None)?;
            q.apply_local_notifications()?;
            other.player.runtime.resources.now_ms = now;
            if out.is_empty() {
                continue;
            }
            for msg in priest_common::udp(out)? {
                if msg.opcode == CREATE_PASSIVE_OBJECT {
                    assert!(switched && !shot);
                    if again {
                        let next = exorcist(&a, 9, 35600)?.1;
                        assert!(peer.member_equipment(&mut a, next)?);
                    }
                    // 先到的错误第九槽不能占用本次唯一出手机会。其他归属仍不能借用该编号。
                    let mut invalid = msg.clone();
                    let mut wrong = dnf_protocol::peer::PassiveObjectPacket::<
                        dnf_protocol::peer::ParticleMovement,
                    >::decode_particle(&invalid.body)?;
                    wrong.data[6..10].copy_from_slice(&35300u32.to_le_bytes());
                    invalid.body = wrong.encode_particle()?;
                    assert!(!peer.receive(9, invalid, &mut other, &a.pvf)?);
                    assert!(peer.character_uses_identity(&other, wrong.identity));
                    assert!(peer.others[0].active.player.objects.instances.is_empty());
                    assert_eq!(peer.receive(9, msg.clone(), &mut other, &a.pvf)?, !late);
                    if late {
                        assert!(peer.others[0].active.player.objects.instances.is_empty());
                        let pending = peer.others[0]
                            .active
                            .player
                            .pending_throw_identity()
                            .unwrap();
                        assert!(peer.character_uses_identity(&other, pending));
                        assert!(!peer.receive(9, msg.clone(), &mut other, &a.pvf)?);
                        assert!(peer.member_equipment(&mut a, changed.clone())?);
                    }
                    assert!(!peer.receive(9, msg, &mut other, &a.pvf)?);
                    let local = owner.player.objects.instances[0].thrown_weapon().unwrap();
                    let remote = &peer.others[0].active.player.objects.instances;
                    assert_eq!(remote.len(), 1);
                    assert_eq!(remote[0].thrown_weapon(), Some(local));
                    assert_eq!(
                        local.0,
                        if item == 0 {
                            dnf_protocol::default_weapon(4)?
                        } else {
                            item
                        }
                    );
                    assert_eq!(local.1, if item == 0 { 0 } else { 11 });
                    shot = true;
                } else {
                    let switch = msg.opcode == SET_STATE
                        && matches!(
                            SetStatePacket::decode_body(&msg.body)?.arguments.as_slice(),
                            [3, _]
                        );
                    assert!(peer.receive(9, msg, &mut other, &a.pvf)?);
                    if switch {
                        assert!(!switched && owner.player.can_change_equipment(9));
                        owner.install_details(&a.pvf, &role, &changed, true)?;
                        if !late {
                            assert!(peer.member_equipment(&mut a, changed.clone())?);
                        }
                        switched = true;
                    }
                }
            }
            if shot {
                break;
            }
        }
        assert!(shot, "item={item}");
    }
    Ok(())
}
