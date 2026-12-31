//! 68、82、83 在同一宽屏副本走真实按键、碰撞、状态通知和局部重绘。
use super::*;
use crate::actor_hit::{HitTiming, attempt_player_hit};
use dnf_game::{
    character::{input::LogicalKey, state::CharacterState},
    combat::{character_hit::receive_attack_hit, damage::DamageRules},
    jobs::fighter::FighterState,
};

/// 68 首段必须先经双方的 ANI 框判交；其后由 05 的身份决定能否直接发起下一次 13。
fn dance_hit(
    p: &mut PlayerCharacter,
    t: &mut PlayerCharacter,
    rules: &DamageRules,
    map: &dnf_game::world::CNRDMap,
) -> Result<bool> {
    let direct = p.sync_target(t, 2, map)?;
    let mut clock = p.runtime.damage.clock;
    let Some(packet) = attempt_player_hit(
        p,
        t,
        None,
        direct,
        [0, 1],
        HitTiming {
            last_hit: None,
            last_stuck: &mut -1,
            clock: &mut clock,
        },
    )?
    else {
        return Ok(false);
    };
    let result = receive_attack_hit(&packet, p, t, rules, None)?;
    ensure!(result.received, "闪电之舞 13 未被受体接受");
    Ok(true)
}

/// 桌面画布逐像素检查整帧、局部重绘和同帧撤除的附层。技能离场后单独验证残影和镜头。
#[test]
fn fighter_striker_combo_frames() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = root.join("artifacts/striker/combo-frames");
    std::fs::create_dir_all(&out)?;
    let mut assets = fighter_resources(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let rules = DamageRules::load(&assets.pvf)?;
    let mut rows = vec![];
    for (skill, want) in [
        (68, FighterState::LightningDance),
        (82, FighterState::RandomKick),
        (83, FighterState::RisingUpper),
    ] {
        for right in [false, true] {
            let mut retained = Canvas::desktop()?;
            let (mut room, mut actor) = setup_job(&mut assets, skill, right, 2)?;
            let p = &mut actor.player;
            p.skill_environment
                .inventory
                .observe(&dnf_protocol::inventory::Item {
                    slot: 169,
                    id: 3037,
                    additional: 10,
                    ..Default::default()
                });
            p.particles.quality = 2;
            p.runtime.damage.clock = || 0;
            let [x, y, z] = p.runtime.position();
            let to = [x + if right { 60 } else { -60 }, y, z];
            let mut t =
                PlayerCharacter::load_job(&assets.pvf, 1, to.map(|v| v as f32), 0, 0, 60, 0)?;
            let owner = p.runtime.network_identity.context("missing owner")?;
            t.runtime.network_identity = Some([owner[0], owner[1].wrapping_add(1)]);
            t.runtime.pvp_group = Some(1);
            t.runtime.damage.clock = || 0;
            t.update(0, &Default::default(), None)?;
            let mut input = BindingInputContext::default();
            let mut active = false;
            let mut ended = false;
            let mut started = false;
            let mut hits = 0;
            let mut moving = false;
            let mut punch = false;
            let mut zoomed = false;
            let mut turn = false;
            let mut kicked = None;
            let mut visible = 0;
            let mut trail = false;
            for now in (0..=4000).step_by(10) {
                let p = &mut actor.player;
                let b = &mut p.skill_environment.bindings;
                input.primary.set_key(b.shortcuts[0], now == 20);
                if skill == 82 {
                    input.primary.set_key(
                        b.keys[&(LogicalKey::Skill as i32)].key,
                        kicked.is_some_and(|start| now - start == 300),
                    );
                }
                let held = b.sample(&mut input, &mut p.runtime, true);
                let map = room.world.collision_map();
                if skill == 68 {
                    room.combat
                        .battle
                        .install_player_native_targets(&mut [p, &mut t])?;
                }
                p.update(now, &held, Some(map))?;
                p.apply_local_notifications()?;
                p.advance_particles(&assets.pvf)?;
                let state = p.runtime.action.state;
                let current = state.job::<FighterState>() == Some(want);
                if skill == 68 && current && dance_hit(p, &mut t, &rules, map)? {
                    hits += 1;
                }
                let (motion, clock) = p
                    .runtime
                    .resources
                    .current_motion()
                    .context("角色动作丢失")?;
                let frame = clock.frame;
                let motion = motion.index;
                if skill == 82 && current && motion == 57 {
                    kicked.get_or_insert(now);
                }
                let extras = p.objects.effects.len();
                let attached = p.effects.animations.iter().filter(|a| a.attached).count();
                let afterimages = p
                    .effects
                    .frame_afterimages
                    .as_ref()
                    .map_or(0, |frames| frames.visible(&p.runtime).count());
                trail |= afterimages > 0;
                let camera = p.effects.zoom_frame(now);
                let zoom = camera.map(|z| z.scale);
                let flashes = p.effects.flashes.len();
                let phase = if current && !started {
                    started = true;
                    "start"
                } else if current
                    && !active
                    && match skill {
                        68 => hits > 0 && extras >= 3,
                        82 => motion == 57 && afterimages > 0,
                        _ => motion == 61 && p.runtime.position()[2] > 0,
                    }
                {
                    active = true;
                    "active"
                } else if current && skill == 68 && !moving && !p.runtime.attack_enabled {
                    moving = true;
                    "move"
                } else if current && skill == 82 && motion == 58 && frame == Some(3) && !turn {
                    // 主体第 3 帧与各常驻穿戴层的第 2 帧共用相同姿势。
                    turn = true;
                    "turn"
                } else if current && skill == 82 && !punch && flashes > 0 {
                    punch = true;
                    "punch"
                } else if skill == 82 && !zoomed && zoom == Some(1.2) {
                    zoomed = true;
                    "zoom"
                } else if started && !ended && state == CharacterState::Standing {
                    ended = true;
                    "end"
                } else if now == 4000 {
                    "clean"
                } else {
                    continue;
                };
                let pos = p.runtime.position();
                let name = format!("{skill}-{}-{phase}.png", u8::from(right));
                if phase == "clean" {
                    assert_eq!(state, CharacterState::Standing, "{skill} {right}");
                    assert_eq!(
                        [
                            extras,
                            attached,
                            afterimages,
                            flashes,
                            p.objects.instances.len(),
                            p.particles.particles.len()
                        ],
                        [0; 6],
                        "{skill} {right}"
                    );
                    assert!(zoom.is_none());
                }
                room.world.follow_world([pos[0], pos[1]]);
                if let Some(frame) = camera {
                    room.world.apply_zoom(frame, pos);
                }
                if phase == "turn" {
                    let scene = room.scene(&mut assets, &mut font, &mut actor)?;
                    let mut found = [false; 2];
                    for (i, control) in scene.document().controls.iter().enumerate() {
                        if !control.name.starts_with("appearance-") {
                            continue;
                        }
                        let dnf_pvf::ui::Parameters::Animation { path } = &scene.specs[i] else {
                            continue;
                        };
                        let layer = scene.players[i].as_ref().context("缺少穿戴层播放器")?;
                        assert!(scene.states[i].visible, "穿戴层消失 {path}");
                        let count = layer.clip.frames.len();
                        assert!(matches!(count, 3 | 4), "{path}");
                        assert_eq!(layer.state.frame, count - 1, "{path}");
                        for (slot, group) in ["/avatar/coat/", "/avatar/pants/"].iter().enumerate()
                        {
                            if path.contains(group)
                                && let Some((_, image)) = &layer.visual().image
                            {
                                assert_eq!(*image, 29, "{path}");
                                found[slot] = true;
                            }
                        }
                    }
                    assert_eq!(found, [true; 2], "转身未提交上衣或下装");
                }
                let pixels = difference(
                    &mut room,
                    &mut actor,
                    &mut assets,
                    &mut font,
                    &mut retained,
                    &out.join(&name),
                )?;
                visible = visible.max(pixels);
                rows.push(serde_json::json!({"skill":skill,"right":right,"time":now,"phase":phase,
                    "position":pos,"motion":motion,"frame":frame,"pixels":pixels,"effects":extras,"attached":attached,
                    "afterimages":afterimages,"zoom":zoom,"flash":flashes,"hits":hits,"file":name}));
                if phase == "clean" {
                    assert_eq!(pixels, 0, "{skill} {right}");
                }
            }
            ensure!(
                started && active && ended && visible > 0,
                "{skill} {right} 起手={started} 持续={active} 收尾={ended} 可见={visible}"
            );
            if skill == 68 {
                ensure!(moving && hits > 0, "闪电之舞没有移动或触发判交");
            }
            if skill == 82 {
                ensure!(
                    trail && turn && punch && zoomed,
                    "纷影连环踢 残影={trail} 转身={turn} 末拳={punch} 镜头={zoomed}"
                );
            }
        }
    }
    std::fs::write(out.join("frames.json"), serde_json::to_vec_pretty(&rows)?)?;
    Ok(())
}
