//! CNGunnerSubWeaponBullet 的 +194 生命周期。火焰使用主体的碰撞帧，光晕仅绘制。
use crate::global::animation::IsEnd;
use super::{AttachedAnimation, EffectClip, PassiveObject};
use anyhow::{Result, ensure};
use dnf_pvf::Archive;
use std::sync::Arc;

/// 普通和聚焦喷火器的主体与光晕按起手、循环、收招共用同一下标。
const FIRE_START: usize = 0;
const FIRE_LOOP: usize = 1;
const FIRE_END: usize = 2;

pub(crate) struct FireClips {
    body: [EffectClip; 3],
    glow: [EffectClip; 3],
}
impl FireClips {
    /// 67BC03…67BD75，普通喷火器和聚焦喷火器并不共用路径。
    pub(crate) fn load(a: &Archive) -> Result<Arc<Self>> {
        Ok(Arc::new(Self {
            body: [
                EffectClip::load(
                    a,
                    "character/gunner/effect/animation/subweapon/flamethrower/fire_start.ani",
                )?,
                EffectClip::load(
                    a,
                    "character/gunner/effect/animation/subweapon/flamethrower/fire_loop.ani",
                )?,
                EffectClip::load(
                    a,
                    "character/gunner/effect/animation/subweapon/flamethrower/fire_end.ani",
                )?,
            ],
            glow: [
                EffectClip::load(
                    a,
                    "character/gunner/effect/animation/subweapon/flamethrower/fire_glow_start.ani",
                )?,
                EffectClip::load(
                    a,
                    "character/gunner/effect/animation/subweapon/flamethrower/fire_glow_loop.ani",
                )?,
                EffectClip::load(
                    a,
                    "character/gunner/effect/animation/subweapon/flamethrower/fire_glow_end.ani",
                )?,
            ],
        }))
    }
    /// 67BD8B…67BF1B 聚焦火焰与发光层均由 22204 持有。
    pub(crate) fn focused(a: &Archive) -> Result<Arc<Self>> {
        Ok(Arc::new(Self {
            body: [
                EffectClip::load(
                    a,
                    "character/gunner/effect/animation/subweapon/flamethrowerboost/fire_start.ani",
                )?,
                EffectClip::load(
                    a,
                    "character/gunner/effect/animation/subweapon/flamethrowerboost/fire_loop.ani",
                )?,
                EffectClip::load(
                    a,
                    "character/gunner/effect/animation/subweapon/flamethrowerboost/fire_end.ani",
                )?,
            ],
            glow: [
                EffectClip::load(
                    a,
                    "character/gunner/effect/animation/subweapon/flamethrowerboost/fire_glow_start.ani",
                )?,
                EffectClip::load(
                    a,
                    "character/gunner/effect/animation/subweapon/flamethrowerboost/fire_glow_loop.ani",
                )?,
                EffectClip::load(
                    a,
                    "character/gunner/effect/animation/subweapon/flamethrowerboost/fire_glow_end.ani",
                )?,
            ],
        }))
    }
    /// 67BEE6、67B969、67BA67，每次仅替换本实例的动画，附层横向偏移由绘制器随朝向展开。
    fn select(&self, object: &mut PassiveObject, phase: usize, now: i32) -> Result<()> {
        object.play_effect_motion(&self.body[phase], now)?;
        let g = &self.glow[phase];
        object.attached.push(AttachedAnimation {
            path: g.path.into(),
            clock: g.start(now)?,
            offset: if object.definition.index==22201 {[150, 0]} else {[0,0]},
            layer: 1,
            scale: 1.,
            ground: false,
        });
        Ok(())
    }
}

pub(crate) use super::launcher::SteyrClips;
pub(super) enum Bullet {
    Steyr(super::launcher::Steyr),
    Cannon(super::launcher_cannon::Ball),
    Flame {
        clips: Arc<FireClips>,
        phase: usize,
        interval: i32,
        next: i32,
        limit: i32,
        firing: bool,
        offset: Option<crate::physics::RelativePosition>,
    },
    Aerial {
        target: [u16; 2],
        delay: i32,
    },
}
impl PassiveObject {
    /// 67AFDE 的 B2FA40 指定重开攻击历史的时间，切换主体时不另开一次。
    pub(crate) fn start_subweapon_flame(
        &mut self,
        clips: Arc<FireClips>,
        interval: i32,
        limit: i32,
        now: i32,
    ) -> Result<()> {
        ensure!(interval > 0 && limit > 0, "invalid flame interval");
        clips.select(self, FIRE_START, now)?;
        // 67AFDE 的首击和后续每个间隔共用一个接收记录，三段换图不重新计次。
        self.begin_contact_series(1 + (limit / interval) as usize);
        self.sub_weapon = Some(Box::new(Bullet::Flame {
            clips,
            phase: FIRE_START,
            interval,
            next: interval,
            limit,
            firing: true,
            offset: None,
        }));
        Ok(())
    }
    /// 7106EA、944FEC → 521B70 只为聚焦喷火器绑定施放者，普通喷火器固定在原地。
    pub(crate) fn follow_flame(&mut self, parent: [i32; 3]) {
        let point = self.position();
        if let Some(Bullet::Flame { offset, .. }) = self.sub_weapon.as_deref_mut() {
            *offset = Some(crate::global::motion::moveWithParent(point, parent));
        }
    }
    /// 67C210 的来源动作门只在退出时关闭，之后由火焰自身的末段负责注销。
    pub(crate) fn detach_flame(&mut self) {
        if let Some(Bullet::Flame { firing, .. }) = self.sub_weapon.as_deref_mut() {
            *firing = false;
        }
    }
    /// 67B6A3 关闭普通判交，命中只由 4FAF50 发起。接收端预先绑定来源，不等待本地经过发射延迟。
    pub(crate) fn start_aerial(&mut self, target: [u16; 2], close: bool, receive: bool) {
        // 15 和 13 可以同帧到达。副本只接受已经绑定的直接命中，控制端等弹体飞到再判定。
        self.attack_enabled = receive;
        self.sub_weapon = Some(Box::new(Bullet::Aerial {
            target,
            delay: if close { 0 } else { 50 },
        }));
        if receive {
            // 远端的 13 可能先于本地 50ms 到达，先登记身份，子弹仍按本机运动时钟飞行。
            self.bind_aerial(target);
        }
    }
    /// 67B73A…67B7DA，点坐标来自此刻的实际运动位置。接收方只核验，不能再发起命中。
    fn bind_aerial(&mut self, target: [u16; 2]) {
        let [x, y, z] = self.position();
        let position = [x + if self.motion.right { 20 } else { -20 }, y, z + 20];
        self.bind_single_contact(
            target,
            crate::collision::CollisionBox {
                origin: position.map(|x| x as f32),
                size: [0.; 3],
            },
            [1, 1],
        );
    }
    /// 67B630、67B866…67BAC9，发射者被打断时停发，起手结束才进末段，末段播完才清理。
    pub(super) fn advance_sub_weapon(&mut self, now: i32, alive: bool, parent:[i32;3]) -> Result<()> {
        let age = now.wrapping_sub(self.motion.spawn.at);
        let controlling = self.native_controls();
        let Some(state) = self.sub_weapon.as_deref_mut() else {
            return Ok(());
        };
        match state {
            Bullet::Steyr(_) | Bullet::Cannon(_) => {},
            Bullet::Aerial { target, delay } => {
                if age >= *delay {
                    let target = *target;
                    self.sub_weapon = None;
                    self.animation = None;
                    self.motion_path = None;
                    self.attack_enabled = true;
                    if !self.remote {
                        self.bind_aerial(target);
                    }
                }
            }
            Bullet::Flame {
                phase,
                clips,
                interval,
                next,
                limit,
                firing,
                offset,
            } => {
                if let Some(delta) = offset.as_ref() {
                    self.motion.position = delta.resolve(parent);
                }
                if age >= *next {
                    self.history.reset_for_attack();
                    *next = next.wrapping_add(*interval);
                }
                *firing &= alive;
                let finished = self.animation.as_ref().is_some_and(|a| IsEnd(a));
                let new_phase = match *phase {
                    FIRE_START if finished => {
                        if *firing {
                            FIRE_LOOP
                        } else {
                            FIRE_END
                        }
                    }
                    FIRE_LOOP if !*firing
                        || age.saturating_add(clips.body[FIRE_END].clip.duration_ms()) >= *limit =>
                    {
                        FIRE_END
                    }
                    // 67B8D6…67B927 的 +170 还要求来源已停发且本席有控制权。
                    // 命中停顿可使主体晚于末段结束，接收方则继续等控制席的 17。
                    FIRE_END if finished && !*firing && controlling => return self.destroy(),
                    _ => return Ok(()),
                };
                *phase = new_phase;
                let clips = clips.clone();
                clips.select(self, new_phase, now)?;
            }
        }
        Ok(())
    }
}
