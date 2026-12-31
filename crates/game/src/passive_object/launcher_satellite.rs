//! 5F7F90 与 681EC0。唯一的 CNSateLaserManager 拥有攻击和寿命，CNSateLaser 仅负责图形。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Descending,
    Impact,
    Tracking,
}

use crate::global::animation::{
    AniLayerListSize, AnimationProc, GetDelaySum, GetFrameStartTime, IsEnd, ProcAnimation,
    Rewind, getAniLayerListObject,
};
use crate::global::attack::SetCurrentAttackPower;
use super::{
    AttachedAnimation, AttachedClip, EffectClip, ObjectDefinition, PassiveObject, WorldAnimation,
};
use crate::{
    action::{Key, Subject},
    interval_timer::IntervalTimer,
    particle::{ParticleMotion, Spawn},
    particle_scene::{GraphicSource, MotionEmitter},
    physics::round_coordinate,
    random::interpolate_range,
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::{Archive, particle::ParticleDocument};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub(crate) struct Parameters {
    pub life: i32,
    pub initial: i32,
    pub sustained: i32,
    pub interval: u16,
    pub count: u8,
    pub warning: u16,
    pub speed: [u16; 2],
    pub accuracy: f32,
    pub shake: Option<[i32; 2]>,
}

impl Parameters {
    /// 719237…7192F3 与 680610…6807ED 依次为两双字、一字、一字节、三字及可选单精度。
    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut data = self.initial.to_le_bytes().to_vec();
        data.extend(self.sustained.to_le_bytes());
        data.extend(self.interval.to_le_bytes());
        data.push(self.count);
        data.extend(self.warning.to_le_bytes());
        for n in self.speed {
            data.extend(n.to_le_bytes());
        }
        if self.accuracy != 0. {
            data.extend((-self.accuracy).to_le_bytes());
        }
        data
    }
}

pub(crate) struct Resources {
    motion: [AttachedClip; 2],
    warning: EffectClip,
    crash: [EffectClip; 2],
    laser: EffectClip,
    tile: EffectClip,
    ground: [EffectClip; 2],
    orbit: ParticleDocument,
    burn: Arc<GraphicSource>,
    direction: i32,
    target: i32,
    hp_bonus: i32,
    alpha: [u8; 2],
    size: [f32; 2],
}

impl Resources {
    /// 680810…6808BF 读取 SD；两张攻击动作按 OBJ 下标预载，图形不参与判交。
    pub(crate) fn load(a: &Archive, d: &ObjectDefinition) -> Result<Arc<Self>> {
        let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/gunner.sd")?)?;
        let load = |index: usize| {
            AttachedClip::load(
                a,
                &d.owner,
                d.document.motions.get(index).context("卫星射线缺少动作")?,
                0,
                0,
            )
        };
        let orbit = crate::global::particle::GetParticleInfo(a, "passiveobject/character/gunner/particle/satelaser.ptl")?;
        ensure!(
            orbit.diagnostics.is_empty() && orbit.changing_term > 0,
            "卫星射线运动参数无效"
        );
        let mut burn = crate::global::particle::CreateParticleCreater(
            a,
            "passiveobject/character/gunner/particle/satelaserburn.ptl",
        )?;
        let mark = EffectClip::load(
            a,
            "passiveobject/character/gunner/animation/satelaserburn.ani",
        )?;
        Arc::make_mut(&mut burn).oriented_layer(mark.path, mark.clip, 1, 0.);
        let size = [
            *sd.floats
                .get("sl start size rate")
                .context("缺少起始比例")?,
            *sd.floats.get("sl end size rate").context("缺少结束比例")?,
        ];
        ensure!(size.iter().all(|n| *n > 0.), "卫星射线比例无效");
        Ok(Arc::new(Self {
            motion: [load(0)?, load(1)?],
            warning: EffectClip::load(
                a,
                "passiveobject/character/gunner/animation/satelaserwarning.ani",
            )?,
            crash: [
                EffectClip::load(
                    a,
                    "passiveobject/character/gunner/animation/satelasercrash.ani",
                )?,
                EffectClip::load(
                    a,
                    "passiveobject/character/gunner/animation/satelasercrashdust.ani",
                )?,
            ],
            laser: EffectClip::load(a, "passiveobject/character/gunner/animation/satelaser.ani")?,
            tile: EffectClip::load(
                a,
                "passiveobject/character/gunner/animation/satelasertile.ani",
            )?,
            ground: [
                EffectClip::load(
                    a,
                    "passiveobject/character/gunner/animation/satelaserfloor.ani",
                )?,
                EffectClip::load(
                    a,
                    "passiveobject/character/gunner/animation/satelaserspark.ani",
                )?,
            ],
            orbit,
            burn,
            size,
            direction: sd.int("sl set direction term")?,
            target: sd.int("sl set target term")?,
            hp_bonus: sd.int("sl hp max distance bonus")?,
            alpha: [
                sd.int("sl start alpha")?.try_into()?,
                sd.int("sl end alpha")?.try_into()?,
            ],
        }))
    }
}

/// 680F10 按视口投影延伸同一张 Tile；共享一份动画时钟，屏幕外不再增加重复层。
fn tiles(
    node: &mut WorldAnimation,
    res: &Resources,
    now: i32,
    size: f32,
    width: f32,
    alpha: u8,
    origin_y: i32,
) -> Result<()> {
    let [_, y, z] = node.position;
    let dec = i32::from(size == res.size[0]);
    let base = round_coordinate(43. * size) - dec;
    let step = (round_coordinate(41. * size) - dec).max(1);
    let height = y - z + origin_y + 35;
    let count = 1 + (height - base - 1).max(0) as usize / step as usize;
    let image = [size * width, size];
    node.animation.setImageRate(image);
    node.animation.alpha_override = Some(alpha);
    let start = node
        .attached
        .iter()
        .position(|l| l.path == res.tile.path)
        .unwrap_or(AniLayerListSize(&node.attached));
    node.attached.truncate(start + count);
    for i in 0..count {
        if AniLayerListSize(&node.attached) == start + i {
            let clock = match getAniLayerListObject(&node.attached, start) {
                Some(first) => first.clock.clone(),
                None => res.tile.start(now)?,
            };
            node.attached.push(AttachedAnimation {
                offset: [0; 2],
                scale: 1.,
                ground: false,
                path: res.tile.path.into(),
                clock,
                layer: 1,
            });
        }
        let tile = &mut node.attached[start + i];
        tile.clock.alpha_override = Some(alpha);
        tile.clock.setImageRate(image);
        tile.offset[1] = -base - i as i32 * step;
    }
    Ok(())
}

/// 6802D0 取较慢的到达时间，方向只在控制席的计时点更改，物理步进归 522130。
fn velocity(from: [i32; 3], to: [i32; 3], speed: [u16; 2]) -> [f32; 3] {
    let delta = [to[0] - from[0], to[1] - from[1]];
    let time = (0..2)
        .filter_map(|i| (delta[i].abs() * 1000).checked_div(speed[i].into()))
        .max()
        .unwrap_or(0);
    let mut result = [0.; 3];
    if time > 0 {
        for i in 0..2 {
            if speed[i] > 0 {
                result[i] = delta[i] as f32 * 1000. / time as f32;
            }
        }
    }
    result
}

pub(crate) struct CNSateLaserManager {
    res: Arc<Resources>,
    params: Parameters,
    phase: Phase,
    hit: IntervalTimer,
    direction: IntervalTimer,
    last_target: i32,
    target: Option<Key>,
    crash: i32,
    moving: i32,
    fading: bool,
    beams: Vec<ParticleMotion>,
    origin_y: i32,
}

impl CNSateLaserManager {
    /// 680610 在初始化时安装第一击。预警只有显示层，首轮计时器在进入移动阶段后才检查。
    pub(crate) fn install(
        o: &mut PassiveObject,
        res: Arc<Resources>,
        p: &Parameters,
        now: i32,
    ) -> Result<()> {
        let atk = o.attack.as_mut().context("卫星射线缺少攻击资料")?;
        SetCurrentAttackPower(atk, p.initial as f32);
        atk.stuck -= p.accuracy;
        // 680421、680432 调 522130，控制端发送 04；接收端只安装相同物件的物理基准。
        o.enable_native_physics();
        o.native_hit_pause = Some(false);
        o.attack_enabled = false;
        let ani = o.animation.as_mut().context("卫星射线缺少预警")?;
        let speed = ani.clip.duration_ms() as f32 * 100. / f32::from(p.warning);
        Rewind(ani, now)?;
        ani.set_speed(speed)?;
        ProcAnimation(ani, now)?;
        let [x, y, z] = o.position();
        let mut warning = res
            .warning
            .CreateDrawOnlyObject(now, [x, y + 1, z + 1], o.motion.right)?;
        Rewind(&mut warning.animation, now)?;
        warning.animation.set_speed(speed)?;
        ProcAnimation(&mut warning.animation, now)?;
        o.scene_effects.push(warning);
        // 初击一次，追踪从首次检查立刻触发，到寿命结束前按 15h 间隔最多触发的次数。
        ensure!(p.interval > 0, "invalid satellite interval");
        let moving = p.life.saturating_sub(res.motion[0].clip.duration_ms()).max(0);
        o.begin_contact_series(1 + (moving as usize).div_ceil(usize::from(p.interval)));
        o.satellite = Some(Box::new(Self {
            phase: Phase::Descending,
            params: *p,
            hit: IntervalTimer::new(p.interval.into(), -1, false, true),
            direction: IntervalTimer::new(res.direction, -1, true, true),
            res,
            last_target: 0,
            target: None,
            crash: 0,
            moving: 0,
            fading: false,
            beams: vec![],
            origin_y: crate::world::WORLD_Y_OFFSET,
        }));
        Ok(())
    }

    /// 680D50 在清空原目标后只比较本次活动敌人，排除失去 +308 受击资格的对象。
    fn choose(&self, o: &PassiveObject, max: i32) -> Option<Key> {
        let scene = Subject {
            frame: 0,
            me: o.candidate(),
            objects: &o.scene,
            master: o.master,
            hit: None,
            attacker: None,
            removed: None,
        };
        let result = scene
            .enemies()
            .filter(|c| o.hold_targets.iter().any(|t| t.key == c.key && t.hittable))
            .filter_map(|c| {
                let bonus = c.max?.wrapping_mul(self.res.hp_bonus).checked_div(max)?;
                Some((
                    crate::global::motion::GetDistanceObject(o.position(), c.position, false).wrapping_sub(bonus),
                    c.key,
                ))
            })
            .min_by_key(|(cost, _)| *cost);
        result.map(|(_, key)| key)
    }

    /// 接收端与本机计时器共用 680610 冻结的持续伤害。
    pub(super) fn sustained_damage(&self) -> f32 {
        self.params.sustained as f32
    }

    /// 6812A9…681375 的目标周期按方向计时器的触发次数计数，命中周期与之无关。
    fn track(&mut self, o: &mut PassiveObject, now: i32, age: i32, reference: Option<i32>) {
        if o.native_controls() && age >= self.res.orbit.changing_term && self.direction.isOnEvent(now) {
            let position = |key| {
                o.scene
                    .iter()
                    .find(|t| t.key == key && t.alive)
                    .map(|t| t.position)
            };
            if self.target.and_then(position).is_none()
                || self.direction.count() >= self.last_target + self.res.target
            {
                self.target = reference.and_then(|hp| self.choose(o, hp));
                self.last_target = self.direction.count();
            }
            let next = self.target.and_then(position).map_or([0.; 3], |target| {
                velocity(o.position(), target, self.params.speed)
            });
            for (axis, speed) in next.into_iter().take(2).enumerate() {
                if crate::physics::control::velocity_changed(o.motion.velocity[axis], speed) {
                    o.motion.velocity[axis] = speed;
                }
            }
        }
        if self.hit.isOnEvent(now) {
            o.history.reset_for_attack();
            if self.hit.count() == 1
                && let Some(atk) = o.attack.as_mut()
            {
                SetCurrentAttackPower(atk, self.sustained_damage());
            }
        }
    }

    /// 6819D1…681D5D 两张独立 ANI 在原地播放，所有子光柱共用唯一一份父物件命中历史。
    fn impact(
        &mut self,
        o: &mut PassiveObject,
        now: i32,
        effects: &mut Vec<WorldAnimation>,
    ) -> Result<Option<[i32; 2]>> {
        self.phase = Phase::Impact;
        self.crash = now;
        o.attack_enabled = true;
        let a = &self.res.motion[0];
        o.install_motion(a.path.clone(), Some(a.clip.clone()), now)?;
        o.scene_effects.clear();
        let [x, y, z] = o.position();
        for (n, clip) in self.res.crash.iter().enumerate() {
            let delta = n as i32 + 1;
            let mut f = clip.CreateDrawOnlyObject(now, [x, y + delta, z + delta], o.motion.right)?;
            f.scale = self.res.size[0];
            effects.push(f);
        }
        let count = i32::from(self.params.count);
        for _ in 0..count {
            let mut node =
                self.res
                    .laser
                    .CreateDrawOnlyObject(now, [x, y + count % 3 - 1, z], o.motion.right)?;
            tiles(
                &mut node,
                &self.res,
                now,
                self.res.size[0],
                1.,
                self.res.alpha[0],
                self.origin_y,
            )?;
            o.scene_effects.push(node);
        }
        o.class_sound("SATELLITE_FIRE");
        o.play_motion_sound(0, "SIZZLE_LOOP");
        Ok(self.params.shake)
    }

    /// 681870…6819CC 以 PTL 声明的正弦和余弦轴建立子运动块；仅运动期有地面火花和灼痕。
    fn start_tracking(&mut self, o: &mut PassiveObject, now: i32) -> Result<()> {
        self.phase = Phase::Tracking;
        self.moving = now;
        let a = &self.res.motion[1];
        // 680EB0 子光柱的组零只在 680AD8（阶段二）停止，父物件换动作时继续。
        let child_sound = o.motion_sound_group.take();
        o.install_motion(a.path.clone(), Some(a.clip.clone()), now)?;
        o.motion_sound_group = child_sound;
        for (i, node) in o.scene_effects.iter_mut().enumerate() {
            let spawn = Spawn {
                object: 0,
                at: now,
                position: node.position.map(|n| n as f32),
                rotation: [(i * 360 / usize::from(self.params.count)) as f32, 0., 0.],
                variation: Default::default(),
            };
            self.beams.push(ParticleMotion::new(spawn, o.motion.right));
            for (index, g) in self.res.ground.iter().enumerate() {
                node.attached.insert(
                    index,
                    AttachedAnimation {
                        offset: [0; 2],
                        scale: 1.,
                        ground: index == 0,
                        path: g.path.into(),
                        clock: g.start(now)?,
                        layer: 1,
                    },
                );
            }
            crate::global::particle::AddParticleObject(MotionEmitter::new(
                &self.res.burn,
                node.position,
                self.res.size[0],
                now,
            ), &mut o.motion_emitters);
        }
        o.add_motion_sound(10000, "SATELLITE_LOOP");
        Ok(())
    }

    /// 681375…6814C6 先按变化时间更新，再由最后五百毫秒的收束覆盖，不关闭持续攻击。
    fn render(&mut self, o: &mut PassiveObject, now: i32, age: i32, left: i32) -> Result<()> {
        let term = self.res.orbit.changing_term;
        let [a, b] = self.res.alpha;
        let [from, to] = self.res.size;
        let (alpha, size, width) = if left <= 500 {
            if !self.fading {
                self.fading = true;
                o.stop_motion_sound();
                o.class_sound("SATELLITE_BEAM_FADEOUT");
                o.motion_emitters.clear();
                for node in &mut o.scene_effects {
                    node.attached.retain(|l| l.path == self.res.tile.path);
                }
            }
            (
                interpolate_range(0., b as f32, left, 500) as u8,
                to,
                interpolate_range(0., 1., left, 500) as f32,
            )
        } else {
            (
                interpolate_range(a as f32, b as f32, age, term) as u8,
                interpolate_range(from, to, age, term) as f32,
                1.,
            )
        };
        let mut origin = o.motion.position;
        origin[1] += (self.params.count % 3) as f32 - 1.;
        for (i, (beam, node)) in self.beams.iter_mut().zip(&mut o.scene_effects).enumerate() {
            beam.step_from(&self.res.orbit, now, origin)?;
            node.position = beam.position.map(round_coordinate);
            if let Some(stream) = o.motion_emitters.get_mut(i) {
                crate::global::particle::SetCNRDObjectParticlePos(stream, node.position);
                stream.scale = size;
            }
            for layer in node
                .attached
                .iter_mut()
                .take_while(|l| l.path != self.res.tile.path)
            {
                layer.clock.setImageRate([size; 2]);
            }
            tiles(node, &self.res, now, size, width, alpha, self.origin_y)?;
        }
        Ok(())
    }

    /// +194 在公共更新完成后读取主体结束位，远端不重发控制请求，也不自行产生 17。
    pub(super) fn advance(
        &mut self,
        o: &mut PassiveObject,
        now: i32,
        reference: Option<i32>,
        effects: &mut Vec<WorldAnimation>,
    ) -> Result<Option<[i32; 2]>> {
        for f in &mut o.scene_effects {
            if self.phase == Phase::Descending {
                f.advance(now)?;
                continue;
            }
            // 68101B…68118E 只让首帧播放一次。超过最后一帧时将余量加回第 1 帧起点。
            let duration = GetDelaySum(&f.animation);
            let first = GetFrameStartTime(&f.animation, 1);
            ensure!(duration > first, "卫星射线缺少循环帧");
            let age = now.wrapping_sub(self.crash);
            let elapsed = if age < duration {
                age
            } else {
                first + (age - first) % (duration - first)
            };
            f.animation.sample_elapsed(elapsed, now)?;
            for layer in &mut f.attached {
                if layer.path == self.res.tile.path {
                    layer.clock.sample_elapsed(elapsed, now)?;
                } else {
                    AnimationProc(&mut layer.clock, now)?;
                }
            }
        }
        let finished = o.animation.as_ref().is_some_and(|a| IsEnd(a));
        match self.phase {
            Phase::Descending if finished => return self.impact(o, now, effects),
            Phase::Impact if finished => self.start_tracking(o, now)?,
            Phase::Tracking => {
                let age = now.wrapping_sub(self.moving);
                let left = self.params.life.wrapping_sub(now.wrapping_sub(self.crash));
                self.track(o, now, age, reference);
                self.render(o, now, age, left.max(0))?;
                if left <= 0 && o.native_controls() {
                    o.destroy()?;
                }
            }
            _ => {}
        }
        Ok(None)
    }
}

impl CNSateLaserManager {
    /// 680F10 的相机原点只参与光束裁剪，逻辑位移和判交均在世界坐标中计算。
    pub(super) fn set_view(&mut self, origin: Option<i32>) {
        if let Some(y) = origin {
            self.origin_y = y;
        }
    }
}
