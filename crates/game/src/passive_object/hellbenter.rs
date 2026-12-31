//! 642020、642710、6431E0。同一物件保留网络身份，三段分别使用 OBJ 的主动画和附层。

const COLUMN_START: u8 = crate::passive_object::state::FIRST_CUSTOM;
const COLUMN_LOOP: u8 = 3;
const COLUMN_END: u8 = 4;

use crate::global::animation::GetFrameStartTime;
use crate::global::attack::SetCurrentAttackPower;
use super::*;
use crate::particle_scene::{GraphicSource, MotionEmitter};
use factory::Class;

pub(super) struct Sources {
    column: Arc<GraphicSource>,
    disappear: Arc<GraphicSource>,
    explosion: Vec<Arc<GraphicSource>>,
}

impl Sources {
    /// 64307E、6430DC、643147 共用 PTL，五组爆炸只装入四份资源。
    pub(super) fn load(a: &Archive) -> Result<Self> {
        let mut column = crate::global::particle::CreateParticleCreater(
            a,
            "passiveobject/character/swordman/particle/hellbenterloop.ptl",
        )?;
        let source = Arc::make_mut(&mut column);
        source.replace_images(
            "character/swordman/effect/hellbenter/particle-n.img".into(),
            6,
            1.,
        );
        source.image_layer(
            a,
            "passiveobject/character/swordman/animation/hellbenterfinish/loopparticle2.ani",
            "character/swordman/effect/hellbenter/particle-d.img",
        )?;
        Ok(Self {
            column,
            disappear: crate::global::particle::CreateParticleCreater(
                a,
                "passiveobject/character/swordman/particle/hellbenterdisappear.ptl",
            )?,
            explosion: (1..=4)
                .map(|n| {
                    crate::global::particle::CreateParticleCreater(
                        a,
                        &format!("passiveobject/common/particle/noneexplosionparticle{n}.ptl"),
                    )
                })
                .collect::<Result<_>>()?,
        })
    }
}

#[derive(Clone, Copy)]
pub(super) struct Column {
    stage: u8,
    radius: i32,
    final_damage: i32,
    duration: i32,
    scale: f32,
    until: i32,
}

impl PassiveObject {
    /// 6431E0 的状态 2、3、4。换主动作时重建该段附层，动作零持续到循环结束。
    fn column_motion(&mut self, stage: u8, now: i32, scale: f32) -> Result<()> {
        let def = self.definition.clone();
        let Class::Hellbenter(clips, _, sources) = &def.class else {
            anyhow::bail!("invalid column")
        };
        let (body, layers): (usize, &[usize]) = match stage {
            COLUMN_START => (4, &[0, 1, 2, 3]),
            COLUMN_LOOP => (6, &[5, 7]),
            COLUMN_END => (9, &[8]),
            _ => anyhow::bail!("invalid column state"),
        };
        let keep = (stage == COLUMN_LOOP)
            .then(|| self.attached.iter().position(|x| x.path == clips[0].path))
            .flatten()
            .map(|i| self.attached.remove(i));
        let m = &clips[body];
        self.install_motion(m.path.clone(), Some(m.clip.clone()), now)?;
        self.scale_motion(scale)?;
        // 643181 只覆盖动作 6、8、9。附层在创建实例时应用同一运行时覆盖。
        if matches!(body, 6 | 9) {
            self.animation
                .as_mut()
                .context("missing column motion")?
                .set_flip_type(1);
        }
        let [x, y, z] = self.position();
        if stage == COLUMN_LOOP {
            crate::global::particle::AddParticleObject(MotionEmitter::new(
                &sources.column,
                [x, y + 1, z + 10],
                scale,
                now,
            ), &mut self.motion_emitters);
        } else if stage == COLUMN_END {
            crate::global::particle::AddParticleObject(MotionEmitter::new(
                &sources.disappear,
                [x, y + 1, z + 200],
                scale,
                now,
            ), &mut self.motion_emitters);
            // DBAB68 的五个爆点，DBAB64 在生成运动块后单独放大其画面。
            for (dx, dz) in [(-159, 60), (-106, 136), (7, 18), (120, 114), (162, 43)] {
                let sign = if self.motion.right { 1 } else { -1 };
                let point = [
                    (x as f32 + (sign * dx) as f32 * scale) as i32,
                    y + 1,
                    (z as f32 + dz as f32 * scale) as i32,
                ];
                for source in &sources.explosion {
                    crate::global::particle::AddParticleObject(MotionEmitter::new(source, point, 2.5 * scale, now), &mut self.motion_emitters);
                }
            }
        }
        self.attached.extend(keep);
        for &i in layers {
            let mut layer = clips[i].start(now, 0.)?;
            // 6435C7..643666、6432CF..6432F6 调用 +104 的第六参由 4A8C30 写入节点 +19。
            // 三层地裂及消失附层进地面遍历。阶段三沿用动作零的原实例和标志。
            layer.ground = matches!(i, 0..=2 | 8);
            if i == 8 {
                layer.clock.set_flip_type(1);
            }
            self.attached.push(layer);
        }
        Ok(())
    }

    /// 78BF9D 的两项整数、次数、缩放百分数和范围由同一次技能取值生成。
    pub(crate) fn install_column(&mut self, data: [u8; 12], now: i32) -> Result<()> {
        let final_damage = i32::from_le_bytes(data[..4].try_into()?);
        let duration = i32::from_le_bytes(data[4..8].try_into()?);
        let count = data[8];
        let scale = f32::from(data[9]) * 0.01;
        ensure!(
            count > 0 && duration > 0 && scale > 0.,
            "invalid column timing"
        );
        self.column_motion(COLUMN_START, now, scale)?;
        self.attack
            .as_mut()
            .context("missing column attack")?
            .damage = self.level as f32;
        self.attack_enabled = true;
        let a = self
            .animation
            .as_ref()
            .context("missing column animation")?;
        let start = GetFrameStartTime(a, 6);
        let interval = (GetFrameStartTime(a, 7) - start + duration) / i32::from(count);
        self.hit_reset = Some((now.wrapping_add(start + interval), interval, count - 1));
        self.column = Some(Column {
            stage: COLUMN_START,
            radius: i32::from(u16::from_le_bytes(data[10..12].try_into()?)),
            final_damage,
            duration,
            scale,
            until: 0,
        });
        self.outputs.push((
            self.id,
            self.position(),
            self.motion.right,
            Command::Shake([20, 100]),
        ));
        Ok(())
    }

    /// 642D5C..642EBD 取接触盒上距柱心最近的平面点，仅门控额外受击反应。
    pub(crate) fn column_contact(&self, bounds: crate::collision::CollisionBox) -> Option<bool> {
        let column = self.column?;
        let origin = self.position();
        let point = std::array::from_fn(|i| {
            let lo = bounds.origin[i];
            let hi = lo + bounds.size[i].max(0.);
            (origin[i] as f32).clamp(lo, hi) as i32
        });
        Some(crate::global::motion::GetDistanceObject(origin, point, false) <= column.radius)
    }

    /// 642F 段把阶段四作为解除标志传入 5C5CA0。
    pub(crate) fn column_finishing(&self) -> bool {
        self.column.is_some_and(|c| c.stage == COLUMN_END)
    }

    /// 642710 的持续时间从进入循环起算，最后一击重新开放命中，消失动作结束再注销。
    pub(super) fn advance_column(
        &mut self,
        now: i32,
        frame: Option<usize>,
        finished: bool,
    ) -> Result<()> {
        let Some(mut c) = self.column else {
            return Ok(());
        };
        if c.stage == COLUMN_START && !self.class_emitted && frame.is_some_and(|x| x >= 6) {
            self.outputs.push((
                self.id,
                self.position(),
                self.motion.right,
                Command::Shake([20, 100]),
            ));
            self.class_emitted = true;
        }
        match c.stage {
            COLUMN_START if finished => {
                self.column_motion(COLUMN_LOOP, now, c.scale)?;
                // 6435A2..6435AE，血柱使用独立的 10000 组。
                self.play_motion_sound(0x2710, "B_FIRE_COLUMN_LOOP");
                self.outputs.push((
                    self.id,
                    self.position(),
                    self.motion.right,
                    Command::Shake([2, c.duration]),
                ));
                c.until = now.wrapping_add(c.duration);
                c.stage = COLUMN_LOOP;
            }
            COLUMN_LOOP if now.wrapping_sub(c.until) >= 0 => {
                self.column_motion(COLUMN_END, now, c.scale)?;
                let Class::Hellbenter(_, atk, _) = &self.definition.class else {
                    unreachable!()
                };
                let mut attack = (**atk).clone();
                SetCurrentAttackPower(&mut attack, c.final_damage as f32);
                self.attack = Some(attack);
                self.hit_reset = None;
                self.history.reset_for_attack();
                self.outputs.push((
                    self.id,
                    self.position(),
                    self.motion.right,
                    Command::Shake([20, 200]),
                ));
                self.pending_flash = Some(crate::character::action_effects::FlashScreen {
                    origin: self.position(),
                    start: now,
                    spans: [70, 0, 70],
                    rgba: [255, 255, 255, 130],
                    effect: 2,
                    layer: dnf_pvf::town::Layer::Cover,
                });
                c.stage = COLUMN_END;
            }
            COLUMN_END if finished => return self.destroy(),
            _ => {}
        }
        self.column = Some(c);
        self.reset_timed_hits(now);
        Ok(())
    }

    /// B2FAA0 到期只推进一个间隔，独立于各对象的主体动作时钟。
    pub(super) fn reset_timed_hits(&mut self, now: i32) {
        if let Some((next, interval, remaining)) = self.hit_reset.as_mut()
            && *remaining > 0
            && now.wrapping_sub(*next) >= 0
        {
            self.history.reset_for_attack();
            *remaining -= 1;
            *next = next.wrapping_add(*interval);
        }
    }
}
