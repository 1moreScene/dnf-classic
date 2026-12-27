//! 洛兰宽屏实景核对弱点感知、柔化肌肉的施法层和武神步的脚步、停步及清场。
use super::*;
use dnf_game::character::{input::LogicalKey, state::CharacterState};

/// 用两次方向键发动奔跑，用快捷栏施放主动技能。全程由公共状态通知、场景动画和粒子时钟推进。
#[test]
fn fighter_striker_status_frames() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = root.join("artifacts/striker/status-frames");
    std::fs::create_dir_all(&out)?;
    let mut assets = fighter_resources(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let mut rows = vec![];
    for skill in [39u8, 91, 70] {
        for right in [false, true] {
            let mut retained = Canvas::desktop()?;
            let (mut room, mut actor) = setup_job(&mut assets, skill, right, 2)?;
            let quality = 2;
            actor.player.particles.quality = quality;
            let direction = if right {
                LogicalKey::Right
            } else {
                LogicalKey::Left
            };
            let mut input = BindingInputContext::default();
            let mut started = false;
            let mut active = false;
            let mut ended = false;
            let mut visible = false;
            let mut last = 0;
            // 技能等级一的维持期分别为 30000、10000 和 3000 ms。收招后再推进到期。
            let clean = match skill {
                39 => 32000,
                91 => 12000,
                _ => 5000,
            };
            for now in (0..=1600).step_by(20).chain([clean]) {
                let p = &mut actor.player;
                let b = &mut p.skill_environment.bindings;
                if skill == 70 {
                    let key = b.keys[&(direction as i32)].key;
                    input
                        .primary
                        .set_key(key, now == 20 || (100..600).contains(&now));
                } else {
                    input.primary.set_key(b.shortcuts[0], now == 20);
                }
                let held = b.sample(&mut input, &mut p.runtime, true);
                p.update(now, &held, Some(room.world.collision_map()))?;
                p.apply_local_notifications()?;
                p.advance_particles(&assets.pvf)?;
                let pos = p.runtime.position();
                let state = p.runtime.action.state;
                let running = state == CharacterState::Running;
                let layers = p.effects.animations.iter().filter(|e| e.attached).count();
                let particles = p.particles.particles.len();
                let objects = p.objects.instances.len();
                let graphics = p.objects.effects.len();
                let bonus = p
                    .runtime
                    .common_skills
                    .changes()
                    .any(|c| c.kind == 0 && !c.percent && c.value > 0.);
                let remaining = p
                    .runtime
                    .common_skills
                    .timed_statuses(now)
                    .find(|(id, _, _)| *id == i32::from(skill))
                    .map_or(0, |(_, ms, _)| ms);
                let phase = if now == clean {
                    assert_eq!(state, CharacterState::Standing);
                    assert_eq!(
                        objects + layers + graphics + particles,
                        0,
                        "{skill} {right}"
                    );
                    assert_eq!(remaining, 0);
                    if skill == 70 {
                        assert!(!bonus);
                    }
                    "clean"
                } else if skill == 70 {
                    if running && !started {
                        started = true;
                        "start"
                    } else if running && !active && bonus && particles > 0 && graphics > 0 {
                        active = true;
                        "active"
                    } else if active && !running && !ended && bonus && layers > 0 {
                        ended = true;
                        "end"
                    } else {
                        continue;
                    }
                } else if now == 20 {
                    assert_eq!(state, CharacterState::Buff);
                    assert_eq!(layers, if skill == 39 { 3 } else { 1 });
                    assert_eq!(remaining, 0);
                    started = true;
                    "start"
                } else if now == 260 {
                    assert_eq!(state, CharacterState::Buff);
                    assert!(layers > 0);
                    active = true;
                    "active"
                } else if now == 1500 {
                    assert_eq!(state, CharacterState::Standing);
                    assert_eq!(layers, 0);
                    assert!(remaining > 0, "{skill} {right}");
                    ended = true;
                    "end"
                } else {
                    continue;
                };
                room.world.follow_world([pos[0], pos[1]]);
                let file = format!("{skill}-{right}-{quality}-{phase}.png");
                let pixels = super::strongest::render(
                    &room,
                    &mut actor,
                    &mut assets,
                    &mut font,
                    &mut retained,
                    &out.join(&file),
                    false,
                )?;
                if phase == "clean" {
                    assert_eq!(pixels, 0, "{file}");
                } else {
                    visible |= pixels > 0;
                }
                last = now;
                rows.push(serde_json::json!({"skill":skill,"right":right,"quality":quality,
                    "time":now,"phase":phase,"objects":objects,"particles":particles,"pixels":pixels,
                    "file":file,"attached":layers,"effects":graphics,"remaining":remaining,"position":pos}));
            }
            ensure!(
                started && active && ended && visible && last == clean,
                "{skill} {right} 起手={started} 持续={active} 收招={ended} 可见={visible}"
            );
        }
    }
    std::fs::write(out.join("frames.json"), serde_json::to_vec_pretty(&rows)?)?;
    Ok(())
}
