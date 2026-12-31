//! 75DD21…75DE33。人物、APC、怪物共用同一份 CNBodyHit 附加区，创建席与归属可以不同。
use crate::global::object::{GetDirection, GetObjectWeight, GetState, IsMyControlObject};
use super::*;
use crate::{
    action::Key, animation::AnimationFrame, combat::hit_history::HitHistory,
    jobs::player::PlayerCharacter, passive_object::ObjectSpawn,
};
use dnf_protocol::{nudp::PeerMessage, peer::StationaryObjectPacket};

use crate::global::network::GetObjectId;

/// 75DCAF 保留受体身份直至直击及创建分别完成。两项各只接受一次。
pub(super) struct Throw {
    pub(super) key: u32,
    data: [u8; 25],
    direct: bool,
    pub(super) created: bool,
}

impl Throw {
    /// 562760 用第 5 列取百分比、第 4 列取固定值，写入的 WORD 是相对 100 的增量。
    pub(super) fn new(key: u32, percent: i32, fixed: i32) -> Result<Self> {
        let (bonus, damage) = basic::skill_damage_parts(percent, fixed)?;
        let mut data = [0; 25];
        data[..4].copy_from_slice(&damage.to_le_bytes());
        data[8..10].copy_from_slice(&(-1i16).to_le_bytes());
        data[18..22].copy_from_slice(&100000i32.to_le_bytes());
        data[22] = 5;
        data[23..].copy_from_slice(&(bonus as i16).to_le_bytes());
        Ok(Self {
            key,
            data,
            direct: false,
            created: false,
        })
    }

    /// 75DD02 不再次判交，原点相对施放者而非受体。
    pub(super) fn contact(
        &mut self,
        r: &CharacterRuntime,
    ) -> Option<crate::collision::CollisionBox> {
        if std::mem::replace(&mut self.direct, true) {
            return None;
        }
        let [x, y, z] = r.position();
        Some(crate::collision::CollisionBox::from_bounds([
            x + if GetDirection(&r.resources) == MovementDirection::Right {
                80
            } else {
                -80
            },
            y,
            z + 64,
            0,
            0,
            0,
        ]))
    }
}

/// 6B636D 的初始受击框来自实际被抛对象。
pub(crate) struct Body<'a> {
    pub target: [u16; 2],
    pub hit_key: u32,
    pub position: [i32; 3],
    pub right: bool,
    pub weight: i32,
    pub frame: Option<&'a AnimationFrame>,
}

impl<'a> Body<'a> {
    /// 复用决斗与 APC 的命中历史编号。
    pub(super) fn character(r: &'a CharacterRuntime, key: u32) -> Self {
        let target = [(key >> 16) as u16, key as u16];
        Self {
            target,
            hit_key: if target[0] == 0 {
                key
            } else {
                HitHistory::party_target(target)
            },
            position: r.position(),
            right: GetDirection(&r.resources) == MovementDirection::Right,
            weight: GetObjectWeight(&r.resources.attributes),
            frame: r.resources.motions.current_frame(),
        }
    }
}

impl Smasher {
    /// 6B5C80、6B5FF6 使用既有体重修正和初始排除，控制端及副本都会装入相同的攻击实例。
    pub(super) fn install(
        &mut self,
        world: &mut ObjectWorld,
        owner: Option<[u16; 2]>,
        body: Body<'_>,
        binding: Option<(u16, Option<u16>)>,
        local: bool,
        now: i32,
    ) -> Result<Option<StationaryObjectPacket<25>>> {
        let Some(t) = self
            .thrown
            .as_mut()
            .filter(|t| !t.created && t.key == GetObjectId(body.target))
        else {
            return Ok(None);
        };
        let id = world.stationary_with_binding(
            ObjectSpawn {
                definition: self.body.clone(),
                master: owner.map(Key::Character),
                level: t.key as i32,
            },
            body.position,
            body.right,
            now,
            binding,
        )?;
        let o = world
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing 24031")?;
        let value = u32::from_le_bytes(t.data[..4].try_into()?);
        o.install_body_hit(t.key, body.hit_key, value, body.weight)?;
        o.attack
            .as_mut()
            .context("missing smasher ATK")?
            .damage_bonus = i32::from(i16::from_le_bytes(t.data[23..].try_into()?));
        o.copy_body_boxes(body.position, body.right, body.frame);
        o.bind_separate_controller(local);
        t.created = true;
        let Some((network, uid)) = binding else {
            return Ok(None);
        };
        let identity = [network, uid.unwrap_or(id as u16)];
        // 17h 仍由分配身份的控制席发送。施放者收到的镜像不能在回收时回送同一编号。
        if local {
            world.published.insert(identity);
        }
        Ok(Some(StationaryObjectPacket {
            owner,
            identity,
            index: self.body.index.try_into()?,
            parameter: t.key as i32,
            position: body.position.map(|n| n as i16),
            direction: body.right.into(),
            data: t.data,
        }))
    }
}

impl PlayerCharacter {
    /// 场景只在进入冲刺且尚未取帧时需要借用全体活动角色。
    pub fn needs_smasher_dash_boxes(&self) -> bool {
        self.priest_actions.smasher.as_ref().and_then(|s| s.dash_target(&self.runtime)).is_some()
    }

    /// 76DD79 对已确认的组合编号只取一次当前主体，未进入冲刺的角色无需扫描场景。
    pub(crate) fn prepare_smasher_dash<'a>(
        &mut self,
        find: impl FnOnce(u32) -> Option<(i32, &'a mut crate::animation::CNRDAnimation)>,
    ) -> Result<()> {
        if let Some(s) = &mut self.priest_actions.smasher
            && let Some(id) = s.dash_target(&self.runtime)
        {
            s.install_dash_boxes(&mut self.runtime, find(id))?;
        }
        Ok(())
    }

    /// 7680BE 的冲刺可以打中旁边其他目标，不接受手中受体的普通判交。
    pub fn smasher_dashing(&self) -> bool {
        GetState(&self.runtime.action) == state()
            && self
                .priest_actions.smasher
                .as_ref()
                .is_some_and(|s| s.phase == Phase::Dash)
    }

    /// 75DCA9 到抛出动作结束前仍能辨认已经结算的受体，拒绝重传的 13。
    pub fn smasher_throwing(&self, target: [u16; 2]) -> bool {
        GetState(&self.runtime.action) == state()
            && self
                .priest_actions.smasher
                .as_ref()
                .and_then(|s| s.thrown.as_ref())
                .is_some_and(|t| t.key == GetObjectId(target))
    }

    /// 75DB6E 抛出动作只指定已抓取受体。怪物由其控制席发送 13 和 15。
    pub fn smasher_target(&self) -> Option<[u16; 2]> {
        let t = self.priest_actions.smasher.as_ref()?.thrown.as_ref()?;
        (!t.created).then_some([(t.key >> 16) as u16, t.key as u16])
    }

    /// 地城攻击按怪物自身历史键登记。直击忽略冲刺段与抛出段为避免普通判交而登记的排除项。
    pub(crate) fn smasher_direct(
        &mut self,
        target: [u16; 2],
        key: u32,
    ) -> Option<crate::collision::CollisionBox> {
        let t = self.priest_actions.smasher.as_mut()?.thrown.as_mut()?;
        if t.key != GetObjectId(target) || GetState(&self.runtime.action) != state() {
            return None;
        }
        let hit = t.contact(&self.runtime)?;
        self.runtime
            .resources
            .motions
            .hit_history
            .objects
            .remove(&key);
        Some(hit)
    }

    /// 4FA3A0 在控制席登记并序列化，单机不分配对等编号。
    pub(crate) fn smasher_body(
        &mut self,
        body: Body<'_>,
        binding: Option<(u16, Option<u16>)>,
        now: i32,
    ) -> Result<Option<PeerMessage>> {
        let Some(s) = &mut self.priest_actions.smasher else {
            return Ok(None);
        };
        Ok(s.install(
            &mut self.objects,
            self.runtime.network_identity,
            body,
            binding,
            true,
            now,
        )?
        .map(|p| p.message()))
    }

    /// 94500B 校验原归属、控制席、身份、附加区。位置由已同步的受击主体给出。
    pub(crate) fn accept_smasher_body(
        &mut self,
        body: Body<'_>,
        network: u16,
        p: StationaryObjectPacket<25>,
        now: i32,
    ) -> Result<bool> {
        let Some(s) = &mut self.priest_actions.smasher else {
            return Ok(false);
        };
        let Some(t) = s.thrown.as_ref() else {
            return Ok(false);
        };
        if p.identity[0] != network
            || p.identity[1] == u16::MAX
            || p.owner.is_none()
            || p.owner != self.runtime.network_identity
            || p.parameter as u32 != t.key
            || t.key != GetObjectId(body.target)
            || t.created
            || !p.direction.horizontal()
            || p.data != t.data
            || u32::from(p.index) != s.body.index
            || self
                .objects
                .instances
                .iter()
                .any(|o| o.network_identity() == Some(p.identity))
        {
            return Ok(false);
        }
        Ok(s.install(
            &mut self.objects,
            p.owner,
            body,
            Some((network, Some(p.identity[1]))),
            false,
            now,
        )?
        .is_some())
    }

    /// 75DD1C 解除后由目标控制席发起一次直击。13 不能使用有体积的普通碰撞或 STUCK。
    pub fn receive_smasher_direct(&mut self, packet: &dnf_protocol::peer::HitPacket) -> bool {
        if packet.stuck
            || packet.contact_remaining[2..] != [0; 3]
            || self.runtime.network_identity != Some(packet.attacker)
            || self.smasher_target() != Some(packet.target)
            || GetState(&self.runtime.action) != state()
        {
            return false;
        }
        self.priest_actions.smasher
            .as_mut()
            .and_then(|s| s.thrown.as_mut())
            .and_then(|t| t.contact(&self.runtime))
            .is_some()
    }

    /// 75DE33 的发起者须已处理本次直击且确为受体控制者。
    fn publishes_body(&self, target: &Self) -> Option<[u16; 2]> {
        let id = self.smasher_target()?;
        (target.runtime.network_identity == Some(id)
            && IsMyControlObject(&target.runtime)
            && self.priest_actions.smasher.as_ref()?.thrown.as_ref()?.direct)
            .then_some(id)
    }

    /// 4FA3A0 由 APC 的控制席分配编号。施放者在本机时使用自己的对象表。
    pub(crate) fn publish_smasher_for_apc(
        &mut self,
        target: &Self,
        pool: Option<&mut ObjectWorld>,
        network: u16,
        now: i32,
        out: &mut Vec<PeerMessage>,
    ) -> Result<()> {
        let Some(id) = self.publishes_body(target) else {
            return Ok(());
        };
        let uid = pool.unwrap_or(&mut self.objects).allocate_id()?;
        if let Some(msg) = self.smasher_body(
            Body::character(&target.runtime, GetObjectId(id)),
            Some((network, Some(uid))),
            now,
        )? {
            out.push(msg);
        }
        Ok(())
    }

    /// 75DE33 决斗受体完成状态四及直击结算后再分配网络号。
    pub fn publish_smasher_body(
        &mut self,
        target: &mut Self,
        network: u16,
        now: i32,
        out: &mut Vec<PeerMessage>,
    ) -> Result<()> {
        let Some(id) = self.publishes_body(target) else {
            return Ok(());
        };
        let uid = target.objects.allocate_id()?;
        if let Some(msg) = self.smasher_body(
            Body::character(&target.runtime, GetObjectId(id)),
            Some((network, Some(uid))),
            now,
        )? {
            out.push(msg);
        }
        Ok(())
    }

    /// 944CEE 由客户端核过对端身份和席位，仍要求其本人是本次抓取的实际受体。
    pub fn receive_smasher_body(
        &mut self,
        target: &Self,
        network: u16,
        p: StationaryObjectPacket<25>,
        now: i32,
    ) -> Result<bool> {
        let Some(id) = target.runtime.network_identity else {
            return Ok(false);
        };
        if IsMyControlObject(&target.runtime)
            || target.runtime.hp.dead
            || GetState(&target.runtime.action) != CharacterState::Damage
        {
            return Ok(false);
        }
        self.accept_smasher_body(
            Body::character(&target.runtime, GetObjectId(id)),
            network,
            p,
            now,
        )
    }
}
