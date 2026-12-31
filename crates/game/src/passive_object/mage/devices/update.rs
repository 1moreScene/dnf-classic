//! 装置使用被动对象本身的时钟；事件与主动攻击开关互不代替，退场只触发一次。
use crate::global::animation::{GetAnimationFrameIndex, IsEnd};
use crate::global::motion::GetUniformVelocity;
use crate::global::object::GetZPos;
use super::*;

impl PassiveObject {
    /// 688280 先切换管道，再在第十二帧进行范围攻击，结束时交控制席创建爆炸。
    fn advance_gravity(&mut self, s: &mut Device, d: &DeviceDefinition, now: i32) -> Result<()> {
        let frame = self
            .animation
            .as_ref()
            .and_then(|a| GetAnimationFrameIndex(a))
            .unwrap_or_default();
        if frame >= 6 && s.phase == DEVICE_START {
            s.phase = DEVICE_ASSEMBLY;
            for i in [10, 11 + s.grade as usize, 14] {
                self.machine_layer(d, i, 4, now)?;
            }
        }
        // 6883D1、688678 的 +888 完成位使控制席只遍历一次。观察席仍可消费在途的 13。
        if s.phase == DEVICE_OPERATING && !self.remote {
            self.attack_enabled = false;
        }
        if frame >= 12 && s.phase == DEVICE_ASSEMBLY {
            s.phase = DEVICE_OPERATING;
            self.attack_enabled = true;
            self.history.reset_for_attack();
            self.native_hit_pause = Some(false);
            // 68867F 后仍检查结束位。Rust 碰撞在物件更新之后，跨帧时先交付直击，再交付爆炸。
            return Ok(());
        }
        if self.animation.as_ref().is_some_and(|a| IsEnd(a))
            && !s.signalled
            && self.native_controls()
        {
            self.gravity_particles();
            self.attack_enabled = false;
            s.event = Some(23050);
            s.signalled = true;
        }
        Ok(())
    }

    /// 688090 的模式零同时启动两份 PTL。烟雾是第十五帧以后的附层，不在这里新建。
    fn gravity_particles(&mut self) {
        self.class_sound("ANTIGRAVITY_EXP");
        for path in [
            "antigravitystarterparticle-1",
            "antigravitystarterparticle-2",
        ] {
            self.outputs.push((
                self.id,
                self.position(),
                self.motion.right,
                Command::ParticleAt(format!("passiveobject/character/mage/particle/{path}.ptl")),
            ));
        }
    }

    /// 68898C 调用 4F8E50(0,null,0,1)。观察席必须收到该通知，不再按本地结束帧重复播放。
    pub(crate) fn receive_gravity_end(&mut self) -> bool {
        if !self.remote || self.dead || !self.gravity_direct() {
            return false;
        }
        let Some(s) = self.mage_device.as_mut() else {
            return false;
        };
        if s.signalled {
            return false;
        }
        s.signalled = true;
        self.attack_enabled = false;
        self.gravity_particles();
        true
    }

    /// 688BC4…688C87 各席独立消费画面随机序列。按 +8A0 每帧至多挂一层，使用局部坐标。
    pub(crate) fn gravity_smoke(
        &mut self,
        scene: &mut crate::particle_scene::ParticleScene,
        now: i32,
    ) -> Result<()> {
        if self.dead
            || !self
                .animation
                .as_ref()
                .is_some_and(|a| GetAnimationFrameIndex(a) >= Some(15))
        {
            return Ok(());
        }
        let factory::Class::Device(d) = &self.definition.class else {
            return Ok(());
        };
        let Some(s) = self.mage_device.as_mut() else {
            return Ok(());
        };
        let n = usize::from(s.volley);
        if n >= 4 || now.wrapping_sub(s.start) < s.next {
            return Ok(());
        }
        s.next = now
            .wrapping_sub(s.start)
            .wrapping_add((scene.random_value() % 250) as i32);
        let c = &d.smoke[n];
        self.attached.push(AttachedAnimation {
            offset: [[-16, -107], [20, -34], [-26, -31], [54, -28]][n],
            scale: 1.,
            ground: false,
            path: c.path.to_owned(),
            clock: c.start(now)?,
            layer: n as i32 + 9,
        });
        s.volley += 1;
        Ok(())
    }

    /// 69DB30 使魔、组装、落下、弹起和等待乘坐使用同一个实例。弹起延迟不计入操纵时长。
    fn advance_drill(
        &mut self,
        s: &mut Device,
        d: &DeviceDefinition,
        now: i32,
        elapsed: i32,
        done: bool,
    ) -> Result<()> {
        let dir = if self.motion.right { 1 } else { -1 };
        match s.phase {
            DEVICE_START if done => {
                s.phase = DEVICE_ASSEMBLY;
                let i = if s.grade == 2 { 13 } else { 11 };
                self.machine_motion(d, Some(0), &[(i, 1), (i + 1, 2)], now)?;
                self.class_sound("SUMMON_EQUIPMENT");
            }
            DEVICE_ASSEMBLY if done => {
                s.phase = DRILL_FALL;
                s.start = now;
                let base = &self.definition.basic;
                self.install_motion(base.path.clone(), base.clip.clone(), now)?;
                // 69DB30 写入三轴，由公共 MotionAxis 逐像素检查地图和场景物件。
                self.motion.velocity = [
                    (dir * d.sd["md object x velocity"]) as f32,
                    0.,
                    d.sd["md object z velocity"] as f32,
                ];
                s.x_acceleration = dir * d.sd["md object x accel"];
                self.z_acceleration = Some(d.sd["md object z accel"]);
            }
            DRILL_FALL if GetZPos(self) <= if s.grade == 0 { 30 } else { 0 } => {
                s.start = now;
                s.phase = DRILL_BOUNCE;
                s.event = Some(23053);
                s.x_acceleration = 0;
                if s.grade != 0 {
                    self.motion.velocity = [
                        (dir * d.sd["md object bounce x velocity"]) as f32,
                        0.,
                        d.sd["md object bounce z velocity"] as f32,
                    ];
                    self.z_acceleration = Some(d.sd["md object bounce z accel"]);
                } else {
                    self.motion.velocity = [0.; 3];
                    self.z_acceleration = None;
                }
            }
            DRILL_BOUNCE if s.grade != 0 && elapsed >= d.sd["md ride delay"] => {
                self.motion.velocity = [0.; 3];
                self.z_acceleration = None;
                s.phase = DRILL_READY;
            }
            _ => {}
        }
        Ok(())
    }

    /// 691F60 进入状态四才开始计算持续时间。690850 的每一轮单独清除命中记录。
    fn advance_collider(
        &mut self,
        s: &mut Device,
        d: &DeviceDefinition,
        now: i32,
        elapsed: i32,
        done: bool,
        fx: &mut Vec<WorldAnimation>,
    ) -> Result<()> {
        if s.phase == DEVICE_START
            && s.grade == 2
            && !s.warning
            && let Some(clip) = &d.great
        {
            // 691F60 → 51F090 在第一次更新时登记，进入组装后仍在原位置播放。
            let reference = self.peer_id.map(|id| GraphicReference {
                object: GraphicObject::Network(id),
                before: false,
            });
            fx.push(clip.referenced(now, self.position(), self.motion.right, reference)?);
            s.warning = true;
        }
        match s.phase {
            DEVICE_START if done => {
                s.phase = DEVICE_ASSEMBLY;
                self.machine_motion(d, Some(0), &[(1, 1), (2, -1), (3, -2)], now)?;
                self.attached[2].ground = true;
                self.attached[2].clock.set_flip_type(3);
            }
            DEVICE_ASSEMBLY if done => {
                s.phase = DEVICE_OPERATING;
                s.start = now;
                s.next = s.interval[0];
                self.machine_motion(
                    d,
                    Some(4),
                    &[
                        (5, 1),
                        (6, -1),
                        (7, 2),
                        (8, 3),
                        (9, 4),
                        (10, 5),
                        (17, -2),
                        (18, 7),
                        (19, 8),
                        (20, 9),
                        (21, 10),
                    ],
                    now,
                )?;
                if s.grade != 0 {
                    self.machine_layer(d, 11, 6, now)?;
                    self.machine_layer(d, 12, 6, now)?;
                }
                if s.grade == 2 {
                    self.machine_layer(d, 13, 6, now)?;
                }
                self.machine_layer(d, 14 + s.grade as usize, 7, now)?;
                self.play_motion_sound_pair(
                    (10000, "THUNDERC_LIGHTNING"),
                    (10001, "THUNDERC_ELEC_LOOP"),
                );
            }
            DEVICE_OPERATING => {
                if self.hp.is_some_and(|hp| hp <= 0) {
                    s.duration = s
                        .duration
                        .min(elapsed.saturating_add(d.sd["fc explosion delay"]));
                }
                if elapsed >= s.duration {
                    self.attack_enabled = false;
                    if !s.signalled {
                        // 690029、690038 换出状态四停组。69280C 的注销兜底仍由公共销毁入口处理。
                        self.stop_motion_sound();
                        self.device_pieces(self.position(), now);
                        self.class_sound("ANTIGRAVITY_EXP");
                        s.event = Some(23055);
                        s.signalled = true;
                    }
                } else {
                    self.collider_hit_frame(s, d, now);
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// 695DE0 组装完成后才挂接工作动画，破坏、操作者跳离或自然超时均只有一次退场。
    fn advance_furnace(
        &mut self,
        s: &mut Device,
        d: &DeviceDefinition,
        now: i32,
        elapsed: i32,
        done: bool,
    ) -> Result<()> {
        if s.phase == DEVICE_START && done {
            s.phase = DEVICE_OPERATING;
            s.start = now;
            self.machine_motion(d, Some(1), &[(2, 1), (3, -1), (8, 2)], now)?;
            if s.grade != 0 {
                self.machine_layer(d, 4, 3, now)?;
            }
            if s.grade == 2 {
                for i in 5..=7 {
                    self.machine_layer(d, i, i as i32 - 1, now)?;
                }
            }
            if s.grade == 0 {
                self.machine_layer(d, 9, 3, now)?;
            }
        } else if s.phase == DEVICE_OPERATING
            && !s.signalled
            && (elapsed >= s.duration || self.hp.is_some_and(|hp| hp <= 0))
        {
            // 69611E 用 1Ah 同步解体，粒子与声音交由同一个效果入口消费。
            s.event = Some(if s.grade == 2 { 23061 } else { 23057 });
            s.signalled = true;
        }
        Ok(())
    }

    /// 693340、698DD0、694380 与 69EB00 的登场、持续和终结。拳击攻击框只出自主动画。
    fn advance_fusion(
        &mut self,
        s: &mut Device,
        d: &DeviceDefinition,
        now: i32,
        elapsed: i32,
    ) -> Result<()> {
        let i = self.definition.index;
        if s.phase == DEVICE_START && self.attached.first().is_some_and(|a| IsEnd(&a.clock)) {
            s.phase = FUSION_OPERATING;
            s.start = now;
            match i {
                FLUORE_RASA => {
                    self.machine_motion(
                        d,
                        None,
                        &[(5, 1), (6, 1), (7, 2), (8, 2), (9, 3), (10, 3)],
                        now,
                    )?;
                    self.attached[0].ground = true;
                    self.play_motion_sound(10000, "FCRAFT_CIRCLE_LOOP");
                }
                LANTERN_FACTORY => {
                    self.machine_motion(d, None, &[(1, 1), (2, 2), (3, 3), (4, 4)], now)?;
                    self.play_motion_sound(10000, "HFURNACE_SUCC_LOOP");
                }
                FROST_SPIN_MACHINE => {
                    self.machine_motion(d, None, &[(1, 1), (2, 2), (3, -1)], now)?;
                    self.class_sound("FCRAFT_FROST_START");
                }
                FUSION_END => self.machine_motion(d, None, &[(1, 1)], now)?,
                _ => unreachable!(),
            }
        } else if i == FUSION_END {
            self.advance_pluto(s, d, now, elapsed)?;
        } else if s.phase == FUSION_OPERATING && matches!(i, LANTERN_FACTORY | FROST_SPIN_MACHINE) {
            // 694436 先走完十次加速。最后一次加速的同一帧也检查发射时钟。
            if let Some(t) = s.scan.as_mut() {
                if t.isOnEvent(now) {
                    let rate = GetUniformVelocity(100., 300., t.count(), t.getEventMaxCount()) as f32;
                    for layer in &mut self.attached {
                        layer.clock.setSpeedRate(rate, now)?;
                    }
                    if t.count() == t.getEventMaxCount() {
                        self.play_motion_sound(10000, "FCRAFT_FROST_LOOP");
                    }
                }
                if t.count() < t.getEventMaxCount() {
                    return Ok(());
                }
            }
            if s.emission.as_mut().is_some_and(|t| t.isOnEvent(now)) && self.native_controls() {
                s.event = Some(if i == LANTERN_FACTORY { 23064 } else { 23066 });
            }
            // 698C10 只覆盖 1 至 3 层当前缓存的 Y 倍率，按原计划发射时刻计算。
            if i == LANTERN_FACTORY
                && let Some(t) = s.emission.as_ref()
                && t.count() > 0
                && let Some(start) = t.getLastEventTime()
            {
                let dt = now.wrapping_sub(start);
                let scale = if dt < 100 {
                    crate::random::interpolate_curve(1., 1.03, dt, 100, true)
                } else {
                    crate::random::interpolate_curve(1.03, 1., dt - 100, 100, false)
                } as f32;
                for layer in self.attached.iter_mut().take(3) {
                    layer.clock.image_rate.get_or_insert([1.; 2])[1] = scale;
                }
            }
        }
        Ok(())
    }

    /// 697290 在接触时立即停止石块。仅控制端触发声效和 696FD0，避免落地后重复。
    pub(in crate::passive_object) fn furnace_contact(&mut self) -> Result<bool> {
        if self.dead || !self.native_controls() {
            return Ok(false);
        }
        let Some(mut s) = self.mage_device.take() else {
            return Ok(false);
        };
        self.stone_impact(&mut s)?;
        self.mage_device = Some(s);
        Ok(true)
    }

    /// 697290 与 697A00 的两条终止路径共用同一发射物和批号。
    fn stone_impact(&mut self, s: &mut Device) -> Result<()> {
        if s.signalled {
            return Ok(());
        }
        s.signalled = true;
        self.attack_enabled = false;
        self.class_sound(["GOURD_HIT_02", "ASTORM_HIT_FIRE", "BECK_HIT"][s.grade as usize]);
        if s.grade == 0 {
            if self.native_controls() {
                self.destroy()?;
            }
        } else {
            s.event = Some(if s.grade == 2 { 23060 } else { 23059 });
        }
        Ok(())
    }

    /// 被动对象世界在 ANI 已经更新后调用。控制端决定创建/销毁，观察席不重新抽随机数。
    pub(in crate::passive_object) fn advance_device(
        &mut self,
        now: i32,
        fx: &mut Vec<WorldAnimation>,
    ) -> Result<()> {
        if !self.class_updates || self.dead {
            return Ok(());
        }
        let factory::Class::Device(d) = &self.definition.class else {
            return Ok(());
        };
        let d = d.clone();
        let Some(mut s) = self.mage_device.take() else {
            return Ok(());
        };
        let elapsed = now.wrapping_sub(s.start).max(0);
        let done = self.animation.as_ref().is_some_and(|a| IsEnd(a));
        match self.definition.index {
            ANTI_GRAVITY_STARTER => self.advance_gravity(&mut s, &d, now)?,
            23049 if done && self.native_controls() => self.destroy()?,
            MEGA_DRILL => self.advance_drill(&mut s, &d, now, elapsed, done)?,
            FLUORE_COLLIDER => self.advance_collider(&mut s, &d, now, elapsed, done, fx)?,
            HEATING_FURNACE => self.advance_furnace(&mut s, &d, now, elapsed, done)?,
            23058 if !s.signalled => {
                // 697A00 横向 750 毫秒，纵向先 250 毫秒减速上升，再 500 毫秒加速落地。
                use crate::{
                    numeric::truncate_i32,
                    random::interpolate_curve,
                };
                for axis in 0..2 {
                    self.motion.position[axis] = GetUniformVelocity(
                        s.origin[axis] as f32,
                        s.goal[axis] as f32,
                        elapsed,
                        750) as f32;
                }
                let z = if elapsed < 250 {
                    interpolate_curve(
                        s.origin[2] as f32,
                        (s.goal[2] + 175) as f32,
                        elapsed,
                        250,
                        true,
                    )
                } else {
                    interpolate_curve((s.goal[2] + 175) as f32, 0., elapsed - 250, 500, false)
                };
                self.motion.position[2] = truncate_i32(z) as f32;
                if self.motion.position[2] <= 0. {
                    self.stone_impact(&mut s)?;
                }
            }
            FLUORE_RASA | LANTERN_FACTORY | FROST_SPIN_MACHINE | FUSION_END => self.advance_fusion(&mut s, &d, now, elapsed)?,
            _ => {}
        }
        if self.definition.index == FLUORE_RASA {
            self.advance_rasa_holds(&mut s, now)?;
        }
        if s.fusion_exit(self.definition.index)
            && s.fire_start[0].is_some_and(|t| now.wrapping_sub(t) >= 200)
            && self.native_controls()
        {
            self.destroy()?;
        }
        self.mage_device = Some(s);
        Ok(())
    }
}
