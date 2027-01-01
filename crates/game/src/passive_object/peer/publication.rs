//! 4FA528、51E7F0 物件登记、动作通知和回收。控制席和跨席分配共用同一份发布记录。
use super::super::{
    ObjectWorld, PassiveObject, exorcist_field as field, exorcist_magic as magic, factory::Class,
    mechanic_gseries as g, TWIN_GUN, TWIN_DASH_GUN,
};
use crate::character::state::CharacterState;
use anyhow::{Result, ensure};
use dnf_protocol::{nudp::PeerMessage, peer::*};

/// 只允许创建者自己的退出后移，无关席位或同帧其他包不参与排序。
fn returns_to_standing(previous: Option<&SetStatePacket>, owner: Option<[u16; 2]>) -> bool {
    previous.is_some_and(|s| {
        Some([s.network_id, s.object_id]) == owner
            && CharacterState::from_native(s.state.into()) == CharacterState::Standing
    })
}

impl PassiveObject {
    /// 三种待发模板在冲突分配与批次探测时的判据相同，冰墙碎片在取父号前尚无模板。
    fn has_creation(&self) -> bool {
        self.stationary_creation.is_some()
            || self.creation.is_some()
            || self.particle_creation.is_some()
    }

    /// 6E0D24、7203E3 的末发要早于换段，71FC4F 的投掷只早于站立。
    /// 714DD0 的跳射和 719A1D 的 EMP 由进入动作创建，保留 05 在前。
    fn before_owner_state(
        &self,
        index: u16,
        owner: Option<[u16; 2]>,
        previous: Option<&SetStatePacket>,
    ) -> bool {
        let Some(state) = previous.filter(|s| Some([s.network_id, s.object_id]) == owner) else {
            return false;
        };
        match &self.definition.class {
            Class::CNBlockBusterSub(..)
            | Class::CNPoisonMistArea
            | Class::CNVenomExplosion
            | Class::CNGaebolgPunch(_)
            | Class::CNExtruder(_)
            | Class::CNCrossShoot
            | Class::TwinBlade(_) => true,
            Class::TwinBullet(_) => matches!(u32::from(index), TWIN_GUN | TWIN_DASH_GUN),
            Class::CNDeflectWall
            | Class::CNFlashGlobe
            | Class::CNHammerOfContrition
            | Class::CNJudgement
            | Class::CNDoubleGunhawk(_) => {
                CharacterState::from_native(state.state.into()) == CharacterState::Standing
            }
            _ => match index {
                magic::DRAGON => true,
                magic::NIRVANA
                | magic::DARKNESS
                | field::OPPRESSION
                | field::THUNDER
                | field::HYUNMOO
                | field::BAEKHO => {
                    CharacterState::from_native(state.state.into()) == CharacterState::Standing
                }
                _ => false,
            },
        }
    }
}
impl PassiveObject {
    /// 4FD040 先发布状态。若 05h 回调本身产生 15h，提交到该状态为止，保留后续请求的顺序。
    pub(crate) fn publish_action_requests(
        &mut self,
        out: &mut Vec<PeerMessage>,
        through: Option<u8>,
    ) -> Result<()> {
        let (Some([network_id, object_id]), Some(queue)) =
            (self.peer_id, &mut self.action_requests)
        else {
            return Ok(());
        };
        let count = match through {
            None => queue.len(),
            Some(state) => queue.iter().position(|&s| s == state).map_or(0, |i| i + 1),
        };
        for state in queue.drain(..count) {
            out.push(
                ObjectMessage::State(SetStatePacket {
                    network_id,
                    object_id,
                    state,
                    arguments: Vec::new(),
                })
                .message()?,
            );
        }
        Ok(())
    }
}

impl ObjectWorld {
    /// 4FA610 在 05 前只保存已经发出的弹和 6E09B6 已产生的四字节 CNBodyHit。
    /// 进入新动作才产生的弹没有这个位置，仍按实际生成顺序发出。
    pub(crate) fn mark_before_state(&mut self, owner: [u16; 2], position: usize) {
        for o in &mut self.instances {
            let hit = matches!(o.stationary_creation.as_deref(),
                Some(super::super::StationaryCreation::Additional(p,data))
                if p.index==crate::jobs::fighter::BODY_OBJECT && data.len()==4 && p.owner==Some(owner));
            if hit || o.creation.as_ref().is_some_and(|p| p.owner == owner) {
                o.emitted_before_state.get_or_insert(position);
            }
        }
        for (packet, order) in &mut self.retired_shots {
            if packet.owner == owner {
                order.get_or_insert(position);
            }
        }
    }

    /// 69F610 的墙体需要等父件取到网络号才写定点创建，首帧即失效的直线弹另在回收表中。
    pub fn pending_creations(&self) -> bool {
        !self.retired_shots.is_empty()
            || self.instances.iter().any(|o| {
                o.rose_state_pending() || o.has_creation() || o.pending_wall_piece(self.remote)
                    || o.pending_dual_notifications()
            })
    }

    /// 4FA610 把角色原座位分给新实例。只在控制端实际发送时登记一次。
    pub fn publish_creations(&mut self, seat: u8, out: &mut Vec<PeerMessage>) -> Result<()> {
        self.publish_from(seat, out, 0, None)
    }

    /// 4FA528、51E7F0 在跨席创建时从发射席取号，登记与后续 17 仍在原来源物件表。
    pub(crate) fn publish_from(
        &mut self,
        seat: u8,
        out: &mut Vec<PeerMessage>,
        start: usize,
        mut allocator: Option<&mut ObjectWorld>,
    ) -> Result<()> {
        let first = out.len();
        // 仅解码进入本批前的最后一条状态，物件自身随后发布的 05 不得改变退出判定。
        let previous = out
            .last()
            .filter(|m| m.opcode == SET_STATE)
            .and_then(|m| SetStatePacket::decode_body(&m.body).ok());
        let mut precedes_exit = false;
        let mut before_state = Vec::new();
        // 4FA610 已创建、但在第一次遍历中撞墙的直线弹仍须先于地形子物件和 17h 上网。
        if start == 0 && allocator.is_none() {
            for (mut p, order) in std::mem::take(&mut self.retired_shots) {
                p.identity[0] = passive_network(seat);
                if self.summon_ids.contains(&p.identity[1])
                    || self.reserved_summons.contains(&p.identity[1])
                {
                    p.identity[1] = self.allocate_id()?;
                }
                ensure!(
                    self.published.insert(p.identity),
                    "duplicate retired passive object"
                );
                let message = ObjectMessage::Create(p).message()?;
                if let Some(at) = order {
                    before_state.push((at, message));
                } else {
                    out.push(message);
                }
            }
        }
        // 66164B 的首发可能与开火阶段在同一帧。已登记的队伍在队员弹丸之前发 05。
        for o in &mut self.instances[start..] {
            if o.rose_firing() {
                o.publish_rose(out)?;
            }
        }
        let mut burst = Vec::new();
        for i in start..self.instances.len() {
            // 主件的 05 和子件的父身份在本件取号前处理，跨席分配不能提前。
            match self.instances[i].definition.index {
                g::ROTOR | g::DRONE => self.bind_g_manager(i)?,
                g::CORONA_BULLET if self.instances[i].particle_creation.is_some() => {
                    self.publish_g_shot(out)
                }
                index if index == u32::from(Self::ICE_WALL_PIECE) => self.publish_wall_piece(i),
                _ => {}
            }
            let o = &self.instances[i];
            let mut uid = o.id as u16;
            // 物件已经进入动作表，改动本地编号会让待发命令找不到来源。只为冲突的网络号另行分配。
            if let Some(pool) = allocator.as_deref_mut() {
                uid = pool.allocate_id()?;
                self.instances[i].bind_separate_controller(true);
            } else if o.has_creation()
                && (self.summon_ids.contains(&uid) || self.reserved_summons.contains(&uid))
            {
                uid = self.allocate_id()?;
            }
            // EMP 派生物使用已分配的网络号，白虎即使没有新建包也要先交付传球请求。
            let object = &self.instances[i];
            if object.stationary_creation.is_some()
                && matches!(
                    object.definition.class,
                    Class::CNEmpLightningHit(_) | Class::CNEmpBombSub(_) | Class::CNEmpBombExp(_)
                )
            {
                self.bind_emp_publication(i, [passive_network(seat), uid], out)?;
            } else if object.definition.index == u32::from(field::BAEKHO) {
                self.publish_baekho_request(i, out);
            }
            let o = &mut self.instances[i];
            if let Some(creation) = o.stationary_creation.take() {
                use crate::passive_object::StationaryCreation;
                let id = [passive_network(seat), uid];
                ensure!(self.published.insert(id), "duplicate stationary object");
                o.peer_id = Some(id);
                o.bind_warning_identity(id);
                o.action_requests.get_or_insert_with(Vec::new);
                let message = match *creation {
                    StationaryCreation::ShockWaveArea(mut p, target) => {
                        p.identity = id;
                        p.message_with_secondary(target)
                    }
                    // 701259、4FA49B 的第二归属同为施放角色。
                    StationaryCreation::VeiledCut(mut p, owner) => {
                        p.identity = id;
                        p.message_with_secondary(owner)
                    }
                    StationaryCreation::WaveSpinArea(mut p) => {
                        p.identity = id;
                        p.message()
                    }
                    StationaryCreation::WillDriver(mut p) => {
                        // 一次更新跨过第 3、5 帧时，76281F 的创建仍须早于 767D3A 的退出。
                        precedes_exit |=
                            p.data[0] == 0 && returns_to_standing(previous.as_ref(), p.owner);
                        p.identity = id;
                        p.message()
                    }
                    StationaryCreation::EarthBreak(mut p) => {
                        // 6E49C6 和 6E4A7F 的两次定点创建都在 6EB79B 申请站立前完成。
                        precedes_exit |= returns_to_standing(previous.as_ref(), p.owner);
                        p.identity = id;
                        p.message()
                    }
                    StationaryCreation::Empty(mut p, secondary) => {
                        p.identity = id;
                        p.message_with_secondary(secondary)
                    }
                    StationaryCreation::KallaFire(mut p) => {
                        p.identity = id;
                        p.message()
                    }
                    StationaryCreation::Additional(mut p, data) => {
                        precedes_exit |= o.before_owner_state(p.index, p.owner, previous.as_ref());
                        p.identity = id;
                        o.additional_creation_message(&p, &data)
                    }
                    StationaryCreation::SunBurst(mut p, owner) => {
                        p.identity = id;
                        p.message_with_secondary(owner)
                    }
                    StationaryCreation::Vane(mut p, owner) => {
                        p.identity = id;
                        p.message_with_secondary(owner)
                    }
                    StationaryCreation::GhostDrive(mut p, owner) => {
                        p.identity = id;
                        p.message_with_secondary(owner)
                    }
                    StationaryCreation::Hop(mut p) => {
                        p.identity = id;
                        p.message()
                    }
                    StationaryCreation::Scaled(mut p) => {
                        p.identity = id;
                        p.message()
                    }
                    StationaryCreation::BlacheSwamp(mut p) => {
                        p.identity = id;
                        p.message()
                    }
                    StationaryCreation::Blache(mut p) => {
                        p.identity = id;
                        p.message()
                    }
                    StationaryCreation::OutRageFloor(mut p) => {
                        p.identity = id;
                        p.message()
                    }
                    StationaryCreation::OutRageBlood(mut p) => {
                        p.identity = id;
                        p.message()
                    }
                    StationaryCreation::Hellbenter(mut p) => {
                        p.identity = id;
                        p.message()
                    }
                    StationaryCreation::GuardWave(mut p) => {
                        p.identity = id;
                        p.message()
                    }
                    StationaryCreation::WaveEyeClaw(mut p) => {
                        p.identity = id;
                        p.message()
                    }
                    StationaryCreation::WaveEyeSpear(mut p) => {
                        p.identity = id;
                        p.message()
                    }
                    StationaryCreation::Actor(mut p, owner) => {
                        p.identity = id;
                        p.message_with_secondary(owner)
                    }
                    StationaryCreation::Target(mut p) | StationaryCreation::Explosion(mut p) => {
                        p.identity = id;
                        p.message()
                    }
                };
                if let Some(at) = o.emitted_before_state.take() {
                    before_state.push((at, message));
                } else {
                    out.push(message);
                }
            }
            o.publish_chaser_states(out)?;
            o.publish_dual_hits(out);
            if let Some(mut p) = o.particle_creation.take() {
                // 6E2E4F 的出手层和施法时钟可能在一次更新内同时结束，先登记念气波再退出施法。
                // 764163 的投掷同样早于 769805 的站立请求，观察席退出状态 38 时会撤销本次资格。
                precedes_exit |= matches!(
                    o.definition.class,
                    Class::CNEnergyBall(_) | Class::CNThrowWeapon | Class::CNSpearOfVictory
                ) && returns_to_standing(previous.as_ref(), Some(p.owner));
                p.identity = [passive_network(seat), uid];
                ensure!(self.published.insert(p.identity), "duplicate moving object");
                o.peer_id = Some(p.identity);
                o.action_requests.get_or_insert_with(Vec::new);
                if let Some(group) = o.particle_batch.take() {
                    burst.push(*p);
                    if self
                        .instances
                        .get(i + 1)
                        .is_some_and(|next| next.particle_batch == Some(group))
                    {
                        continue;
                    }
                    out.push(PeerMessage {
                        kind: 2,
                        opcode: CREATE_PASSIVE_OBJECT,
                        body: PassiveObjectPacket::encode_burst(&burst)?,
                    });
                    burst.clear();
                    continue;
                }
                out.push(crate::global::projectile::SendCreatePassiveObjectPacketParticleInfo(&p)?);
            }
            if let Some(p) = &mut o.creation {
                p.identity[1] = uid;
            }
            if let Some(p) = o.take_creation(passive_network(seat)) {
                // 78A9F8 直接发 15h，78F7DF、78F863、78F8F0 只排队请求状态。
                // 一帧内同时发射并收招时，接收端仍需在原动作中安装该投射物。
                // 71BBD3、71CF4F、71DD38、71E753 的末发必须仍在原动作中安装。
                // 按实际登记顺序区分帧内发射和 05h 入口发射，不能把新动作的第一发一起提前。
                if let Some(at) = o.emitted_before_state.take() {
                    ensure!(
                        self.published.insert(p.identity),
                        "duplicate live passive object"
                    );
                    before_state.push((at, ObjectMessage::Create(p).message()?));
                    continue;
                }
                if let Some(s) = previous.as_ref()
                    && [s.network_id, s.object_id] == p.owner
                    && super::super::kalla::before_exit(p.index, s)
                {
                    precedes_exit = true;
                }
                let id = p.identity;
                let message = ObjectMessage::Create(p).message()?;
                ensure!(self.published.insert(id), "duplicate live passive object");
                out.push(message);
            }
        }
        for o in &mut self.instances[start..] {
            o.publish_rose(out)?;
        }
        if allocator.is_none() {
            self.publish_actions(out)?;
        }
        if precedes_exit && first > 0 {
            out[first - 1..].rotate_left(1);
        }
        // 同一批次可以连续进入不同动作。按请求入队位置倒序插入，保留每个动作中各发的原顺序。
        before_state.sort_by_key(|(at, _)| *at);
        for (at, message) in before_state.into_iter().rev() {
            out.insert(at.min(first), message);
        }
        for o in &mut self.instances[start..] {
            o.publish_extruder(out)?;
        }
        Ok(())
    }

    /// AEDA81 和 AE7A27 通过 +2A0、+2A4 请求 ACT 动作。发送本次创建回调后尚未提交的状态。
    fn publish_actions(&mut self, out: &mut Vec<PeerMessage>) -> Result<()> {
        for o in &mut self.instances {
            o.publish_action_requests(out, None)?;
        }
        Ok(())
    }

    /// 4A5DD0 的已发送标志随实例生命周期清除。先发命中，再回收本帧消亡或已从场景移除的对象。
    pub fn publish_removals(&mut self, out: &mut Vec<PeerMessage>) -> Result<()> {
        self.publish_actions(out)?;
        if !self.remote && !self.published.is_empty() {
            self.publish_frost_contacts(out)?;
        }
        self.retire_published(Some(out))
    }

    /// 单人也要清掉旧登记，存活的父对象仍用 published 选择后继行为。
    pub(crate) fn retire_published(
        &mut self,
        mut out: Option<&mut Vec<PeerMessage>>,
    ) -> Result<()> {
        if self.published.is_empty() {
            return Ok(());
        }
        let live = &mut self.live_peer_ids;
        live.clear();
        for o in &self.instances {
            if let Some(id) = o.peer_id {
                if !o.dead {
                    live.push(id);
                } else if o.disarmed() {
                    // 13h 可能晚于本帧场景更新。5EFBE0 在两席各自停用，不经 +170。
                    self.published.remove(&id);
                }
            }
        }
        live.sort_unstable();
        for id in self
            .published
            .extract_if(.., |id| live.binary_search(id).is_err())
        {
            if let Some(messages) = out.as_deref_mut() {
                messages.push(ObjectMessage::Destroy(id).message()?);
            }
        }
        Ok(())
    }
}
