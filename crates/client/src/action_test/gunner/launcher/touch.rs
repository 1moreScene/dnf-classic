//! 男女枪炮师双指触屏回放。只发送触点，由 Pad 解析方向、快捷键、蓄力和中断。
use super::*;
use crate::{
    action_test::gunner_launcher_laser_touch::{draw, hand_cannon},
    touch_pad::Pad,
    window::TouchPhase::{Ended, Moved, Started},
};

/// 以真实技能环同步的槽方向确定滑动终点。刺弹炮保留触点，量子爆弹在滑动后直接松开。
fn select(pad: &mut Pad, id: i32) -> Result<[i32; 2]> {
    let ([x, y, size], dir) = pad
        .rings
        .groups()
        .iter()
        .find_map(|g| {
            g.slots.iter().enumerate().find_map(|(d, s)| {
                s.as_ref()
                    .filter(|s| s.id == id && s.charge == (id == 75) && s.reason.is_none())
                    .map(|_| (g.geometry, d))
            })
        })
        .with_context(|| format!("未找到技能环槽 {id}，当前环为 {:?}", pad.inspect()))?;
    let [dx, dy] = [[0, -1], [1, 0], [0, 1], [-1, 0]][dir];
    let end = [x + dx * size / 3, y + dy * size / 3];
    assert!(pad.event(1, Started, Some([x, y])));
    assert!(pad.event(1, Moved, Some(end)));
    if id == 45 {
        assert!(pad.event(1, Ended, Some(end)));
    }
    Ok(end)
}

/// 两向各保留瞄准、预警和爆炸。刺弹炮一向提前松手，另一向持续按住直至母弹自行分离。
#[test]
fn gunner_launcher_bomb_touch() -> Result<()> {
    bomb_touch(2)
}

/// 女枪手保持相同触点序列，分别断言 AT 母弹和 AT 爆炸主体。
#[test]
fn at_launcher_bomb_touch() -> Result<()> {
    bomb_touch(5)
}

/// 独立角色沿自身技能和动作表运行。两职业的准星、时序、技能环及局部重绘均走相同入口。
fn bomb_touch(job: u8) -> Result<()> {
    let main = if job == 5 { 22260 } else { 22240 };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.touch_controls = true;
    for name in [
        "dungeon-noirpera-apc",
        "town-area",
        "game-ui",
        "skill-quickslot",
        "gunner-launcher",
    ] {
        assets.mount(&format!("{name}-resources.json"))?;
    }
    let mut font = Font::new(assets.font()?)?;
    let catalog = assets.equipment()?;
    let rules = dnf_game::character::equipment::EquipmentRules::load(&assets.pvf)?;
    for skill in [45, 75] {
        for (direction, sign, face) in [
            ("right", 1, MovementDirection::Right),
            ("left", -1, MovementDirection::Left),
        ] {
            let skills = [[12, 5], [39, 5], [40, 5], [skill as u8, 3]];
            let mut game = hand_cannon(&mut assets, &catalog, &rules, job, skill, &skills, face)?;
            let [x, y] = game.world.entry.position;
            let mut dev = BindingInputContext::default();
            let mut pad = Pad::default();
            let mut canvas = Canvas::desktop()?;
            let mut replay =
                |game: &mut ActionTest, pad: &mut Pad, assets: &mut Assets, stage: &str| {
                    draw(
                        game,
                        assets,
                        &mut font,
                        pad,
                        &mut canvas,
                        &format!("{skill}-{direction}-{stage}"),
                    )
                };
            replay(&mut game, &mut pad, &mut assets, "ready")?;
            let end = select(&mut pad, skill)?;
            let center: [i32; 2] =
                serde_json::from_value(pad.inspect().unwrap()["center"].clone())?;
            let mut mark = None;
            let mut launched = None;
            let mut trigger = None;
            let mut hit = false;
            let mut locked = false;
            let mut charging = false;
            for now in (10..=5000).step_by(10) {
                if skill == 45 {
                    if now == 30 {
                        assert!(pad.event(2, Started, Some(center)));
                        assert!(pad.event(2, Moved, Some([center[0] + 32 * sign, center[1] - 32])));
                    }
                    if now == 210 {
                        assert!(pad.event(2, Ended, None));
                    }
                }
                let p = &mut game.actor;
                let (order, geo) = pad.ring_layout();
                pad.rings.sync(p, true, order, geo);
                let mut event = pad.sample();
                event.bind(&mut dev, &p.skill_environment.bindings);
                let held = p
                    .skill_environment
                    .bindings
                    .sample(&mut dev, &mut p.runtime, true);
                event.apply_context(p, dev.primary.window_active);
                p.runtime.set_stick(event.stick.filter(|_| !held.is_empty()));
                p.update(now, &held, Some(game.world.collision_map()))?;
                p.apply_local_notifications()?;
                p.advance_particles(&assets.pvf)?;
                pad.rings.sync(p, true, order, geo);
                let mut stage = None;
                if let Some(e) = p
                    .runtime
                    .cursor_effects()
                    .find(|e| e.path.ends_with("gunneraimpointmark.ani"))
                {
                    mark = Some(e.position);
                    if now == 180 {
                        stage = Some("cursor");
                    }
                }
                if skill == 75 && pad.rings.groups().iter().any(|g| g.locked)
                    && let Some(hold) = p.skill_hold(75).filter(|h| h.active)
                {
                    if !locked {
                        locked = true;
                        stage = Some("draw");
                    } else if !charging && hold.progress >= 0.5 {
                        assert!(pad.rings.groups().iter().any(|g| g.locked && g.progress == hold.progress));
                        charging = true;
                        stage = Some("charging");
                    }
                }
                for o in &p.objects.instances {
                    match o.definition.index {
                        48012 if launched.is_none() => {
                            let pos = mark.context("量子爆弹未进入触屏瞄准")?;
                            assert_eq!(pos, o.position());
                            assert!((pos[0] - i32::from(x)) * sign > 0 && pos[1] < i32::from(y));
                            launched = Some(now);
                            stage = Some("warning");
                        }
                        n if n == main && launched.is_none() => {
                            launched = Some(now);
                            stage = Some("launch");
                        }
                        n if n == main && o.received_state == Some(3) && trigger.is_none() => {
                            trigger = Some(now);
                            stage = Some("split");
                        }
                        _ => {}
                    }
                }
                if !hit && if job == 5 {
                    super::super::at_launcher_grenade::focus(skill, p)
                } else {
                    focus(skill, p)
                } {
                    hit = true;
                    stage = Some("explosion");
                }
                if let Some(stage) = stage {
                    replay(&mut game, &mut pad, &mut assets, stage)?;
                    // 先绘制拔枪动作和按下的技能环，右向在已发动后抬手，左向保持到分离。
                    if stage == "draw" && sign > 0 {
                        assert!(pad.event(1, Ended, Some(end)));
                    }
                }
                if hit
                    && game.actor.objects.instances.is_empty()
                    && game.actor.runtime.action.state == CharacterState::Standing
                {
                    break;
                }
            }
            assert!(
                hit && launched.is_some() && game.actor.objects.instances.is_empty(),
                "{skill}-{direction}"
            );
            if skill == 75 {
                let s = &game.actor.runtime.skills.skills[&skill];
                assert!(locked);
                assert_eq!(charging, sign < 0);
                assert_eq!(
                    trigger.context("触屏未分离")? - launched.unwrap(),
                    s.static_data(if sign > 0 { 2 } else { 3 }, None)
                );
            }
            assert!(!pad.rings.groups().iter().any(|g| g.locked));
            replay(&mut game, &mut pad, &mut assets, "end")?;
        }
    }
    Ok(())
}
