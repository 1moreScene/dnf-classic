//! CNGaebolgPunch D6D79C。两层裂口与拳各有独立时钟，只有 ETC 3 的动态攻击框参与命中。
use super::*;
use crate::{
    numeric::truncate_i32,
    random::{interpolate_curve, interpolate_range},
};
use factory::Class;

pub(super) struct Resources {
    motions: [AttachedClip; 6],
    hit: EffectClip,
    scale: f32,
    show: i32,
    punch: i32,
    blow: i32,
    stop: i32,
    hit_time: i32,
    gather: i32,
    shake: i32,
    // 673DE6、673E09、673E1D 三个纹理锚点随实例尺寸变化。
    lengths: [i32; 3],
}

impl Resources {
    /// 673C50…673DD9 先缩放六槽，再从第零帧保留两组攻击框原值。
    pub(super) fn load(a: &Archive, owner: &str, d: &PassiveObjectDocument) -> Result<Box<Self>> {
        let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/gunner.sd")?)?;
        let scale = *sd
            .floats
            .get("gp size rate")
            .context("missing gp size rate")?;
        let motion = |i: usize, layer| {
            let mut m = AttachedClip::load(
                a,
                owner,
                d.motions.get(i).context("missing GaebolgPunch motion")?,
                0,
                layer,
            )?;
            m.scale_boxes(scale);
            Ok::<_, anyhow::Error>(m)
        };
        let motions = [
            motion(0, -2)?,
            motion(1, -1)?,
            motion(2, 1)?,
            motion(3, 0)?,
            motion(4, 2)?,
            motion(5, 3)?,
        ];
        ensure!(
            motions[3]
                .clip
                .frames
                .first()
                .is_some_and(|f| !f.attack_boxes.is_empty()),
            "GaebolgPunchHit frame 0 has no attack box"
        );
        Ok(Box::new(Self {
            motions,
            hit: EffectClip::load(
                a,
                "passiveobject/character/gunner/animation/gaebolgpunchhiteffect.ani",
            )?,
            scale,
            show: sd.int("gp punch show time")?,
            punch: sd.int("gp punch time")?,
            blow: sd.int("gp blow time")?,
            stop: sd.int("gp stop time")?,
            hit_time: sd.int("gp hit time")?,
            gather: sd.int("gp gather time")?,
            shake: sd.int("gp shake screen degree")?,
            lengths: [25., -10., 458.].map(|v| truncate_i32(f64::from(scale) * v)),
        }))
    }
}

pub(super) struct Instance {
    lift: i32,
    push: i32,
    pub(super) count: i32,
    resets: i32,
    length: i32,
    pub(super) boxes: Vec<[i32; 6]>,
    shake: bool,
    zoom: Option<[i32; 3]>,
    zoomed: bool,
    next_sound: usize,
    bonus: Option<[i32; 2]>,
    attack_locked: bool,
    source: Option<crate::combat::character_damage::InheritedAttack>,
    pause: Option<crate::character::damage::HitPause>,
    paused_ms: i32,
}
impl Instance {
    /// 673100 读取创建者的五字节数据。三个阶段保留同一个碰撞记录和同一编号。
    pub(super) fn read(r: &mut dnf_protocol::Reader<'_>) -> Result<Box<Self>> {
        Ok(Box::new(Self {
            lift: r.u16()?.into(),
            push: r.u16()?.into(),
            count: r.u8()?.into(),
            resets: 0,
            length: -1,
            boxes: vec![],
            shake: false,
            zoom: None,
            zoomed: false,
            next_sound: 0,
            bonus: None,
            attack_locked: false,
            source: None,
            pause: None,
            paused_ms: 0,
        }))
    }
    /// 674170…6742BF 仅在伸长超过五像素或达到末端时从原始框重算，根部不得超过裁剪线。
    fn extend(&mut self, source: &[[i32; 6]], length: i32, edge: i32, end: i32) {
        if length == 0 {
            self.boxes.clear();
            self.length = 0;
        } else if self.length.abs_diff(length) > 5 || length == end {
            self.boxes.clear();
            self.boxes
                .extend(source.iter().map(|&[dx, y, z, width, height, depth]| {
                    let left = length + dx;
                    [
                        left.max(edge),
                        y,
                        z,
                        width - (edge - left).max(0),
                        height,
                        depth,
                    ]
                }));
            self.length = length;
        }
    }
}

impl PassiveObject {
    /// 6730E0 初始状态二只推进 Gate、GateDodge 和 Punch。其余槽按首次显示时刻启动。
    pub(super) fn start_gaebolg(&mut self) -> Result<()> {
        let Class::CNGaebolgPunch(res) = &self.definition.class else {
            return Ok(());
        };
        self.received_state = Some(2);
        self.attack_enabled = false;
        self.native_hit_pause = Some(false);
        self.attack
            .as_mut()
            .context("missing GaebolgPunch attack")?
            .damage = self.level as f32;
        for i in [0, 1, 2, 4, 5] {
            let mut layer = res.motions[i].start(self.last, 0.)?;
            layer.clock.detach_on_finish = false;
            layer.scale = res.scale;
            if i >= 2 {
                layer.clock.alpha_override = Some(0);
            }
            if i >= 4 {
                layer.clock.set_paused(true, self.last)?;
            }
            self.attached.push(layer);
        }
        Ok(())
    }
    /// 674024…67408B 裁剪面相对裂口固定，传递给场景绘制器时换算成相对拳锚点的坐标。
    pub fn gaebolg_clip(&self, layer: i32) -> Option<i32> {
        if layer != 1 {
            return None;
        }
        let Class::CNGaebolgPunch(res) = &self.definition.class else {
            return None;
        };
        let dx = self.attached.get(2)?.offset[0];
        Some(res.lengths[1] - dx)
    }
    /// 67443E 在可抓取的普通受体上请求状态四，不挂拘束状态；霸体和无敌由公共受击许可检查。
    pub(crate) fn gaebolg_launch(&self, direction: i32, z: i32) -> Option<Vec<i32>> {
        let p = self.additional.gaebolg.as_ref()?;
        Some(vec![direction, 0, 0, p.push, (p.lift - z).max(30)])
    }
    /// 674460、67456F 在受体半高、较大的 Y 值处播放独立命中特效。
    pub(super) fn gaebolg_contact(&mut self, target: &ContactTarget, now: i32) -> Result<()> {
        let Class::CNGaebolgPunch(res) = &self.definition.class else {
            return Ok(());
        };
        let [x, y, z] = target.position;
        let mut fx = res.hit.independent(
            now,
            [x, y.max(self.position()[1]), z + target.height / 2],
            !self.motion.right,
        )?;
        fx.scale = (target.height as f32 * 0.01).max(0.8);
        self.contact_effects.push(fx);
        Ok(())
    }
    /// 673650 仅暂停拳伸出的局部时间，裂口和电弧各自的时钟继续运行。
    pub(super) fn gaebolg_pause(&mut self, now: i32) {
        if let (Some(p), Some(atk)) = (&mut self.additional.gaebolg, &self.attack)
            && self.received_state == Some(3)
            && let Some(pause) =
                crate::character::damage::HitPause::extend(p.pause, now, atk.hit_integer, || {
                    self.attached[2].clock.is_paused()
                })
        {
            p.pause = Some(pause);
        }
    }
    /// 673669 暂停 ETC 2，结束边界只结算本帧覆盖的部分，不回拨同一帧重启的动画。
    pub(super) fn advance_gaebolg_pause(&mut self, now: i32, elapsed: i32) -> Result<()> {
        if let Some(p) = &mut self.additional.gaebolg
            && let Some(pause) = p.pause
        {
            let frozen = pause.frozen_ms(self.last, elapsed);
            if frozen > 0 {
                self.attached[2]
                    .clock
                    .advance_frozen(self.last, self.last.wrapping_add(frozen))?;
                p.paused_ms += frozen;
            }
            if now.wrapping_sub(pause.until_ms) >= 0 {
                p.pause = None;
            }
        }
        Ok(())
    }
    /// 6736E0 先记录同队最高的 CNRobotics；仅状态二切到三时才复制到攻击快照。
    pub(crate) fn gaebolg_robotics(
        &mut self,
        bonus: Option<[i32; 2]>,
        source: Option<crate::combat::character_damage::InheritedAttack>,
    ) {
        if self.received_state == Some(2)
            && let Some(p) = &mut self.additional.gaebolg
            && !p.attack_locked
        {
            p.bonus = bonus;
            p.source = source;
        }
    }
    /// 6736E0…673ABC 每次出拳只投影一次机械改良。若有效的 13h 先到，只确定攻击资料，
    /// 不抢先播放冲拳、重置碰撞历史或移动拳的位置。
    pub(super) fn lock_gaebolg_attack(&mut self) {
        let Some(p) = &mut self.additional.gaebolg else { return };
        if !std::mem::replace(&mut p.attack_locked, true)
            && let (Some(a), Some(bonus)) = (&mut self.inherited_attack, p.bonus)
        {
            a.add_primary_stats(p.source, bonus);
        }
    }
    /// 673180 即使在裂口关闭前被注销，也必须取消此前发出的持续震动。
    pub(super) fn stop_gaebolg(&mut self) {
        if self
            .additional
            .gaebolg
            .as_mut()
            .is_some_and(|p| std::mem::take(&mut p.shake))
        {
            self.outputs.push((
                self.id,
                self.position(),
                self.motion.right,
                Command::Shake([0, 0]),
            ));
        }
    }

    /// 673491…6734C9 的强制镜头请求只提交一次，由公共镜头对象负责回程。
    pub(crate) fn take_gaebolg_zoom(&mut self) -> Option<[i32; 3]> {
        self.additional.gaebolg.as_mut()?.zoom.take()
    }
    /// 6731C0、673AC0 每次按源动画更新两个裂口层，阶段三单独启用碰撞主体。
    pub(super) fn advance_gaebolg(&mut self, now: i32) -> Result<()> {
        let definition = self.definition.clone();
        let Class::CNGaebolgPunch(res) = &definition.class else {
            return Ok(());
        };
        let [initial, edge, end] = res.lengths;
        let position = self.position();
        let right = self.motion.right;
        let age = now.wrapping_sub(self.motion.spawn.at);
        if self.received_state == Some(2) && age >= res.punch {
            self.lock_gaebolg_attack();
        }
        let Some(p) = self.additional.gaebolg.as_mut() else {
            return Ok(());
        };
        let mut sounds = Vec::new();
        if self.received_state == Some(2) {
            let opening = [
                (0, 0, "GPUNCH_APPEAR"),
                (0, 3, "GPUNCH_MOVE"),
                (1, 3, "GPUNCH_LIGHT"),
            ];
            while let Some(&(slot, frame, tag)) = opening.get(p.next_sound) {
                if self.attached[slot].clock.frame.is_none_or(|f| f < frame) {
                    break;
                }
                sounds.push(tag);
                p.next_sound += 1;
            }
            if age >= res.punch {
                self.received_state = Some(3);
                self.last_class_reset = now;
                self.attack_enabled = true;
                self.motion_path = Some(res.motions[3].path.clone());
                let mut clock = CNRDAnimation::new(res.motions[3].clip.clone(), now)?;
                clock.advance(now)?;
                self.animation = Some(clock);
                self.history.reset_for_attack();
                for i in [2, 4] {
                    self.attached[i].clock.restart(now)?;
                    self.attached[i].clock.advance(now)?;
                }
                self.attached[4].clock.set_paused(false, now)?;
                p.next_sound = 0;
                sounds.push("GPUNCH_ATK");
            }
        }
        let elapsed = now.wrapping_sub(self.last_class_reset) - p.paused_ms;
        if self.received_state == Some(3) {
            if elapsed >= res.hit_time {
                self.attack_enabled = false;
                self.animation = None;
                p.boxes.clear();
            }
            if elapsed >= res.blow + res.stop {
                self.received_state = Some(4);
                self.last_class_reset = now;
                self.attack_enabled = false;
                self.animation = None;
                p.boxes.clear();
                self.attached[2].clock.restart(now)?;
                self.attached[2].clock.advance(now)?;
                self.attached[1].clock.seek_to_frame(10, now)?;
                self.attached[1].clock.advance(now)?;
                if p.shake {
                    self.outputs
                        .push((self.id, position, right, Command::Shake([0, 0])));
                    p.shake = false;
                }
            }
            if elapsed >= res.blow && !p.zoomed {
                let [x, y, z] = position;
                let dx = truncate_i32(370. * f64::from(res.scale));
                p.zoom = Some([
                    x + if right { dx } else { -dx },
                    y,
                    z + truncate_i32(96. * f64::from(res.scale)),
                ]);
                p.zoomed = true;
            }
        }
        if self.received_state == Some(4) {
            if self.attached[1].clock.frame.is_some_and(|f| f >= 14) && p.next_sound == 0 {
                sounds.push("GPUNCH_OUT");
                p.next_sound = 1;
            }
            if self.attached[1].clock.finished
                && self.attached[0].clock.frame.is_some_and(|f| f < 8)
            {
                self.attached[0].clock.seek_to_frame(8, now)?;
                self.attached[0].clock.advance(now)?;
            }
            if self.attached[0].clock.finished && !self.remote {
                return self.destroy();
            }
        } else {
            if self.attached[1].clock.frame == Some(9) {
                self.attached[1].clock.seek_to_frame(6, now)?;
                self.attached[1].clock.advance(now)?;
            }
            if !p.shake && self.attached[0].clock.frame.is_some_and(|f| f >= 7) {
                self.outputs.push((
                    self.id,
                    position,
                    right,
                    Command::Shake([res.shake, 100_000]),
                ));
                p.shake = true;
            }
        }
        // 673DE0…67400C 的伸出曲线，同时驱动纹理锚点、判定框和重置命中记录的比例门。
        let length = match self.received_state {
            Some(2) if age >= res.show => {
                let t = truncate_i32(interpolate_range(
                    edge as f32,
                    initial as f32,
                    age - res.show,
                    100,
                ));
                t + (crate::random::next_time_random(None, &mut self.random, &mut || now as u32)
                    % 10) as i32
                    - 3
            }
            Some(3) => {
                let t = truncate_i32(interpolate_curve(
                    initial as f32,
                    end as f32,
                    elapsed,
                    res.blow,
                    false,
                ));
                if self.attack_enabled {
                    let stage = truncate_i32(interpolate_range(
                        0.,
                        (p.count - 1) as f32,
                        t - initial,
                        end - initial,
                    ));
                    if p.resets < stage {
                        p.resets += 1;
                        self.history.reset_for_attack();
                    }
                    let t = t
                        + (crate::random::next_time_random(None, &mut self.random, &mut || {
                            now as u32
                        }) % 6) as i32
                        - 3;
                    p.extend(&res.motions[3].clip.frames[0].attack_boxes, t, edge, end);
                    t
                } else {
                    t
                }
            }
            Some(4) => truncate_i32(interpolate_curve(
                end as f32,
                edge as f32,
                now.wrapping_sub(self.last_class_reset),
                res.gather,
                true,
            )),
            _ => edge,
        };
        self.attached[2].offset = [length, 0];
        self.attached[2].clock.alpha_override = (length <= edge).then_some(0);
        if length > edge && self.attached[3].clock.is_paused() {
            self.attached[3].clock.set_paused(false, now)?;
        }
        self.attached[3].clock.alpha_override = (length <= edge).then_some(0);
        self.attached[4].clock.alpha_override =
            (self.received_state != Some(3) || self.attached[4].clock.finished || length <= edge)
                .then_some(0);
        for tag in sounds {
            self.class_sound(tag);
        }
        Ok(())
    }
}
