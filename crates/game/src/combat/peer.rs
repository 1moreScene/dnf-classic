//! CNRDUdpModule 发送时保留本机消费，接收端按 51CC50 的完整身份分派。职业只产生动作与对象。
use crate::global::object::{GetState, IsMyControlObject};
use crate::{
    character::{
        StateRequest, movement::MovementDirection, player_skill_environment::PlayerSkillOutput,
        skill_use::SkillUseNotification, state::CharacterState,
    },
    jobs::player::PlayerCharacter,
    world::{CNRDMap, CollisionFootprint},
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::{nudp::PeerMessage, peer::*};

/// A1242 登记一条不带附加参数的待发技能效果变更通知。传入的来源为空时清除待发通知。
#[allow(non_snake_case)]
pub(crate) fn SendChangeSkillEffectPacket(
    source: Option<[u16; 2]>,
    skill: u8,
    pending: &mut Option<SkillEffectPacket<0>>,
) {
    *pending = source.map(|identity| SkillEffectPacket { identity, skill, data: [] });
}

impl PlayerCharacter {
    /// 4EE9E0、4FD040 先取待发送参数，再走原本机接收。所有职业使用同一份请求，不另轮询技能或消费两次。
    pub fn apply_notifications(
        &mut self,
        mut out: Option<&mut Vec<PeerMessage>>,
    ) -> Result<Option<i32>> {
        let mp = self.apply_action_notifications(out.as_deref_mut())?;
        self.apply_state_notification(out)?;
        Ok(mp)
    }

    /// 4CC623…4CCC34、4EE2FD 和异常结束只排队。碰撞仍看旧的受击阶段，51E1F9 再提交。
    pub fn apply_before_collisions(
        &mut self,
        out: Option<&mut Vec<PeerMessage>>,
    ) -> Result<Option<i32>> {
        let r = &self.runtime;
        if r.regeneration_scene.pvp_elapsed_ms.is_some()
            && matches!(
                GetState(&r.action),
                CharacterState::Damage | CharacterState::Down | CharacterState::Knockback
            )
        {
            return self.apply_action_notifications(out);
        }
        self.apply_notifications(out)
    }

    /// 技能、消耗与停顿照常提交，不提前执行 05h 的状态入口。
    fn apply_action_notifications(
        &mut self,
        mut out: Option<&mut Vec<PeerMessage>>,
    ) -> Result<Option<i32>> {
        let mut skill_mp = None;
        let identity = self.runtime.network_identity;
        self.drain_skill_effects(out.as_deref_mut());
        for output in self.skill_environment.drain_outputs() {
            match output {
                PlayerSkillOutput::Used(n) => {
                    if let Some(queue) = out.as_deref_mut() {
                        let [network_id, object_id] = identity.context("missing skill owner")?;
                        queue.push(
                            ObjectMessage::UseSkill(UseSkillPacket {
                                network_id,
                                object_id,
                                skill: n.skill,
                                level: n.level,
                                remaining_mp: n.remaining_mp,
                                run_skill_hooks: n.run_skill_hooks,
                            })
                            .message()?,
                        );
                    }
                    skill_mp = Some(n.remaining_mp);
                    self.receive_skill_use(&n)?;
                }
                PlayerSkillOutput::Alert => self.runtime.resources.alert(),
                PlayerSkillOutput::CoolTimeFailure => self.runtime.resources.cool_time_failure(),
                PlayerSkillOutput::ResourceFailure => self.runtime.resources.resource_failure(),
                PlayerSkillOutput::Mp(p) => {
                    // 4BED1B 发送后，4BED6A 在同次请求中已由 MpState::sendSetMpPacket 写入控制者。
                    // 不能在帧尾重放旧的 0D，945C63 只给非控制者写入之后 19 携带的剩余 MP。
                    if let Some(queue) = out.as_deref_mut() {
                        queue.push(ObjectMessage::Mp(p).message()?);
                    }
                }
                _ => {}
            }
        }
        // 786170..78626F 暂停通知在使用技能之后、反击状态之前发送。
        for packet in self.runtime.damage.pauses.drain(..) {
            if let Some(queue) = out.as_deref_mut() {
                queue.push(packet.message()?);
            }
        }
        Ok(skill_mp)
    }

    /// 4FD040 单独发送状态并本机回放。附加对象的即时抓取与释放不排空技能、MP 等其它通知。
    pub fn apply_state_notification(&mut self, mut out: Option<&mut Vec<PeerMessage>>) -> Result<()> {
        // 764BB8、76A3CA 的帧事件先于 76A3D8 请求的站立。进入新状态生成的名单仍在 05 后发送。
        let pending = self.take_blessing_packets();
        if let Some(queue) = out.as_deref_mut() { queue.extend(pending); }
        let request = self.runtime.queue.flushSetStatePacket(|request| {
            if let Some(queue) = out.as_deref_mut() {
                let [network_id, object_id] = self.runtime.network_identity.context("missing state owner")?;
                self.objects.mark_before_state([network_id,object_id],queue.len());
                queue.push(
                    ObjectMessage::State(SetStatePacket {
                        network_id,
                        object_id,
                        state: request.state.native_code().try_into()?,
                        arguments: request.arguments.clone(),
                    })
                    .message()?,
                );
            }
            Ok(())
        })?;
        if let Some(request) = request {
            self.receive_state(&request)?;
        }
        // 707800 在 05 的拔枪入口取本轮追加序号，先于主弹和附加攻击发布。
        if let Some(message) = self.take_advanced_shots()
            && let Some(queue) = out.as_deref_mut()
        {
            queue.push(message);
        }
        // 718018 在 05 确认出手后发送所选目标和准星坐标，观察席不重新选点。
        if let Some((packet,point))=self.runtime.common_skills.detonation_packet.take()
            && let Some(queue)=out.as_deref_mut() {
            queue.push(packet.detonation_message(point)?);
        }
        for message in self.take_blessing_packets() {
            if let Some(queue)=out.as_deref_mut() {queue.push(message);}
        }
        // 79EEF9 在施法出手段产生 1A，先发状态，再发按本次场景顺序组成的目标表。
        if let Some(packet)=self.runtime.common_skills.area_packet.take()
            && let Some(queue)=out {
            queue.push(packet.message()?);
        }
        Ok(())
    }

    /// 按完整身份分派 0C、0D。只修改角色已有的 HP 和 MP，接收端不回发。
    pub fn receive_resource(&mut self, packet: ObjectMessage) -> Result<bool> {
        if self.runtime.network_identity != Some(packet.identity()) {
            return Ok(false);
        }
        match packet {
            ObjectMessage::Hp(p) => {
                self.runtime.receive_hp(&p)?;
            }
            ObjectMessage::Mp(p) => {
                self.receive_mp(&p)?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// 角色运动、状态、技能、生命、魔力和生成物都绑定发送席位，远端执行器没有控制权限。
    pub fn receive_object(
        &mut self,
        packet: ObjectMessage,
        seat: u8,
        map: &CNRDMap,
        motion: &mut Option<MotionPacket>,
    ) -> Result<bool> {
        let owner=self.runtime.network_identity.context("missing remote identity")?;
        self.receive_controlled(packet,seat,map,motion,owner)
    }

    /// 角色本体与地图 APC 共用投递入口，运动包的控制者由房间注册表指定。
    pub(crate) fn receive_controlled(&mut self,packet:ObjectMessage,seat:u8,map:&CNRDMap,
        motion:&mut Option<MotionPacket>, owner:[u16;2])->Result<bool>{
        self.receive_controlled_at(packet, seat, map, motion, owner, self.runtime.resources.now_ms)
    }

    /// 投掷物在房间推进前就可能收到控制席的落地状态。物理采样使用收件时刻，角色动作仍用自己的时钟。
    pub(crate) fn receive_controlled_at(&mut self,packet:ObjectMessage,seat:u8,map:&CNRDMap,
        motion:&mut Option<MotionPacket>, owner:[u16;2], received_at:i32)->Result<bool>{
        if IsMyControlObject(&self.runtime) {
            return Ok(false);
        }
        // 房间已经核对 sender 是此角色的控制席。跨席命中物件的网络域属于分配者。
        if let ObjectMessage::Destroy(id) = &packet
            && id[0] != passive_network(seat)
            && let Some(source) = self.runtime.network_identity
            && self.objects.receive_contact_end(source, *id)?
        {
            return Ok(true);
        }
        if packet.identity()[0] == passive_network(seat) {
            if let ObjectMessage::Destroy(id) = &packet
                && !self
                    .objects
                    .instances
                    .iter()
                    .any(|o| o.network_identity() == Some(*id))
                && self.cancel_equipment_identity(*id)
            {
                return Ok(true);
            }
            if let ObjectMessage::Motion(p)=&packet
                && let Some(accepted)=self.objects.receive_native_motion(owner[1],seat,p)? {return Ok(accepted);}
            let now = if let ObjectMessage::State(p) = &packet
                && self.objects.instances.iter().any(|o| o.network_identity()==Some(packet.identity()) && o.grenade_transition(p.state))
            {
                received_at
            } else {
                self.runtime.resources.now_ms
            };
            return self
                .objects
                .receive_instance(seat, packet, now, Some(crate::skill::SkillSource {
                    skills: &self.runtime.skills, modifier: &mut self.skill_environment.modifier,
                }));
        }
        let identity = self
            .runtime
            .network_identity
            .context("missing remote identity")?;
        if packet.identity() != identity {
            return Ok(false);
        }
        let inside = |position: [i32; 3]| {
            position[2] >= 0
                && map.can_place(&CollisionFootprint {
                    position,
                    width: 0,
                    depth: 0,
                    team: 0,
                    bounded_by_map: true,
                })
        };
        match packet {
            ObjectMessage::Motion(p) => {
                ensure!(
                    p.owner == owner && inside(p.position.map(crate::physics::round_coordinate)),
                    "invalid character motion"
                );
                *motion = Some(p);
                for (i, a) in self.runtime.physics.axes.iter_mut().enumerate() {
                    a.position = p.position[i];
                    a.velocity = p.velocity[i];
                    a.acceleration = p.acceleration[i];
                    a.acceleration_remaining_ms = p.remaining[i];
                }
                self.runtime.resources.facing = if p.direction == 0 {
                    MovementDirection::Left
                } else {
                    MovementDirection::Right
                };
                self.sync_strike_origin();
            }
            ObjectMessage::State(p) => self.receive_state_on_map(&StateRequest {
                state: CharacterState::from_native(p.state.into()),
                arguments: p.arguments,
                priority: 0,
                sent: true,
            }, map)?,
            ObjectMessage::Create(p) => {
                if p.identity[0] != passive_network(seat)
                    || (!inside(p.motion.position) && !self.permits_area_emission(map, &p)?)
                    || self
                        .objects
                        .instances
                        .iter()
                        .any(|o| o.peer_id == Some(p.identity))
                {
                    return Ok(false);
                }
                self.receive_passive(p)?;
            }
            ObjectMessage::UseSkill(p) => {
                self.receive_skill_use(&SkillUseNotification {
                    skill: p.skill,
                    level: p.level,
                    remaining_mp: p.remaining_mp,
                    run_skill_hooks: p.run_skill_hooks,
                })?;
                self.receive_mp(&MpPacket {
                    identity,
                    value: p.remaining_mp,
                })?;
            }
            ObjectMessage::Hp(_) | ObjectMessage::Mp(_) => return self.receive_resource(packet),
            _ => return Ok(false),
        }
        Ok(true)
    }
}

#[cfg(test)]
#[path = "peer_test.rs"]
mod tests;
