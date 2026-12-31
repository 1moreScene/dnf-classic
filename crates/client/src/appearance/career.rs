//! 转职表现共用成长编号。装备层按主体动作换帧，粒子和独立动画随角色进入及离开场景。
use crate::{assets::Assets, scene::Scene};
use anyhow::Result;
use dnf_game::{
    character::movement::MovementDirection,
    particle::Emitter,
    particle_scene::{GraphicSource, ParticleParent, ParticleScene},
};
use dnf_pvf::ui::{Control, Parameters};
use std::sync::Arc;

/// 4DCAD0..4DCBC7 返回未注册的装备脚本，男女枪手在 EQU 内再按 animation job 分组。
pub(super) fn avatar(job: u8, grow: u8) -> Option<&'static str> {
    Some(match (job, grow) {
        (0, 1) => "equipment/character/swordman/growtype/weaponmaster.equ",
        (0, 3) => "equipment/character/swordman/growtype/berserker.equ",
        (0, 4) => "equipment/character/swordman/growtype/asura.equ",
        (1, 2) => "equipment/character/fighter/growtype/striker.equ",
        (1, 3) => "equipment/character/fighter/growtype/streetfighter.equ",
        (1, 4) => "equipment/character/fighter/growtype/grabbler.equ",
        (2 | 5, 1) => "equipment/character/gunner/growtype/ranger.equ",
        (2 | 5, 2) => "equipment/character/gunner/growtype/launcher.equ",
        (2 | 5, 4) => "equipment/character/gunner/growtype/spitfire.equ",
        (3, 2) => "equipment/character/mage/growtype/summoner.equ",
        (3, 3) => "equipment/character/mage/growtype/battlemage.equ",
        (3, 4) => "equipment/character/mage/growtype/witch.equ",
        (4, 2) => "equipment/character/priest/growtype/infighter.equ",
        _ => return None,
    })
}

/// 按真实任务的成长结果装入地下城完整动作表，并核对时装隐藏与卸下恢复。
#[cfg(test)]
#[test]
fn career_actions() -> Result<()> {
    use super::AppearanceMotion;
    use crate::{action_test::ActionTest, actor_view::ActorView};
    use dnf_protocol::{Appearance, Character};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut count = 0;
    for job in 0..6 {
        let mut actor = ActionTest::load(&mut assets, job)?.actor;
        for grow in 1..=4 {
            if job == 4 && grow == 4 {
                continue;
            }
            let mut character = Character {
                job,
                growth: 16 | grow,
                level: 48,
                slot: 0,
                pvp_grade: 0,
                name: "职业核对".into(),
                appearance: vec![],
            };
            let mut view = ActorView::prepare(&mut assets, &mut actor, character.clone())?;
            view.advance_career(&mut actor, 0)?;
            view.advance_career(&mut actor, 500)?;
            let waiting = AppearanceMotion::load(&mut assets, &character, "[waiting motion]")?;
            assert_eq!(waiting.career, Some((job, grow)));
            let layers = |a: &AppearanceMotion| a.layers.iter().any(|p| p.contains("/growtype/"));
            assert_eq!(layers(&waiting), avatar(job, grow).is_some());
            if (job, grow) == (0, 1) {
                let arm = waiting.spectra.iter().find(|l| l.slot == 0x17).unwrap();
                assert_eq!((arm.color, arm.life), ([255, 255, 255, 150], 200));
                assert!(waiting.layers[arm.index].contains("/growtype/"));
                assert!(!waiting.weapon_layers.contains(&arm.index));
            }
            if matches!((job, grow), (2 | 5, 3)) {
                for path in MECHANIC_FRONT {
                    assets.animation(path)?;
                }
            }
            if job == 3 {
                let catalog = assets.equipment()?;
                let mut checked = 0;
                for (&id, item) in &catalog.0 {
                    let Some(a) = &item.avatar else { continue };
                    if a.hide_growtype_avatar.is_empty() {
                        continue;
                    }
                    character.appearance = vec![Appearance {
                        slot: item.slot,
                        item: id,
                        look: 0,
                        attribute: 0,
                        enchant: 0,
                    }];
                    let worn = AppearanceMotion::load(&mut assets, &character, "[waiting motion]")?;
                    assert_eq!(
                        worn.career.is_none(),
                        a.hide_growtype_avatar.contains(&i32::from(grow))
                    );
                    assert!(!layers(&worn));
                    character.appearance.clear();
                    let reset =
                        AppearanceMotion::load(&mut assets, &character, "[waiting motion]")?;
                    assert_eq!(reset.layers, waiting.layers);
                    checked += 1;
                }
                assert_eq!(checked, 3);
            }
            count += 1;
        }
    }
    assert_eq!(count, 23);
    Ok(())
}

/// 待机后在同一时刻平移和转身。存活粒子随脚底移动，停发后仍按原年龄结束。
#[cfg(test)]
#[test]
fn soulbringer_particles_follow_character() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let assets = Assets::open(&root)?;
    for left in [false, true] {
        let mut effect = Effects::load(&assets, Some((0, 2)))?;
        let mut particles = ParticleScene::default();
        let mut objects = dnf_game::passive_object::ObjectWorld::default();
        for now in (0..=400).step_by(20) {
            effect.advance(&mut particles, now, [80, 120, 0], left, true, MovementDirection::Stopped)?;
            particles.advance(&assets.pvf, &mut objects, now)?;
        }
        let before: Vec<_> = particles.particles.iter().map(|p| p.motion.spawn.position).collect();
        assert!(!before.is_empty());
        let delta = [if left { -52 } else { 52 }, 7, 11];
        effect.advance(&mut particles, 400, [80 + delta[0], 127, 11], !left, false,
            if left { MovementDirection::Left } else { MovementDirection::Right })?;
        particles.advance(&assets.pvf, &mut objects, 400)?;
        assert_eq!(particles.particles.len(), before.len());
        for (particle, old) in particles.particles.iter().zip(before) {
            assert_eq!(particle.motion.spawn.position, std::array::from_fn(|i| old[i] + delta[i] as f32));
        }
        // random range 还会改变每枚粒子的寿命，按 PTL 的最大偏移等到全部过期。
        let lifetime = particles.particles.iter().map(|p| {
            let doc = &p.document;
            doc.life.unwrap() * (1000 + doc.random_range * 10 / 2) / 1000
        }).max().unwrap();
        particles.advance(&assets.pvf, &mut objects, 400 + lifetime + 1)?;
        assert!(particles.particles.is_empty());
    }
    Ok(())
}

#[derive(Default)]
pub(crate) struct Effects {
    career: Option<(u8, u8)>,
    source: Option<Arc<GraphicSource>>,
    clocks: Vec<([i32; 3], Option<Emitter>)>,
    parent: ParticleParent,
    last: Option<i32>,
    alpha: i32,
    bob: i32,
    front: Option<bool>,
}

const MECHANIC_FRONT: &[&str] = &[
    "character/gunner/effect/animation/mechanicfront1.ani",
    "character/gunner/effect/animation/mechanicfront2.ani",
];

impl Effects {
    /// 4EB8F0、4B7137 和 4ECE60 以相对脚底的偏移发射。蓝拳左右两个实例独立计时。
    pub(crate) fn load(assets: &Assets, career: Option<(u8, u8)>) -> Result<Self> {
        let mut effect = Self {
            career,
            ..Default::default()
        };
        let (path, offsets): (_, &[[i32; 3]]) = match career {
            Some((0, 2)) => (
                "character/swordman/effect/particle/soulbringer.ptl",
                &[[0, -1, 70]],
            ),
            Some((1, 1)) => (
                "character/fighter/effect/particle/nenmaster.ptl",
                &[[0, -1, 55]],
            ),
            Some((3, 1)) => (
                "character/mage/effect/particle/elementalmaster.ptl",
                &[[0, -1, 20]],
            ),
            Some((4, 2)) => (
                "character/priest/effect/particle/infighter.ptl",
                &[[-9, 0, 100], [11, 0, 100]],
            ),
            _ => return Ok(effect),
        };
        effect.source = Some(GraphicSource::load(&assets.pvf, path)?);
        effect.clocks = offsets.iter().map(|&offset| (offset, None)).collect();
        Ok(effect)
    }

    /// 4EB969、456960 和 93C1E3 将宿主交给每个粒子。停发后仍须更新存活粒子的原点。
    pub(crate) fn advance(
        &mut self,
        particles: &mut ParticleScene,
        now: i32,
        [x, y, z]: [i32; 3],
        left: bool,
        idle: bool,
        horizontal: MovementDirection,
    ) -> Result<bool> {
        let previous = self.last.replace(now).unwrap_or(now);
        if let Some(source) = &self.source {
            self.parent.set([x, y, z]);
            for ([dx, dy, dz], clock) in &mut self.clocks {
                if !idle {
                    *clock = None;
                    continue;
                }
                let emitter = clock.get_or_insert_with(|| particles.emitter(now));
                let point = [x + if left { -*dx } else { *dx }, y + *dy, z + *dz];
                particles.emit_attached(source, emitter, point, now, &self.parent)?;
            }
        }
        let old = (self.alpha, self.bob, self.front);
        match self.career {
            // 7576C3..757752 使用 500ms 淡入和淡出，累计时间保留不足一个透明度单位的余数。
            Some((4, 1)) => {
                let elapsed = now.wrapping_sub(previous).clamp(0, 500);
                self.alpha = (self.alpha + if idle { elapsed } else { -elapsed }).clamp(0, 500);
            }
            // 6FEB53..6FEBA1 每五毫秒转一度。用场景时间保持离屏回放可重复。
            Some((2 | 5, 3)) => {
                // 6FEBA8..6FEBCC 在水平方向停止时用 stay 和角色朝向，移动时按方向选 front 和镜像。
                self.front = (horizontal != MovementDirection::Stopped)
                    .then_some(horizontal == MovementDirection::Left);
                let degrees = (now as u32 / 5) % 360;
                self.bob = (10.0 * dnf_game::global::math::Sin(dnf_game::global::math::ToRadian(degrees as f32))).round() as i32;
            }
            _ => {}
        }
        Ok(old != (self.alpha, self.bob, self.front))
    }

    /// 4B69E3、4B6AA1、6FE9F0、757630、7577E0。只有场景对象绘制独立动画，窗口裁剪仅取身体和装备层。
    pub(crate) fn draw(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        prefix: &str,
        [x, y]: [i32; 2],
        left: bool,
        behind: bool,
    ) -> Result<()> {
        let (paths, dx, height, alpha): (&[&str], _, _, _) = match (self.career, behind) {
            (Some((4, 1)), true) if self.alpha > 0 => (
                &["character/priest/effect/animation/crusader.ani"],
                0,
                0,
                (self.alpha * 255 / 500) as u8,
            ),
            (Some((4, 3)), false) => (
                &[
                    "character/priest/effect/animation/exorcist/normal.ani",
                    "character/priest/effect/animation/exorcist/dodge.ani",
                ],
                45,
                110,
                255,
            ),
            (Some((job @ (2 | 5), 3)), false) => (
                if self.front.is_some() {
                    MECHANIC_FRONT
                } else {
                    &[
                        "character/gunner/effect/animation/mechanicstay1.ani",
                        "character/gunner/effect/animation/mechanicstay2.ani",
                    ]
                },
                40,
                (if job == 5 { 140 } else { 150 }) + self.bob,
                255,
            ),
            _ => return Ok(()),
        };
        for (n, &path) in paths.iter().enumerate() {
            let pos = [x + if left { dx } else { -dx }, y - height];
            let id = scene.add_control(
                Control::new(
                    format!("{prefix}-career-{n}"),
                    pos,
                    Parameters::Animation { path: path.into() },
                )?,
                assets,
            )?;
            scene.use_game_animation(id, assets, self.front.unwrap_or(left))?;
            scene.set_alpha(id, alpha)?;
        }
        Ok(())
    }
}
