//! 69F3C0 的标记球和 6BC3A0 的单向冰柱。冰柱视觉层不携带第二份命中。
use crate::global::animation::IsEnd;
use crate::global::attack::SetCurrentAttackBonusRate;
use crate::global::motion::GetUniformVelocity;
use super::*;

impl ObjectWorld {
    /// 6CBE6D 跨席预警沿用控制角色的编号池。子包必须先于标记的 17 发出。
    pub fn publish_controlled_children(
        &mut self,
        seat: u8,
        pool: &mut ObjectWorld,
        now: i32,
        out: &mut Vec<dnf_protocol::nudp::PeerMessage>,
    ) -> Result<()> {
        if !self.remote || self.published.is_empty() {
            return Ok(());
        }
        let network = dnf_protocol::peer::passive_network(seat);
        if !self.published.iter().any(|id| id[0] == network) {
            return Ok(());
        }
        for warning in std::mem::take(&mut self.warning_shots) {
            let id = [network, pool.allocate_id()?];
            out.push(self.fire_warning(warning, id, now)?);
            self.published.insert(id);
            self.instances
                .iter_mut()
                .find(|o| o.peer_id == Some(id))
                .context("missing delegated warning child")?
                .bind_separate_controller(true);
        }
        self.retire_published(Some(out))
    }
}

impl PassiveObject {
    /// 69F3C0 的 +87C 限制每球只能附着于首个非 STUCK 受体。
    pub(crate) fn target_it_contact(&mut self) -> bool {
        if self.class_emitted || !matches!(self.definition.class, factory::Class::CNTargetItBall) {
            return false;
        }
        self.class_emitted = true;
        true
    }

    /// 6BC3A0 从原十四字节读取比例、冰冻概率、等级和持续时间，伤害倍率来自创建参数。
    pub(super) fn install_summoner_water(&mut self, bytes: &[u8]) -> Result<()> {
        let mut r = dnf_protocol::Reader::new(bytes);
        let scale = f32::from(r.u16()?) * 0.01;
        let probability = f32::from_bits(r.u32()?);
        let level = f32::from_bits(r.u32()?);
        let duration = r.u32()? as i32;
        r.finish()?;
        ensure!(
            scale > 0. && probability.is_finite() && level.is_finite(),
            "invalid CNSingleIceWave parameters"
        );
        self.scale_motion(scale)?;
        let attack = self
            .attack
            .as_mut()
            .context("missing SingleIceWave attack")?;
        SetCurrentAttackBonusRate(attack, self.level);
        let status = &mut attack.active_status[0];
        status.probability = probability;
        status.level = crate::numeric::truncate_i32(level.into());
        status.duration = duration;
        Ok(())
    }

    /// 6BC5AB…6BC8AC 由首轴速度算周期，按计数对 ETC 数量取余。声音使用独立的 300 毫秒计时器。
    pub(in crate::passive_object) fn advance_summoner_water(&mut self, now: i32) -> Result<()> {
        let factory::Class::CNSingleIceWave(clips, sources) = &self.definition.class else {
            return Ok(());
        };
        ensure!(!clips.is_empty(), "missing SingleIceWave motions");
        let speed = self
            .particle
            .as_deref()
            .context("missing SingleIceWave PTL")?
            .axes[0]
            .first[0];
        let interval = GetUniformVelocity(200., 50., speed - 100, 900);
        ensure!(interval > 0, "invalid SingleIceWave interval");
        self.attached.retain(|a| !IsEnd(&a.clock));
        if self.next_visual.is_none_or(|t| now.wrapping_sub(t) >= 0) {
            self.visual_index = (self.visual_index + 1) % clips.len();
            let mut layer = clips[self.visual_index].start(now, 0.)?;
            // start 已推进首帧。沿 ADE170 在同一时刻重选，保留附层的帧游标和时间检查。
            layer
                .clock
                .setSpeedRate((200 / interval) as f32 * 100., now)?;
            self.attached.push(layer);
            self.next_visual = Some(now.wrapping_add(interval));
            // 6BC673…6BC817 烟在主体，碎片与星芒高 20，只有碎片由 ADDAC0 再缩放。
            let mut point = self.position();
            let scale = self.body_scale();
            for (i, source) in sources.iter().enumerate() {
                if i == 1 {
                    point[2] += 20;
                }
                crate::global::particle::AddParticleObject(crate::particle_scene::MotionEmitter::new(
                        source,
                        point,
                        if i == 1 { scale } else { 1. },
                        now,
                    ), &mut self.motion_emitters);
            }
        }
        if !self.class_emitted || now.wrapping_sub(self.last_class_reset) >= 300 {
            self.class_emitted = true;
            self.last_class_reset = now;
            self.class_sound("ICEWAVE_CREATE");
        }
        Ok(())
    }
}
