//! 61937B → 5F1630 的 CNTrackingIceWave。预警给定目标，运动重设不会重启对象寿命。
use crate::global::animation::{CreateAnimation, ProcAnimation};
use super::*;
use crate::world::CNRDMap;
use dnf_protocol::peer::SetParticlePacket;

pub(super) struct IceWave {
    target: Identity,
    start: i32,
    life: i32,
    speed: i32,
    periods: [i32; 3],
    next: [i32; 3],
    layer: usize,
    scales: Vec<f32>,
}

impl ObjectWorld {
    /// 6BF820 复制七个双字。6BF5C0 另清除动画、命中和转向计时。
    pub(crate) fn start_ice_wave(
        &mut self,
        id: u32,
        [a, b, life, speed, interval, reset, turn]: [i32; 7],
        now: i32,
    ) -> Result<()> {
        let object = self
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing tracking object")?;
        let factory::Class::TrackingIceWave(clips, doc) = &object.definition.class else {
            anyhow::bail!("invalid tracking class")
        };
        object.ice_wave = Some(Box::new(IceWave {
            target: [a.try_into()?, b.try_into()?],
            start: now,
            life,
            speed,
            periods: [interval, reset, turn],
            next: [now; 3],
            layer: 0,
            scales: vec![1.; clips.len()],
        }));
        object.particle = Some(doc.clone());
        Ok(())
    }
}

impl PassiveObject {
    /// 6BFA15 设置当次附加 ANI 的显示比例，独立于主体与攻击框。
    pub fn attached_scale(&self, layer: i32) -> f32 {
        self.ice_wave
            .as_ref()
            .and_then(|s| s.scales.get(layer as usize))
            .copied()
            .unwrap_or(1.)
    }
    /// 6BF6C4 复制现有 PTL，仅改原点、第一轴两个速度值和第一旋转角。
    fn wave_motion(
        &self,
        position: [i32; 3],
        angle: i32,
    ) -> Result<(Arc<ParticleDocument>, dnf_protocol::peer::ParticleMovement)> {
        let state = self.ice_wave.as_ref().context("missing tracking data")?;
        let mut doc = self
            .particle
            .as_deref()
            .context("missing tracking PTL")?
            .clone();
        doc.rotation[0] = angle;
        crate::global::particle::SetSpeedToMoveParticle(&mut doc, 0, state.speed);
        let m = moving::movement(&doc, position, true)?;
        Ok((Arc::new(doc), m))
    }
    /// 6BF76A 只允许相同模板的 09，接收端不重新寻找目标。
    pub(super) fn receive_wave_motion(&mut self, data: [u8; 103], now: i32) -> Result<bool> {
        let position =
            std::array::from_fn(|k| i32::from_le_bytes(data[k * 4..k * 4 + 4].try_into().unwrap()));
        let angle = i32::from_le_bytes(data[76..80].try_into()?);
        if !(0..360).contains(&angle) || position[2] != 0 {
            return Ok(false);
        }
        let (doc, m) = self.wave_motion(position, angle)?;
        if m.raw_block() != data {
            return Ok(false);
        }
        self.particle = Some(doc);
        self.motion = moving::initial_motion(&m, now);
        Ok(true)
    }
    /// 6BF630 用双标识找目标，沿用 4085D0 平面角度和 4A61A0 的可走位置搜索。
    fn point_wave(
        &mut self,
        now: i32,
        map: Option<&CNRDMap>,
        bodies: &[MovementBody],
    ) -> Result<()> {
        let target = self.ice_wave.as_ref().unwrap().target;
        let Some(to) = self
            .scene
            .iter()
            .find(|o| o.network == Some(target))
            .map(|o| o.position)
        else {
            return self.destroy();
        };
        let from = self.position();
        let Some([x, y]) = crate::global::motion::SimpleMoveToNearMovablePos([from[0], from[1]], 100, |x, y| {
            self.can_move_to([x, y, 0], map, bodies, &mut None)
        }) else {
            return Ok(());
        };
        let (doc, m) = self.wave_motion([x, y, from[2]], homing::direction(from, to))?;
        if let Some(identity) = self.peer_id {
            self.messages.push(
                SetParticlePacket {
                    identity,
                    motion: Some((m.raw_block(), 0)),
                }
                .message(),
            );
        }
        self.particle = Some(doc);
        self.motion = moving::initial_motion(&m, now);
        Ok(())
    }
    /// 6BF8A0 更新寿命、循环附层、两份命中记录与运动，各时钟每次更新最多触发一次。
    pub(super) fn update_ice_wave(
        &mut self,
        now: i32,
        map: Option<&CNRDMap>,
        bodies: &[MovementBody],
    ) -> Result<()> {
        let state = self.ice_wave.as_mut().unwrap();
        let age = now.wrapping_sub(state.start);
        if !self.remote && age >= state.life {
            return self.destroy();
        }
        let factory::Class::TrackingIceWave(clips, _) = &self.definition.class else {
            unreachable!()
        };
        let mut sound = false;
        if now.wrapping_sub(state.next[0]) >= 0 {
            if state.layer == clips.len() {
                state.layer = 0;
                sound = true;
            }
            let layer = state.layer as i32;
            if AttachedAnimation::getLayerAnimation(&self.attached, layer).is_none() {
                let clip = &clips[state.layer];
                state.scales[state.layer] = if age < 500 {
                    age as f32 * 0.001
                } else if age > state.life - 3000 {
                    (state.life - age).max(0) as f32 / 6000.
                } else {
                    0.5
                };
                let mut clock = CreateAnimation(clip.clip.clone(), now)?;
                ProcAnimation(&mut clock, now)?;
                self.attached.push(AttachedAnimation {
                    offset: [0; 2],
                    scale: 1.,
                    ground: false,
                    path: clip.path.clone(),
                    clock,
                    layer,
                });
                state.layer += 1;
                state.next[0] = now.wrapping_add(state.periods[0]);
            }
        }
        if now.wrapping_sub(state.next[1]) >= 0 {
            self.history.reset_for_attack();
            state.next[1] = now.wrapping_add(state.periods[1]);
        }
        let turn = now.wrapping_sub(state.next[2]) >= 0;
        if turn {
            state.next[2] = now.wrapping_add(state.periods[2]);
        }
        if sound {
            self.class_sound("ICEWAVE_CREATE");
        }
        if turn && !self.remote {
            self.point_wave(now, map, bodies)?;
        }
        Ok(())
    }
}
