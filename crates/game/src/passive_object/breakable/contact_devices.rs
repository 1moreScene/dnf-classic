//! 接触触发的机关与耐久耗尽分离，动作槽和方向均来自各自的构造器。
use super::*;
use Breakable::*;

impl PassiveObject {
    /// 7AC830 只接受 CNChandelierWithAction，普通吊灯和开关不参与绑定。
    pub(crate) fn chandelier_hits(&self) -> Option<i32> {
        (!self.dead && self.kind() == Some(ChandelierWithAction)).then_some(self.stage.hits)
    }

    /// 851590 把怪物登记到吊灯的乘员列表。此处只需区分列表是否为空。
    pub(crate) fn bind_chandelier(&mut self) {
        self.stage.mechanism.occupied = true;
    }

    /// 623F70 释放最后的乘员后启动原 700 毫秒计时，重复通知不延长时限。
    pub(crate) fn cut_chandelier(&mut self, now: i32) {
        if self.stage.mechanism.timer.is_none() && !self.attack_enabled && !self.dead {
            self.stage.mechanism.timer = Some(now.wrapping_add(700));
            self.class_sound("CHANDELIER_CUT");
        }
    }

    /// 6240B0 安装链条与灯烛。623EF0 的落物初始关闭攻击。
    pub(super) fn start_contact_device(&mut self, now: i32) -> Result<()> {
        match self.kind() {
            Some(ChandelierSwitch) => {
                ensure!(self.definition.document.int_data.len() >= 4, "missing chandelier switch data");
                self.team = Some(200);
            }
            Some(Chandelier | ChandelierWithSwitch) => {
                self.team = Some(200);
                if self.kind() == Some(ChandelierWithSwitch) {
                    let d = &self.definition.document.int_data;
                    ensure!(d.len() >= 6 && d[2] <= d[3], "invalid chandelier height range");
                    // 624F39…625024 按槽 8 复制 ANI，父物件同时关闭攻击框和受击框。
                    let clip = self.definition.breakable.as_ref()
                        .and_then(|b| b.motions.get(8)).and_then(Option::as_ref)
                        .context("missing chandelier cover animation")?;
                    self.stage.cover = Some(Box::new(clip.start(now, 0.)?));
                    self.damage_box_enabled = false;
                }
                self.attack_enabled = false;
                self.attach_slots(now, &[(1, -100), (0, -200), (5, 100), (6, 100), (7, 100)])?;
                self.start_object_loop("SIZZLE_LOOP");
            }
            Some(ChandelierWithAction) => {
                self.attack_enabled = false;
                self.start_object_loop("SIZZLE_LOOP");
            }
            Some(HallucinationFlower) => {
                self.motion.right = self.definition.document.int_data[0] != 0;
                self.contact_device_state(4, &[], now)?;
            }
            Some(MinePressure) => self.attach_slots(now, &[(0, 100)])?,
            _ => {}
        }
        Ok(())
    }

    /// 521B70 绑定时三轴差为零。623D22…623DAA 用上限本身作插值分母，AD79D0 仅改透明度。
    pub fn map_cover(&self) -> Option<(&AttachedAnimation, u8)> {
        let cover = self.stage.cover.as_deref()?;
        let d = &self.definition.document.int_data;
        let height = self.position()[2].clamp(d[2], d[3]);
        let alpha = crate::random::interpolate_range(d[4] as f32, d[5] as f32, height - d[2], d[3]);
        Some((cover, crate::numeric::truncate_i32(alpha) as u8))
    }

    /// 623C50 用物理更新后的整数 Z 限位，换向时保留速度，越界才同时清零两项。
    pub(in crate::passive_object) fn advance_map_cover(&mut self, now: i32) -> Result<()> {
        let z = self.position()[2];
        let d = &self.definition.document.int_data;
        let limit = z.clamp(d[2], d[3]);
        if z != limit {
            self.motion.position[2] = limit as f32;
            self.motion.velocity[2] = 0.;
            self.z_acceleration = None;
        }
        if let Some(cover) = &mut self.stage.cover {
            cover.clock.advance(now)?;
        }
        Ok(())
    }

    /// DAD09C 的 +268 指向 60D690，命中时换报警附层，不进入 4AA6D0 的贯穿销毁。
    pub(in crate::passive_object) fn pressure_hit(&mut self, now: i32) -> Result<bool> {
        if self.kind() != Some(MinePressure) {
            return Ok(false);
        }
        if !self.stage.device.active && self.attack_enabled {
            self.stage.device.active = true;
            self.attack_enabled = false;
            self.attached.clear();
            self.attach_slots(now, &[(1, 100)])?;
        }
        Ok(true)
    }

    /// 60D674 以方向 4 在原处投放子对象，15h 先于 17h 交付。
    pub(super) fn pressure_child(&mut self) {
        let d = &self.definition.document.int_data;
        self.stage.mechanism.started = true;
        self.map_child(
            d[0] as u32,
            d[1],
            self.position(),
            String::new(),
            dnf_protocol::peer::ObjectDirection::Neutral,
        );
    }

    /// 6244E0 清计数并切换方向，同房间升降吊灯在本次更新消费方向。
    pub(super) fn toggle_chandelier(&mut self, now: i32) -> Result<()> {
        self.stage.device.active = !self.stage.device.active;
        self.stage.hits = 0;
        // 6245A3 / 624723 状态零升、状态一下降。62467D 用基本动作，6247FD 用槽 1。
        self.stage.mechanism.switch = Some(!self.stage.device.active);
        self.switch_map_motion(self.stage.device.active.then_some(1), now)?;
        self.hp = self.definition.durability();
        self.stage.returning = false;
        Ok(())
    }

    /// 62DB30 读取攻击元素和 +178 的攻击类型，判交与接收 13h 共用。
    pub(crate) fn trigger_contact(
        &mut self,
        positive: bool,
        fire: bool,
        cut: bool,
        now: i32,
    ) -> Result<bool> {
        if self.dead || !self.damage_box_enabled {
            return Ok(true);
        }
        match self.kind() {
            Some(MineTrap) => {
                let d = &self.definition.document.int_data;
                let ignite = d[3] == 1 && fire;
                let child = (
                    d[4],
                    crate::numeric::truncate_i32(crate::random::interpolate_range(
                        d[5] as f32,
                        d[6] as f32,
                        (self.level - 1).max(0),
                        98,
                    )),
                );
                let height = d[0];
                if ignite && child.0 >= 0 {
                    self.map_child(
                        child.0.try_into()?,
                        child.1,
                        self.position(),
                        String::new(),
                        self.motion.right.into(),
                    );
                }
                if !ignite && !cut {
                    self.stage.hits += 1;
                    let slot = 1 + self.random.next_value() as usize % 2;
                    self.switch_map_motion(Some(slot), now)?;
                    self.stage.returning = true;
                }
                self.script_effect(2, 1, [0, 0, height])?;
                if ignite || cut || self.stage.hits > 3 {
                    self.destroy()?;
                }
            }
            Some(EntangleVineTrigger) => {
                self.class_sound("BURN_VINE");
                self.map_child(
                    40006,
                    self.definition.document.int_data[1],
                    self.position(),
                    String::new(),
                    self.motion.right.into(),
                );
                self.destroy()?;
            }
            Some(MinePressure) => {
                if positive {
                    self.attack_enabled = false;
                    self.damage_box_enabled = false;
                    self.destroy()?;
                }
            }
            Some(Chandelier | ChandelierWithAction) => {
                if self.kind() != Some(ChandelierWithAction) {
                    self.switch_map_motion(Some(3), now)?;
                    self.attach_slots(now, &[(2, -100), (4, -200)])?;
                }
                // 62404A 对有乘员的吊灯只累计 +894，由乘员的 MOB 决定何时切断。
                if self.kind() == Some(ChandelierWithAction) {
                    self.stage.hits = self.stage.hits.saturating_add(1);
                    if self.stage.mechanism.occupied { return Ok(true); }
                }
                self.cut_chandelier(now);
            }
            Some(ChandelierSwitch) => {
                self.stage.hits += 1;
                let d = &self.definition.document.int_data;
                if self.stage.hits >= d[if self.stage.device.active { 3 } else { 0 }] {
                    self.toggle_chandelier(now)?;
                }
                return Ok(false);
            }
            Some(HallucinationFlower) => {
                if !self.remote {
                    self.device_state(if fire { 6 } else { 5 }, vec![], now)?;
                }
            }
            Some(VehemosWen) => {
                if !self.remote
                    && now.wrapping_sub(self.stage.device.last)
                        > self.definition.document.int_data[2]
                {
                    self.device_state(2, vec![], now)?;
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// 62CE30 区分花的出现、普通受击与火属性。62B590 的状态二累计刺激次数。
    pub(super) fn contact_device_state(
        &mut self,
        state: u8,
        args: &[i32],
        now: i32,
    ) -> Result<bool> {
        match self.kind() {
            Some(HallucinationFlower) if (2..=6).contains(&state) => {
                ensure!(args.is_empty(), "invalid flower state");
                self.stage.mechanism.cycle = usize::from(state);
                self.stage.device.last = now;
                self.attached.clear();
                match state {
                    4 => {
                        self.switch_map_motion(Some(3), now)?;
                        self.attach_slots(now, &[(2, 100)])?;
                    }
                    5 => {
                        self.stage.hits += 1;
                        let slot = 4 + self.random.next_value() as usize % 2;
                        self.attach_slots(now, &[(slot, 100)])?;
                        self.emit_destroy_particle()?;
                        if self.stage.hits > 4 {
                            self.destroy()?;
                        }
                    }
                    6 => self.stage.mechanism.timer = Some(now.wrapping_add(500)),
                    _ => {
                        self.switch_map_motion(None, now)?;
                        self.attach_slots(now, &[(usize::from(state - 2), 100)])?;
                    }
                }
            }
            Some(VehemosWen) if matches!(state, 0 | 2 | 5 | 6) => {
                ensure!(args.is_empty(), "invalid wen state");
                self.stage.device.last = now;
                let d = &self.definition.document.int_data;
                let cycle = &mut self.stage.mechanism.cycle;
                match state {
                    2 => {
                        self.stage.hits += 1;
                        if self.stage.hits >= d[0] {
                            self.stage.hits = 0;
                            *cycle = (*cycle + 1).min(3);
                        }
                    }
                    5 => *cycle = (*cycle + 1).min(3),
                    6 => *cycle = cycle.saturating_sub(1),
                    _ => {}
                }
                let level = (*cycle).max(1);
                let slot = if state == 2 {
                    Some(level + 1)
                } else {
                    level.checked_sub(2)
                };
                self.switch_map_motion(slot, now)?;
                self.stage.returning = false;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// 623BB0、623FA0 的延迟与高度分开判断，升降型按槽 2、3 限高。
    pub(super) fn advance_contact_device(&mut self, now: i32) -> Result<()> {
        let due = self
            .stage
            .mechanism
            .timer
            .is_some_and(|at| now.wrapping_sub(at) >= 0);
        let elapsed = now.wrapping_sub(self.stage.device.last);
        match self.kind() {
            Some(MinePressure)
                if !self.remote
                    // 怪物发射的地雷在原发射者的编号池中发布，不能再入地图创建队列。
                    && self.inherited_attack.is_none()
                    && self.stage.device.active
                    && !self.stage.mechanism.started
                    && self.attached.iter().all(|a| a.clock.finished) =>
            {
                self.pressure_child();
                self.destroy()?;
            }
            Some(Chandelier | ChandelierWithAction) => {
                if due {
                    self.stage.mechanism.timer = None;
                    self.z_acceleration = Some(-1500);
                    self.damage_box_enabled = false;
                    self.attack_enabled = true;
                    self.team = Some(200);
                }
                if self.attack_enabled && self.position()[2] == 0 {
                    self.destroy()?;
                }
            }
            Some(HallucinationFlower) => {
                if due {
                    self.destroy()?;
                } else if self.stage.mechanism.cycle == 4
                    && self.animation.as_ref().is_some_and(|a| a.finished)
                    || self.stage.mechanism.cycle == 5
                        && self.attached.iter().all(|a| a.clock.finished)
                {
                    self.contact_device_state(2, &[], now)?;
                }
            }
            Some(VehemosWen) if !self.remote => {
                if self.stage.mechanism.cycle > 0 && elapsed > self.definition.document.int_data[1]
                {
                    self.device_state(6, vec![], now)?;
                } else if self.animation.as_ref().is_some_and(|a| a.finished) && self.stage.hits > 0
                {
                    self.device_state(0, vec![], now)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// 6244E0、8498B0、849970 都按场景登记顺序遍历。一次采样供本帧全部怪物使用。
#[derive(Clone, Copy, Default)]
pub(crate) struct ChandelierSwitches {
    pub(crate) first: Option<[i32; 3]>,
    pub(crate) lit: Option<[i32; 3]>,
    pub(crate) resistance: i32,
}

impl ObjectWorld {
    /// 按场景次序收集开关状态。仅在切换时按 6244E0 再遍历升降灯。
    pub(crate) fn switch_chandeliers(&mut self) -> ChandelierSwitches {
        let mut command = None;
        let mut state = ChandelierSwitches::default();
        for o in &mut self.instances {
            if o.dead || !o.is_chandelier_switch() {
                continue;
            }
            state.first.get_or_insert(o.position());
            if o.stage.device.active {
                state.lit.get_or_insert(o.position());
            } else {
                state.resistance = state.resistance.wrapping_add(o.definition.document.int_data[1]);
            }
            if let Some(up) = o.stage.mechanism.switch.take() {
                command = Some(up);
            }
        }
        if let Some(up) = command {
            for o in &mut self.instances {
                if !o.dead && o.kind() == Some(ChandelierWithSwitch) {
                    o.z_acceleration = Some(if up { 1500 } else { -1500 });
                }
            }
        }
        state
    }
}
