//! 转职表现共用成长编号。装备层按主体动作换帧，粒子和独立动画随角色进入及离开场景。
use dnf_game::jobs::constants::job;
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
    Some(match (i32::from(job), grow) {
        (job::SWORDMAN, job::swordman::WEAPON_MASTER) => "equipment/character/swordman/growtype/weaponmaster.equ",
        (job::SWORDMAN, job::swordman::BERSERKER) => "equipment/character/swordman/growtype/berserker.equ",
        (job::SWORDMAN, job::swordman::ASURA) => "equipment/character/swordman/growtype/asura.equ",
        (job::FIGHTER, job::fighter::STRIKER) => "equipment/character/fighter/growtype/striker.equ",
        (job::FIGHTER, job::fighter::BRAWLER) => "equipment/character/fighter/growtype/streetfighter.equ",
        (job::FIGHTER, job::fighter::GRAPPLER) => "equipment/character/fighter/growtype/grabbler.equ",
        (job::GUNNER | job::AT_GUNNER, job::gunner::RANGER) => "equipment/character/gunner/growtype/ranger.equ",
        (job::GUNNER | job::AT_GUNNER, job::gunner::LAUNCHER) => "equipment/character/gunner/growtype/launcher.equ",
        (job::GUNNER | job::AT_GUNNER, job::gunner::SPITFIRE) => "equipment/character/gunner/growtype/spitfire.equ",
        (job::MAGE, job::mage::SUMMONER) => "equipment/character/mage/growtype/summoner.equ",
        (job::MAGE, job::mage::BATTLE_MAGE) => "equipment/character/mage/growtype/battlemage.equ",
        (job::MAGE, job::mage::WITCH) => "equipment/character/mage/growtype/witch.equ",
        (job::PRIEST, job::priest::MONK) => "equipment/character/priest/growtype/infighter.equ",
        _ => return None,
    })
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
    /// 按职业表的整数类型查询转职表现，缓存继续保存原字节。
    fn job_growth(&self) -> Option<(i32, u8)> {
        self.career.map(|(job, grow)| (i32::from(job), grow))
    }

    /// 4EB8F0、4B7137 和 4ECE60 以相对脚底的偏移发射。蓝拳左右两个实例独立计时。
    pub(crate) fn load(assets: &Assets, career: Option<(u8, u8)>) -> Result<Self> {
        let mut effect = Self {
            career,
            ..Default::default()
        };
        let (path, offsets): (_, &[[i32; 3]]) = match effect.job_growth() {
            Some((job::SWORDMAN, job::swordman::SOUL_BENDER)) => (
                "character/swordman/effect/particle/soulbringer.ptl",
                &[[0, -1, 70]],
            ),
            Some((job::FIGHTER, job::fighter::NEN_MASTER)) => (
                "character/fighter/effect/particle/nenmaster.ptl",
                &[[0, -1, 55]],
            ),
            Some((job::MAGE, job::mage::ELEMENTAL_MASTER)) => (
                "character/mage/effect/particle/elementalmaster.ptl",
                &[[0, -1, 20]],
            ),
            Some((job::PRIEST, job::priest::MONK)) => (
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
        match self.job_growth() {
            // 7576C3..757752 使用 500ms 淡入和淡出，累计时间保留不足一个透明度单位的余数。
            Some((job::PRIEST, job::priest::CRUSADER)) => {
                let elapsed = now.wrapping_sub(previous).clamp(0, 500);
                self.alpha = (self.alpha + if idle { elapsed } else { -elapsed }).clamp(0, 500);
            }
            // 6FEB53..6FEBA1 每五毫秒转一度。用场景时间保持离屏回放可重复。
            Some((job::GUNNER | job::AT_GUNNER, job::gunner::MECHANIC)) => {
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
        let (paths, dx, height, alpha): (&[&str], _, _, _) = match (self.job_growth(), behind) {
            (Some((job::PRIEST, job::priest::CRUSADER)), true) if self.alpha > 0 => (
                &["character/priest/effect/animation/crusader.ani"],
                0,
                0,
                (self.alpha * 255 / 500) as u8,
            ),
            (Some((job::PRIEST, job::priest::EXORCIST)), false) => (
                &[
                    "character/priest/effect/animation/exorcist/normal.ani",
                    "character/priest/effect/animation/exorcist/dodge.ani",
                ],
                45,
                110,
                255,
            ),
            (Some((job @ (job::GUNNER | job::AT_GUNNER), job::gunner::MECHANIC)), false) => (
                if self.front.is_some() {
                    MECHANIC_FRONT
                } else {
                    &[
                        "character/gunner/effect/animation/mechanicstay1.ani",
                        "character/gunner/effect/animation/mechanicstay2.ani",
                    ]
                },
                40,
                (if job == job::AT_GUNNER { 140 } else { 150 }) + self.bob,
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

#[cfg(test)]
include!("career_test.rs");
