//! 54EFE2 → 54B540。沿用 Combo.img，按受击目标分别投影，不依赖评分面板开关。
use super::{ActiveCharacter, Assets, DungeonScene, Scene, gauge::COMBO};
use crate::layout::image;
use anyhow::Result;
use dnf_game::{numeric::truncate_i32, random::interpolate_curve};
use dnf_pvf::town::Layer;

/// 54B69C..54B75A 按画布宽度滑入、停留、滑出。透明度由取整后的位移反算。
fn sample(width: i32, age: i32) -> (i32, u8) {
    let enter = width + width / 2;
    let rest = width - enter;
    let (origin, distance, elapsed, leaving) = match age {
        0..200 => (width, enter, age, false),
        200..700 => return (rest, 255),
        _ => (rest, width, age - 700, true),
    };
    let travel = truncate_i32(interpolate_curve(0., distance as f32, elapsed, 200, true));
    let alpha = (255 * travel / distance) as u8;
    (origin - travel, if leaving { 255 - alpha } else { alpha })
}

/// 54B790 从投影位置减主体高度和 64。同一目标并发的图片按实际画布高度向上排开。
fn draw(
    scene: &mut Scene,
    assets: &mut Assets,
    target: [u16; 2],
    [x, y]: [i32; 2],
    height: i32,
    ages: [Option<i32>; 3],
) -> Result<()> {
    let mut top = y - height - 64;
    let mut first = true;
    for (frame, age) in [85, 86, 87].into_iter().zip(ages) {
        let Some(age) = age else { continue };
        let [width, h] = assets.sprite(COMBO, frame)?.canvas;
        if !first {
            top -= h;
        }
        first = false;
        let (dx, alpha) = sample(width, age);
        let name = format!("hit-label-{}-{}-{frame}", target[0], target[1]);
        let id = image(scene, assets, &name, COMBO, frame, [x + dx, top])?;
        scene.set_alpha(id, alpha)?;
    }
    Ok(())
}

impl DungeonScene {
    /// 本人、队员、APC 和怪物共用世界坐标与场景震动，只有存活的提示才查询图像。
    pub(super) fn draw_hit_labels(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        active: &ActiveCharacter,
    ) -> Result<()> {
        let battle = &self.combat.battle;
        let now = active.player.runtime.resources.now_ms;
        let screen = |position| self.world.screen_position(position, Layer::Normal);
        for player in std::iter::once(&active.player)
            .chain(self.others.iter().map(|m| &m.active.player))
            .chain(battle.apcs.iter().map(|a| &a.player))
        {
            let r = &player.runtime;
            let ages = r.damage.labels.ages(now);
            if ages.iter().any(Option::is_some)
                && let Some(id) = r.network_identity
            {
                draw(scene, assets, id, screen(r.position()), r.height, ages)?;
            }
        }
        for monster in &battle.monsters {
            let ages = monster.hit_labels().ages(now);
            if ages.iter().any(Option::is_some) {
                let height = monster.hit_height();
                draw(
                    scene,
                    assets,
                    monster.identity(),
                    screen(monster.position()),
                    height,
                    ages,
                )?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{canvas::Canvas, dungeon::meteor_test::setup, font::Font};

    /// 洛兰实景同时绘制敌我两组图片，校验位置、同击分行及回收前后的实际像素。
    #[test]
    fn hit_labels_scene() -> Result<()> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
        let mut assets = Assets::open(&root)?;
        let mut font = Font::new(assets.font()?)?;
        let (mut dungeon, mut active) = setup(&mut assets, 0)?;
        let [mx, my, _] = dungeon.combat.battle.monsters[0].position();
        dungeon.world.follow_world([mx, my]);
        let player = &mut active.player.runtime;
        let [sx, sy] = dungeon.world.screen_position([mx, my, 0], Layer::Normal);
        let near = if sx < 320 { sx + 160 } else { sx - 160 };
        let point = dungeon.world.ground_position([near, sy]);
        player.physics.axes[0].position = point[0] as f32;
        player.physics.axes[1].position = point[1] as f32;
        let id = player.network_identity.unwrap();
        let [x, y] = dungeon
            .world
            .screen_position(player.position(), Layer::Normal);
        let top = y - player.height - 64;
        player.damage.labels.hit(0, true, true);
        let m = &mut dungeon.combat.battle.monsters[0];
        let mob = m.identity();
        m.state = dnf_game::dungeon::battle::State::Attack(0);
        m.right = false;
        player.resources.facing = dnf_game::character::movement::MovementDirection::Right;
        player
            .resources
            .install_attack(Some(&dnf_game::attack::AttackInfo {
                attack_enemy: true,
                hit_direction: 2,
                absolute_damage: m.max_hp() * 10,
                ..Default::default()
            }));
        let packet = dnf_protocol::peer::HitPacket {
            attacker: id,
            target: mob,
            contact_x_bits: (m.position()[0] as f32).to_bits(),
            contact_remaining: [m.position()[1] as i16, 0, 1, 1, 1],
            stuck: false,
            random_seed: 0,
        };
        assert!(
            dungeon
                .combat
                .battle
                .receive_hit(&mut active.player, packet)?
        );
        let mut baseline = None;
        for t in [900, 0, 100, 250, 800] {
            active.player.runtime.resources.now_ms = t;
            let mut scene = dungeon.scene(&mut assets, &mut font, &active)?;
            let key =
                |target: [u16; 2], frame| format!("hit-label-{}-{}-{frame}", target[0], target[1]);
            for (target, frame) in [(id, 85), (id, 86), (mob, 85), (mob, 86), (mob, 87)] {
                assert_eq!(
                    scene.find_all(&key(target, frame)).len(),
                    usize::from(t < 900)
                );
            }
            if t == 250 {
                for frame in 85..=87 {
                    let [left, top] = scene.states[scene.find(&key(mob, frame))?.index()].position;
                    let view = scene.screen_view();
                    assert!((view.left..view.left + view.width).contains(&left) && (0..480).contains(&top));
                }
                let state = &scene.states[scene.find(&key(id, 85))?.index()];
                assert_eq!((state.position, state.alpha), ([x - 36, top], 255));
                let back = &scene.states[scene.find(&key(id, 86))?.index()];
                assert_eq!(back.position, [x - 56, top - 15]);
            }
            let mut canvas = Canvas::mobile()?;
            scene.render(&mut assets, &mut font, &mut canvas)?;
            if let Some(out) = std::env::var_os("DNF_HIT_LABEL_OUTPUT") {
                canvas.save(&std::path::Path::new(&out).join(format!("labels-{t}.png")))?;
            }
            if let Some(before) = &baseline {
                assert_eq!(&canvas.pixels != before, t > 0);
            } else {
                baseline = Some(canvas.pixels);
            }
        }
        Ok(())
    }
}
