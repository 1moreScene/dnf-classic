//! 真实 SKL、CHR 和控制端通知。未接入实机的部分只核对本地样本。
use super::*;
use crate::{
    character::{StateRequest, equipment::EquipmentRules},
    combat::{character_hit::receive_initial_character_hit, damage::DamageRules},
    particle_scene::{ParticleScene, Visual},
};
use dnf_protocol::{
    peer::{CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket, HitPacket},
    player::EquippedItem,
};
use dnf_pvf::{character::Document, equipment::Catalog};
use serde_json::Value;

const OWNER: [u16; 2] = [0x111, 7];
const TARGET: [u16; 2] = [0x111, 22];
const SEAT: u8 = 1;
const SKILLS: [(i32, State, u8); 3] = [
    (BLOCK, State::BlockBuster, 20),
    (WEB, State::ThrowWeb, 20),
    (STING, State::HiddenSting, 10),
];

/// 匹配 tests/test_fighter_brawler_strikes.py 直接执行的原程序边界。
pub(super) fn archive() -> Result<(Archive, Value)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    Ok((
        Archive::open(
            root.join("dnf-client/Script.pvf"),
            &dnf_pvf::KeyMaterial::default(),
        )?,
        serde_json::from_slice(&std::fs::read(
            root.join("docs/pvf-script/evidence/fighter-brawler-strikes.json"),
        )?)?,
    ))
}

/// 使用第三成长列的格斗家。给背包一份天罗地网所需的无色小晶块。
pub(super) fn actor(pvf: &Archive, remote: bool) -> Result<PlayerCharacter> {
    let mut a = PlayerCharacter::load_job(pvf, 1, [400., 230., 0.], 0, 0, 60, 3)?;
    a.install_skills(pvf, &[[13, 5], [52, 1], [60, 1], [75, 1]])?;
    a.runtime.network_identity = Some(OWNER);
    a.runtime.controlling = !remote;
    a.runtime.physics.locally_controlled = !remote;
    a.runtime.resources.facing = Direction::Right;
    a.objects.install_scene(OWNER, remote, [].into());
    a.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 73,
            id: 3037,
            additional: 1,
            ..Default::default()
        });
    a.update(0, &Default::default(), None)?;
    Ok(a)
}

/// 共用本地和接收端状态处理。
fn enter(a: &mut PlayerCharacter, state: CharacterState) -> Result<()> {
    a.receive_state(&StateRequest {
        state,
        arguments: vec![],
        priority: 1,
        sent: false,
    })?;
    Ok(())
}

/// 绑定表采样，释放也经过同一输入检查器。
fn key(a: &mut PlayerCharacter, t: i32, physical: i32, down: bool) -> Result<()> {
    let mut input = crate::input::BindingInputContext::default();
    input.primary.set_key(physical, down);
    let held = a
        .skill_environment
        .bindings
        .sample(&mut input, &mut a.runtime, true);
    a.update(t, &held, None)?;
    a.apply_local_notifications()
}

/// 6EA215、6EBFE3、6EC076 的指令与快捷键进入同一 05，按本身的 SKL 消耗 MP。
#[test]
fn fighter_brawler_strikes_input_and_cancel() -> Result<()> {
    let (pvf, _) = archive()?;
    for (id, state, _) in SKILLS {
        let mut costs = Vec::new();
        for command in [false, true] {
            let mut a = actor(&pvf, false)?;
            let before = a.usage.mp.value;
            if command {
                let keys: &[i32] = match id {
                    BLOCK => &[0, 3, 4],
                    STING => &[3, 3, 4],
                    _ => &[2, 0, 3, 4],
                };
                for (i, k) in keys.iter().enumerate() {
                    let physical = a.skill_environment.bindings.keys[k].key;
                    key(&mut a, 10 + 20 * i as i32, physical, true)?;
                    key(&mut a, 20 + 20 * i as i32, physical, false)?;
                }
            } else {
                a.runtime.skill_input.entries[0] = Some(id);
                let physical = a.skill_environment.bindings.shortcuts[0];
                key(&mut a, 10, physical, true)?;
            }
            assert_eq!(
                a.runtime.action.state.job::<State>(),
                Some(state),
                "{id} 指令 {command}"
            );
            costs.push(before - a.usage.mp.value);
            assert!(a.runtime.skills.skills[&id].isInCoolTime(100));
            a.leave_room_objects(120)?;
            assert_eq!(a.runtime.action.state, CharacterState::Standing);
            assert!(!a.effects.animations.iter().any(|e| e.attached));
        }
        assert!(costs[0] >= costs[1] && costs[1] > 0, "{id} {costs:?}");
    }
    for (id, cancel) in [(60, 61), (75, 96)] {
        for learned in [false, true] {
            let mut a = actor(&pvf, false)?;
            a.install_skills(&pvf, &[[id, 5], [cancel, u8::from(learned)]])?;
            a.receive_state(&StateRequest {
                state: CharacterState::NormalAttack,
                arguments: vec![0],
                priority: 1,
                sent: false,
            })?;
            assert_eq!(
                a.runtime.skills.skills[&i32::from(id)].enabled_for_state,
                learned
            );
        }
    }
    Ok(())
}

/// 对比技能初级、中间和上限，原指令的写回精度、0E 参数、空手近战动作和层序。
#[test]
fn fighter_brawler_strikes_native_rows() -> Result<()> {
    let (pvf, data) = archive()?;
    let mut a = actor(&pvf, false)?;
    for (id, state, maximum) in SKILLS {
        for level in [1, 5, maximum] {
            a.install_skills(&pvf, &[[id as u8, level]])?;
            enter(&mut a, CharacterState::for_job(state))?;
            let row = &data[id.to_string()][level.to_string()];
            let r = &a.runtime;
            let atk = &r.resources.motions.attack;
            let status = &atk.active_status[0];
            assert_eq!(
                status.probability,
                row["status"][0].as_f64().unwrap() as f32
            );
            assert_eq!(status.level, row["status"][1].as_i64().unwrap() as i32);
            assert_eq!(status.duration, row["status"][2].as_i64().unwrap() as i32);
            assert_eq!(
                atk.damage_bonus + 100,
                row["percent"].as_i64().unwrap() as i32
            );
            assert_eq!(atk.damage, row["fixed"].as_f64().unwrap() as f32);
            assert_eq!(
                r.resources.current_motion().unwrap().0.index as i64,
                row["motion"].as_i64().unwrap()
            );
            assert_eq!(
                r.movement.rate_sources[0] as i64,
                row["rate"][0].as_i64().unwrap()
            );
            assert_eq!(
                a.effects.animations.iter().filter(|e| e.attached).count(),
                row["layer"].as_array().unwrap().len()
            );
            match id {
                BLOCK => {
                    assert_eq!(status.status, ActiveStatus::Stun as i32);
                    let p = BrawlerStrikes::brick_packet(
                        r,
                        &mut a.skill_environment.modifier,
                        CollisionBox::from_bounds([439, 221, 20, 31, 17, 29]),
                    );
                    let args = &row["object"]["args"];
                    assert_eq!(
                        [
                            i32::from(p.index),
                            p.parameter,
                            p.position[0].into(),
                            p.position[1].into(),
                            p.position[2].into(),
                            p.direction as i32
                        ],
                        std::array::from_fn(|i| args[i].as_i64().unwrap() as i32)
                    );
                    assert_eq!(
                        p.data
                            .iter()
                            .map(|b| format!("{b:02x}"))
                            .collect::<String>(),
                        row["object"]["data"].as_str().unwrap()
                    );
                }
                WEB => {
                    assert_eq!(status.status, ActiveStatus::Hold as i32);
                    for pull in [true, false] {
                        let mut t = Target::default();
                        let web = a
                            .fighter
                            .as_ref()
                            .unwrap()
                            .brawler_strikes
                            .web
                            .clone()
                            .unwrap();
                        t.attach_web(web, [450, 230], 0, pull);
                        assert_eq!(t.damage(991), 991);
                        t.advance(499, [0; 3], true, false, false, true);
                        assert_eq!(t.damage(991), row["damage"][1].as_i64().unwrap() as i32);
                        assert_eq!(t.held(), pull);
                        t.advance(500, [0; 3], true, false, pull, false);
                        assert_eq!(t.damage(991), 991);
                    }
                }
                _ => {
                    assert_eq!(status.status, ActiveStatus::Bleeding as i32);
                    assert_eq!(
                        status.parameters,
                        [r.skills.skills[&id].attack_percent(4, None)]
                    );
                }
            }
            enter(&mut a, CharacterState::Standing)?;
        }
    }
    Ok(())
}

/// 首个实际碰撞帧将角色受击框与攻击框做交集，13 同时送至两个观察者。
fn collision(a: &mut PlayerCharacter, t: &mut PlayerCharacter) -> Result<HitPacket> {
    t.runtime.network_identity = Some(TARGET);
    let boxes = t
        .runtime
        .resources
        .motions
        .current_frame()
        .unwrap()
        .damage_boxes
        .clone();
    let count = a
        .runtime
        .resources
        .current_motion()
        .unwrap()
        .1
        .clip
        .frames
        .len();
    for frame in 0..count {
        a.runtime.resources.motions.seek_frame(frame as i32, 0)?;
        a.runtime.resources.motions.advance(0)?;
        for b in a.runtime.resources.motions.current_attack_boxes() {
            let attack = CollisionBox::from_bounds(b).in_world(a.runtime.position(), true);
            t.runtime.physics.axes[0].position = attack.center()[0] as f32;
            for &bounds in &boxes {
                if let Some(hit) = attack.intersection(
                    CollisionBox::from_bounds(bounds).in_world(t.runtime.position(), true),
                ) {
                    let [x, y, z] = hit.origin;
                    let [w, d, h] = hit.size;
                    return Ok(HitPacket {
                        attacker: OWNER,
                        target: TARGET,
                        contact_x_bits: x.to_bits(),
                        contact_remaining: [y as i16, z as i16, w as i16, d as i16, h as i16],
                        stuck: false,
                        random_seed: 123,
                    });
                }
            }
        }
    }
    anyhow::bail!("动作没有接触 {:?}", a.runtime.action.state)
}

/// 13 的首次有效砖袭生成一个 21013，观察席只允许相同参数。PTL 三档和两端销毁沿用场景入口。
#[test]
fn fighter_brawler_strikes_brick_peer_and_particles() -> Result<()> {
    let (pvf, _) = archive()?;
    let rules = DamageRules::load(&pvf)?;
    for quality in 0..3 {
        let mut src = actor(&pvf, false)?;
        let mut peer = actor(&pvf, true)?;
        let mut target = actor(&pvf, false)?;
        let mut remote = actor(&pvf, true)?;
        let mut scenes = [ParticleScene::default(), ParticleScene::default()];
        for (a, t) in [(&mut src, &mut target), (&mut peer, &mut remote)] {
            enter(a, CharacterState::for_job(State::BlockBuster))?;
            let mut hit = collision(a, t)?;
            hit.stuck = true;
            assert!(receive_initial_character_hit(&hit, a, t, &rules)?.received);
            assert!(a.objects.instances.is_empty());
            hit.stuck = false;
            let result = receive_initial_character_hit(&hit, a, t, &rules)?;
            assert!(result.received && result.callbacks.len() == 6);
            assert_eq!(result.damage.is_some(), t.runtime.controlling);
        }
        let mut packets = vec![];
        src.objects.publish_creations(SEAT, &mut packets)?;
        assert_eq!(packets.len(), 1);
        assert_eq!(packets[0].opcode, CREATE_PASSIVE_OBJECT);
        let p = StationaryObjectPacket::<12>::decode_body(&packets[0].body)?;
        let mut bad = p.clone();
        bad.data[1] ^= 1;
        assert!(!peer.receive_skill_object(bad, SEAT, 0)?);
        assert!(peer.receive_skill_object(p.clone(), SEAT, 0)?);
        assert!(!peer.receive_skill_object(p.clone(), SEAT, 0)?);
        for a in [&src, &peer] {
            let o = &a.objects.instances[0];
            assert_eq!(o.position(), p.position.map(i32::from));
            let attack = o.attack.as_ref().unwrap();
            assert_eq!(attack.damage, p.parameter as f32);
            assert_eq!(
                attack.active_status[0].probability,
                f32::from_le_bytes(p.data[..4].try_into()?)
            );
            assert_eq!(o.animation.as_ref().unwrap().flip_type, None);
        }
        let mut removed = 0;
        let mut peaks = [0; 2];
        for now in (10..=1500).step_by(10) {
            for (i, a) in [&mut src, &mut peer].into_iter().enumerate() {
                a.update(now, &Default::default(), None)?;
                let scene = &mut scenes[i];
                scene.quality = quality;
                scene.advance(&pvf, &mut a.objects, now)?;
                if now < 300 {
                    assert!(scene.particles.is_empty());
                }
                if now == 300 {
                    assert!(!a.objects.effects.is_empty());
                    let o = &a.objects.instances[0];
                    assert!(
                        !o.animation
                            .as_ref()
                            .unwrap()
                            .current_frame()
                            .unwrap()
                            .attack_boxes
                            .is_empty()
                    );
                }
                for piece in &scene.particles {
                    let Visual::Animation(_, body) = &piece.visual else {
                        anyhow::bail!("碎片缺少 ANI")
                    };
                    assert_eq!(piece.overlay_order, -1);
                    assert_eq!(body.rotation, piece.overlay.as_ref().unwrap().1.rotation);
                }
                peaks[i] = peaks[i].max(scene.particles.len());
            }
            let mut out = vec![];
            src.objects.publish_removals(&mut out)?;
            for msg in out {
                assert_eq!(msg.opcode, DESTROY_OBJECT);
                peer.objects
                    .receive_destroy(DestroyObjectPacket::decode_body(&msg.body)?.0)?;
                removed += 1;
            }
            if let Some(req) = src.runtime.pending_request().cloned() {
                peer.receive_state(&req)?;
            }
            src.apply_local_notifications()?;
        }
        assert_eq!(removed, 1);
        assert_eq!(peaks, [[10, 15, 20][quality]; 2]);
        for (a, scene) in [&src, &peer].into_iter().zip(scenes) {
            assert!(
                a.objects.instances.is_empty()
                    && a.objects.effects.is_empty()
                    && scene.particles.is_empty()
            );
        }
    }
    Ok(())
}

/// 跨装备切换包含空手默认装备和五类 LAY。拳套只检查已装入后的数据，不放宽职业资格。
#[test]
fn fighter_brawler_strikes_weapons() -> Result<()> {
    let (pvf, data) = archive()?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let rules = EquipmentRules::load(&pvf)?;
    let (_, doc) = Document::for_job(&pvf, 1)?;
    let mut a = actor(&pvf, false)?;
    for (slot, row) in data["weapons"].as_array().unwrap().iter().enumerate() {
        let id = row["id"].as_u64().unwrap() as u32;
        let worn = EquippedItem {
            slot: 9,
            id,
            additional: 0,
            attribute: 0,
            durability: 1,
            look: 0,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        };
        let mut eq = rules.collect(
            &pvf,
            &catalog,
            1,
            if slot == 0 {
                &[]
            } else {
                std::slice::from_ref(&worn)
            },
        )?;
        a.change_weapon(&pvf, &doc, eq.weapon_index()?)?;
        assert_eq!(a.getWeaponSubType(), row["kind"].as_i64().unwrap() as i32);
        a.runtime.attributes = a.runtime.growth_attributes(&pvf, 60, 3)?;
        eq.install_modifiers(&mut a.skill_environment.modifier);
        a.install_skills_with_equipment(
            &pvf,
            &[[13, 5], [52, 1], [60, 1], [75, 1]],
            &eq.common.skills,
        )?;
        eq.install_motion_layers(&pvf, &catalog, &mut a.runtime.resources)?;
        eq.refresh_mastery(&mut a)?;
        eq.install_attacks(&mut a.runtime.resources);
        eq.apply(&mut a.runtime.attributes)?;
        a.on_attributes_changed(true, false)?;
        for (skill, state, _) in SKILLS {
            enter(&mut a, CharacterState::for_job(state))?;
            let res = &a.runtime.resources;
            let atk = &res.motions.attack;
            if skill == BLOCK {
                assert!(atk.weapon_damage_apply);
                assert_eq!(atk.hit_wav, "BRICK_HIT");
                assert_eq!(atk.hit_integer, 300);
                assert_eq!(atk.hit_scale, row["scale"].as_f64().unwrap() as f32);
            } else if skill == WEB {
                assert_eq!(atk.hit_wav, "SUPLEX_HIT");
                assert_eq!(atk.hit_scale, 1.);
                assert_eq!(atk.hit_integer, 50);
            }
            let (key, body) = res.current_motion().unwrap();
            let frames = body.clip.frames.len();
            for i in 0..frames {
                assert_eq!(res.motions.weapon_attack_extent(key, i, false), 0);
            }
            a.runtime
                .resources
                .motions
                .seek_frame(frames as i32 - 1, 0)?;
            a.runtime.resources.motions.advance(0)?;
            assert!(
                a.runtime
                    .resources
                    .motions
                    .current_attack_boxes()
                    .is_empty()
            );
            enter(&mut a, CharacterState::Standing)?;
        }
    }
    Ok(())
}

/// 5D0570 受体有自己的控制权。0E 后才加伤，动作第七帧起按同一角色实际动画钟移动。
#[test]
fn fighter_brawler_strikes_pull_and_release() -> Result<()> {
    use crate::character::active_status::ActiveStatusSource;
    let (pvf, _) = archive()?;
    for (facing, end_x) in [(Direction::Right, 450), (Direction::Left, 350)] {
        let mut a = actor(&pvf, false)?;
        a.runtime.resources.facing = facing;
        enter(&mut a, CharacterState::for_job(State::ThrowWeb))?;
        let status = a.runtime.resources.motions.attack.active_status[0].clone();
        let source = ActiveStatusSource::character(&a.runtime)?;
        let mut t = actor(&pvf, false)?;
        let mut remote = actor(&pvf, true)?;
        // 原 60 级受体仍要验证。52480C 的 -22 级修正同时影响时长和 0E 等级。
        assert!(!t.runtime.request_active_status(&status, source)?);
        let resisted = t
            .runtime
            .resources
            .statuses
            .outgoing
            .pop()
            .context("未发出零级束缚")?;
        assert_eq!((resisted.level, resisted.duration), (0, 0));
        assert!(!t.runtime.has_active_status(ActiveStatus::Hold));
        for target in [&mut t, &mut remote] {
            let r = &mut target.runtime;
            r.network_identity = Some(TARGET);
            // 1 级网的束缚等级为 38。以同等级受体验证时钟，避免 52480C 将时长按 -22 级修正为零。
            r.level = status.level.try_into()?;
            r.physics.axes[0].position = 600.;
            r.physics.axes[1].position = 220.;
            a.brawler_contact(
                CollisionBox::from_bounds([600, 220, 0, 10, 10, 10]),
                false,
                100,
                Some(Contact {
                    damage: &mut r.damage,
                    kind: TargetKind::HumanArmor,
                    can_pull: true,
                    accepts: true,
                    x: 600,
                    facing: Direction::Left,
                }),
            )?;
            assert_eq!(r.damage.brawler.damage(991), 991);
        }
        assert!(t.runtime.request_active_status(&status, source)?);
        let packet = t
            .runtime
            .resources
            .statuses
            .outgoing
            .pop()
            .context("未发出束缚")?;
        assert!(remote.runtime.receive_active_status(&packet, source)?);
        let body = a.runtime.resources.current_motion().unwrap().1;
        let (start, end) = (body.GetFrameStartTime(7), body.GetFrameStartTime(8));
        assert!(end > start);
        for now in [1, start, (start + end) / 2, end] {
            a.update(now, &Default::default(), None)?;
            for target in [&mut t, &mut remote] {
                target.update(now, &Default::default(), None)?;
                assert_eq!(target.runtime.damage.brawler.damage(991), 1090);
            }
            assert!(remote.runtime.pending_request().is_none());
            if now == 1 {
                let req = t
                    .runtime
                    .pending_request()
                    .cloned()
                    .context("未请求状态九")?;
                assert_eq!(req.state, CharacterState::Down);
                remote.receive_state(&req)?;
                t.apply_local_notifications()?;
            }
            assert_eq!(t.runtime.position(), remote.runtime.position());
            let [x, y, _] = t.runtime.position();
            if now <= start {
                assert_eq!([x, y], [600, 220]);
            } else if now == end {
                assert_eq!([x, y], [end_x, 230]);
            } else {
                assert!(x > end_x && x < 600 && y > 220 && y < 230);
            }
        }
        enter(&mut a, CharacterState::Standing)?;
        let release = end + a.runtime.skills.skills[&WEB].static_data(0, None);
        for now in [release - 1, release] {
            for target in [&mut t, &mut remote] {
                target.update(now, &Default::default(), None)?;
            }
            assert!(remote.runtime.pending_request().is_none());
            assert_eq!(t.runtime.pending_request().is_some(), now == release);
        }
        assert_eq!(
            t.runtime.pending_request().unwrap().state,
            CharacterState::Standing
        );
        t.apply_local_notifications()?;
        assert!(t.runtime.remove_active_status(ActiveStatus::Hold, true)?);
        t.update(release + 1, &Default::default(), None)?;
        assert_eq!(t.runtime.damage.brawler.damage(991), 991);
    }
    Ok(())
}

/// 5D0480 等候束缚的上限、5D05A9 固定类别、主体注销和移动中断分别检查。
#[test]
fn fighter_brawler_strikes_timeout_and_lost_source() -> Result<()> {
    let (pvf, _) = archive()?;
    let mut a = actor(&pvf, false)?;
    enter(&mut a, CharacterState::for_job(State::ThrowWeb))?;
    let source = a
        .fighter
        .as_ref()
        .unwrap()
        .brawler_strikes
        .web
        .clone()
        .unwrap();
    let mut t = Target::default();
    t.attach_web(source.clone(), [450, 230], 0, true);
    t.advance(500, [0; 3], true, false, false, true);
    assert_eq!(t.damage(991), 991);
    t.attach_web(source.clone(), [450, 230], 0, true);
    t.advance(499, [0; 3], true, false, false, true);
    assert_eq!(t.damage(991), 1090);
    t.stop_pull();
    assert!(t.held());
    let mut interrupted = Target::default();
    interrupted.attach_web(source.clone(), [450, 230], 0, true);
    interrupted.advance(499, [0; 3], true, false, false, true);
    interrupted.stop_pull();
    interrupted.advance(500, [0; 3], true, true, false, true);
    assert!(!interrupted.held());
    assert_eq!(interrupted.damage(991), 1090);
    drop(a);
    t.advance(501, [0; 3], true, false, true, true);
    assert!(!t.held());
    assert_eq!(t.damage(991), 991);
    Ok(())
}

/// 578F40 的分类零不顶替前一实例。4C5DB0 使用上一次的取整结果，不合并为一次乘法。
#[test]
fn fighter_brawler_strikes_appendage_order() -> Result<()> {
    let (_, data) = archive()?;
    let mut t = Target::default();
    let before = crate::character::appendage_order();
    for _ in 0..2 {
        t.attach_web(Rc::new(Cell::new(Web::new(10))), [450, 230], 0, false);
    }
    let after = crate::character::appendage_order();
    t.attach_sting(-250, 7000, 0);
    t.attach_sting(-250, 7000, 1);
    t.advance(1, [0; 3], true, false, false, true);
    assert_eq!(
        t.damage(991),
        data["52"]["1"]["damage"][2].as_i64().unwrap() as i32
    );
    assert_eq!(t.recovery_bonus(), -5.);
    assert_eq!(t.adjust_damage(991, [(before, 10)].into_iter()), 1079);
    assert_eq!(t.adjust_damage(991, [(after, 10)].into_iter()), 1080);
    t.advance(7000, [0; 3], true, false, false, false);
    assert_eq!(t.recovery_bonus(), -2.5);
    assert_eq!(t.damage(991), 991);
    t.advance(7001, [0; 3], true, false, false, false);
    assert!(!t.active());
    Ok(())
}

/// 砖袭背击加成不污染下一目标，毒影针在 STUCK 仍能挂 Drop。倒地和计时各自结束附加硬直。
#[test]
fn fighter_brawler_strikes_sting_and_back() -> Result<()> {
    let (pvf, _) = archive()?;
    let rules = DamageRules::load(&pvf)?;
    let mut a = actor(&pvf, false)?;
    let mut t = actor(&pvf, true)?;
    enter(&mut a, CharacterState::for_job(State::BlockBuster))?;
    let mut hit = collision(&mut a, &mut t)?;
    hit.stuck = true;
    for (face, p) in [(Direction::Right, 200.), (Direction::Left, 100.)] {
        t.runtime.resources.facing = face;
        assert!(receive_initial_character_hit(&hit, &mut a, &mut t, &rules)?.received);
        assert_eq!(
            a.runtime.resources.motions.attack.active_status[0].probability,
            p
        );
    }
    assert!(a.objects.instances.is_empty());
    enter(&mut a, CharacterState::Standing)?;
    enter(&mut a, CharacterState::for_job(State::HiddenSting))?;
    let mut hit = collision(&mut a, &mut t)?;
    hit.stuck = true;
    assert!(receive_initial_character_hit(&hit, &mut a, &mut t, &rules)?.received);
    assert!(
        a.effects
            .animations
            .iter()
            .any(|e| e.attached && e.layer == 2 && e.path.ends_with("hiddenstingdrop.ani"))
    );
    assert_eq!(t.runtime.damage.brawler.recovery_bonus(), -2.5);
    assert!(a.runtime.status_changes(0).all(|(change, ..)| change.kind != 34));
    let sting = t.runtime.status_changes(0).find(|(change, ..)| change.kind == 34).unwrap();
    assert_eq!((sting.0.percent, sting.0.value, sting.2), (true, -250., None));
    for (kind, end) in [
        (TargetKind::Normal, 7000),
        (TargetKind::Boss, 3500),
        (TargetKind::Special, 3500),
        (TargetKind::Hell, 3500),
        (TargetKind::HumanArmor, 2100),
    ] {
        let target = &mut t.runtime.damage;
        a.brawler_contact(
            CollisionBox::from_bounds([410, 220, 10, 10, 10, 10]),
            false,
            100,
            Some(Contact {
                damage: target,
                kind,
                can_pull: true,
                accepts: true,
                x: 410,
                facing: Direction::Right,
            }),
        )?;
        target
            .brawler
            .advance(end - 1, [0; 3], true, false, false, false);
        assert_eq!(target.brawler.recovery_bonus(), -2.5);
        assert_eq!(target.brawler.status_changes(end - 1)
            .map(|(change, left)| (change.kind, left)).collect::<Vec<_>>(), [(34, 1)]);
        assert_eq!(target.brawler.status_changes(end).count(), 0);
        target
            .brawler
            .advance(end, [0; 3], true, false, false, false);
        assert_eq!(target.brawler.recovery_bonus(), 0.);
    }
    t.runtime.damage.brawler.attach_sting(-250, 7000, 0);
    t.runtime.damage.brawler.attach_sting(-250, 7000, 1000);
    assert_eq!(t.runtime.damage.brawler.status_changes(1000).count(), 2);
    assert_eq!(t.runtime.damage.brawler.status_changes(7000).count(), 1);
    t.runtime.damage.brawler.fall();
    assert_eq!(t.runtime.damage.brawler.status_changes(1100).count(), 0);
    assert_eq!(t.runtime.damage.brawler.recovery_bonus(), 0.);
    a.leave_room_objects(1)?;
    assert!(!a.effects.animations.iter().any(|e| e.attached));
    Ok(())
}

/// 56450C 在决斗场重建技能表，固定伤害、百分比和普通等级列各按自身消费者验证。
#[test]
fn fighter_brawler_strikes_pvp() -> Result<()> {
    let (pvf, _) = archive()?;
    let table = Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&pvf.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    let mut a = actor(&pvf, false)?;
    a.install_pvp_skills(&pvf, &table, &[])?;
    for (id, state, _) in SKILLS {
        enter(&mut a, CharacterState::for_job(state))?;
        let r = &a.runtime;
        let s = &r.skills.skills[&id];
        let atk = &r.resources.motions.attack;
        let status = &atk.active_status[0];
        match id {
            BLOCK => {
                assert_eq!((atk.damage_bonus, status.duration), (0, 1500));
                let sub = BrawlerStrikes::brick_packet(
                    r,
                    &mut a.skill_environment.modifier,
                    CollisionBox::from_bounds([0; 6]),
                );
                assert_eq!(sub.parameter, s.fixed_damage(4, None));
                assert_eq!(i32::from_le_bytes(sub.data[8..].try_into()?), 1200);
            }
            WEB => {
                assert_eq!((status.probability, status.duration), (80., 3000));
                assert_eq!(atk.damage, s.fixed_damage(2, None) as f32);
            }
            _ => {
                assert_eq!(atk.damage, s.fixed_damage(0, None) as f32);
                assert_eq!(status.parameters, [s.attack_percent(4, None)]);
                assert_eq!(s.level_data(1, s.level, None), 2333);
            }
        }
        enter(&mut a, CharacterState::Standing)?;
    }
    Ok(())
}

/// 5B7510 的首空槽早于 6F7E5D。毒影针覆写第一个空槽装入的毒，已有束缚和眩晕保留后槽。
#[test]
fn fighter_brawler_strikes_poison_and_interruption() -> Result<()> {
    use dnf_protocol::peer::{ObjectMessage, SET_STATE, SetStatePacket};
    let (pvf, _) = archive()?;
    let mut a = actor(&pvf, false)?;
    a.install_skills(
        &pvf,
        &[[13, 5], [38, 1], [43, 1], [52, 1], [60, 1], [75, 1]],
    )?;
    for id in [38, 43] {
        a.receive_state(&StateRequest {
            state: CharacterState::Buff,
            arguments: vec![id],
            priority: 1,
            sent: true,
        })?;
        enter(&mut a, CharacterState::Standing)?;
    }
    for (state, first) in [
        (State::ThrowWeb, ActiveStatus::Hold),
        (State::HiddenSting, ActiveStatus::Bleeding),
        (State::BlockBuster, ActiveStatus::Stun),
    ] {
        enter(&mut a, CharacterState::for_job(state))?;
        let slots = &a.runtime.resources.motions.attack.active_status;
        assert_eq!(slots[0].status, first as i32);
        assert_eq!(
            slots
                .iter()
                .filter(|s| s.status == ActiveStatus::Poison as i32)
                .count(),
            usize::from(state != State::HiddenSting)
        );
        if state == State::BlockBuster {
            for x in [410, 412] {
                a.brawler_contact(
                    CollisionBox::from_bounds([x, 220, 10, 10, 10, 10]),
                    false,
                    100,
                    None,
                )?;
            }
            assert_eq!(a.objects.instances.len(), 1);
        }
        enter(&mut a, CharacterState::Standing)?;
    }
    let mut out = vec![
        ObjectMessage::State(SetStatePacket {
            network_id: OWNER[0],
            object_id: OWNER[1],
            state: 0,
            arguments: vec![],
        })
        .message()?,
    ];
    a.objects.publish_creations(SEAT, &mut out)?;
    assert_eq!(
        out.iter().map(|m| m.opcode).collect::<Vec<_>>(),
        [CREATE_PASSIVE_OBJECT, SET_STATE]
    );
    assert!(
        a.objects.instances[0]
            .attack
            .as_ref()
            .unwrap()
            .active_status
            .iter()
            .all(|s| s.status != ActiveStatus::Poison as i32)
    );
    a.leave_room_objects(10)?;
    a.objects.reset_for_room();
    assert!(a.objects.instances.is_empty() && a.objects.effects.is_empty());
    Ok(())
}
