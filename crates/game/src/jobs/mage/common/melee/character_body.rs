//! 736ADD..736CE1 的目标是 IRDActiveObject。角色和怪物共用 CNBodyHit 的攻击、附加区和反弹。
use crate::global::attack::SetCurrentAttackBonusRate;
use crate::global::motion::GetVelocity;
use crate::global::object::{GetDirection, GetObjectWeight, GetState, GetZPos, IsMyControlObject};
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;
use crate::{
    action::Key,
    character::{action_entry::ActionMotion, state::DamagePhase},
    collision::CollisionBox,
    combat::{character_hit::HitCharacter, hit_history::HitHistory},
    passive_object::{ObjectSpawn, ObjectWorld, PassiveObject},
    physics::AxisMotionState,
};
use dnf_protocol::{
    nudp::PeerMessage,
    peer::{HitPacket, ObjectDirection, StationaryObjectPacket},
};

pub(super) struct Flight {
    params: PalmHit,
    identity: Option<[u16; 2]>,
    entered: bool,
    wall: bool,
}

impl PalmHit {
    /// 6B5D15、6B5E77 起的速度、高度与百分比按有符号 WORD 读取。
    pub(crate) fn word(&self, pos: usize) -> i32 {
        i16::from_le_bytes([self.data[pos], self.data[pos + 1]]).into()
    }

    /// 6B6760 物件朝向和绑定者同步，墙面碰撞只向相反方向请求一次浮空。
    pub(crate) fn rebound(&self, right: bool) -> Vec<i32> {
        vec![i32::from(!right), 0, 1, self.word(6), self.word(4)]
    }

    /// 6B6649 换墙壁 ATK 后重新建立历史，在受体身高中点执行一次 4FAF50。
    pub(crate) fn wall_contact(
        &self,
        o: &mut PassiveObject,
        target: [u16; 2],
        position: [i32; 3],
        height: i32,
    ) -> CollisionBox {
        let mut wall = (*self.wall).clone();
        SetCurrentAttackBonusRate(&mut wall, self.word(25));
        o.attack = Some(wall);
        o.history.reset_for_attack();
        let [x, y, z] = position;
        let point = crate::global::attack::GetActObjectOffsetBoundRect([x, y, z], [0, 0, height / 2]);
        o.bind_single_contact(target, point, [0, 0]);
        point
    }

    /// 736CCA 方向为 4，传递受击对象的原 +48 组合值，实际位置由 6B637E 逐帧跟随。
    pub(crate) fn message(
        &self,
        owner: [u16; 2],
        identity: [u16; 2],
        parameter: i32,
        position: [i32; 3],
    ) -> PeerMessage {
        StationaryObjectPacket {
            owner: Some(owner),
            index: PALM_BODY,
            identity,
            parameter,
            direction: ObjectDirection::Neutral,
            position: position.map(|n| n as i16),
            data: [],
        }
        .message_with_additional_data(&self.data)
    }
}

use crate::global::network::GetObjectId;

impl Flight {
    /// 新对象放在攻击者的对象集合，受击控制席只提供本次分配的身份。
    fn install(
        &mut self,
        world: &mut ObjectWorld,
        actor: [u16; 2],
        id: [u16; 2],
        target: &CharacterRuntime,
        now: i32,
    ) -> Result<()> {
        let victim = target.network_identity.context("missing body target")?;
        let parameter = GetObjectId(victim);
        let right = GetDirection(&target.resources) == MovementDirection::Right;
        world.stationary_with_binding(
            ObjectSpawn {
                definition: self.params.definition.clone(),
                level: parameter as i32,
                master: Some(Key::Character(actor)),
            },
            target.position(),
            right,
            now,
            Some((id[0], Some(id[1]))),
        )?;
        let o = world.instances.last_mut().context("missing 23029")?;
        o.install_body_hit(
            parameter,
            HitHistory::party_target(victim),
            0,
            GetObjectWeight(&target.resources.attributes),
        )?;
        o.attack
            .as_mut()
            .context("missing HandStrikeHit")?
            .damage_bonus = self.params.word(23);
        o.copy_body_boxes(target.position(), right, None);
        self.identity = Some(id);
        world.published.insert(id);
        Ok(())
    }
}

impl PlayerCharacter {
    /// 只借出已通过公共命中判定的受体和攻击者的当前动作。
    pub(in crate::jobs) fn record_palm_body(
        &mut self,
        target: &mut dyn HitCharacter,
    ) -> Result<()> {
        let Some(mage) = self.profession.mage_mut() else {
            return Ok(());
        };
        mage.melee.record_palm_body(
            &self.runtime,
            &mut self.skill_environment.modifier,
            &mut self.objects,
            target,
        )
    }
    /// 受击者控制席分配 UID，物件仍归原攻击者。
    pub fn publish_palm_body(
        &mut self,
        target: &mut Self,
        network: u16,
        now: i32,
        out: &mut Vec<PeerMessage>,
    ) -> Result<()> {
        let Some(mage) = self.profession.mage_mut() else {
            return Ok(());
        };
        mage.melee.publish_palm_body(
            &self.runtime,
            &mut self.objects,
            &target.runtime,
            &mut target.objects,
            network,
            now,
            out,
        )
    }
    /// 已经定位的发报席和角色身份由本次落花掌复核。
    pub fn receive_palm_body(
        &mut self,
        target: &Self,
        network: u16,
        body: &[u8],
        now: i32,
    ) -> Result<bool> {
        let Some(mage) = self.profession.mage_mut() else {
            return Ok(false);
        };
        mage.melee.receive_palm_body(
            &self.runtime,
            &mut self.objects,
            &target.runtime,
            network,
            body,
            now,
        )
    }
    /// 沿用角色物理更新后同步被击飞者的时点。
    pub fn sync_palm_body(
        &mut self,
        target: &mut Self,
    ) -> Result<Option<([u16; 2], CollisionBox)>> {
        let Some(mage) = self.profession.mage_mut() else {
            return Ok(None);
        };
        mage.melee
            .sync_palm_body(&mut self.objects, &mut target.runtime)
    }
    /// 把墙击交给原攻击者持有的飞行记录。
    pub fn receive_palm_wall(&mut self, p: &HitPacket, target: &Self) -> bool {
        let Some(mage) = self.profession.mage_mut() else {
            return false;
        };
        mage.melee
            .receive_palm_wall(&mut self.objects, p, &target.runtime)
    }
}

impl Melee {
    /// 736B10 依次检查受击类型、+32C 和倒地动作 +39C。非控制席只记下可核验的 13。
    fn record_palm_body(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        world: &mut ObjectWorld,
        target: &mut dyn HitCharacter,
    ) -> Result<()> {
        let Some(params) = self.palm_hit(r, m) else {
            return Ok(());
        };
        let Some(victim) = target.runtime().network_identity else {
            return Ok(());
        };
        let motions = &target.runtime().resources.motions;
        if motions.damage_type() != 0
            || motions.body_motion(ActionMotion::DamageDown, 0).is_none()
            || target.defense_against(1, &r.resources.motions.attack)?.kind != 0
        {
            return Ok(());
        }
        let flights = &mut self.bodies;
        let old = flights.insert(
            victim,
            Flight {
                params,
                identity: None,
                entered: false,
                wall: false,
            },
        );
        if let Some(id) = old.and_then(|f| f.identity)
            && let Some(o) = world
                .instances
                .iter_mut()
                .find(|o| !o.dead && o.network_identity() == Some(id))
        {
            o.destroy()?;
        }
        Ok(())
    }

    /// 736B01 由受击角色控制席在 13 确认后分配 UID、发送一次 15，原攻击者不变。
    fn publish_palm_body(
        &mut self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        target: &CharacterRuntime,
        target_world: &mut ObjectWorld,
        network: u16,
        now: i32,
        out: &mut Vec<PeerMessage>,
    ) -> Result<()> {
        let (Some(actor), Some(victim)) = (r.network_identity, target.network_identity) else {
            return Ok(());
        };
        let Some(f) = self.bodies.get_mut(&victim) else {
            return Ok(());
        };
        if f.identity.is_some() || !IsMyControlObject(target) {
            return Ok(());
        }
        let id = [network, target_world.allocate_id()?];
        f.install(world, actor, id, target, now)?;
        out.push(
            f.params
                .message(actor, id, GetObjectId(victim) as i32, target.position()),
        );
        Ok(())
    }

    /// 944CEE 先按真实发送席定位被击飞者，再核对已有命中、直接归属与两种合法的附加区。
    fn receive_palm_body(
        &mut self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        target: &CharacterRuntime,
        network: u16,
        body: &[u8],
        now: i32,
    ) -> Result<bool> {
        let (Some(actor), Some(victim)) = (r.network_identity, target.network_identity) else {
            return Ok(false);
        };
        let Some(f) = self.bodies.get_mut(&victim) else {
            return Ok(false);
        };
        if f.identity.is_some() || IsMyControlObject(target) {
            return Ok(false);
        }
        let (id, position) = if f.params.data.len() == 25 {
            let Ok(p) = StationaryObjectPacket::<25>::decode_body(body) else {
                return Ok(false);
            };
            (p.identity, p.position)
        } else {
            let Ok(p) = StationaryObjectPacket::<27>::decode_body(body) else {
                return Ok(false);
            };
            (p.identity, p.position)
        };
        if id[0] != network
            || id[1] == u16::MAX
            || world
                .instances
                .iter()
                .any(|o| o.network_identity() == Some(id))
        {
            return Ok(false);
        }
        // 两端的目标坐标由移动包另行同步，创建位置不用于攻击和碰撞。
        let valid = f.params.message(
            actor,
            id,
            GetObjectId(victim) as i32,
            position.map(i32::from),
        );
        if valid.body != body {
            return Ok(false);
        }
        f.install(world, actor, id, target, now)?;
        Ok(true)
    }

    /// 6B62F0 复制实际角色的受击框。受击端在 X 轴受阻时触发墙击，其他席只回放接触。
    fn sync_palm_body(
        &mut self,
        world: &mut ObjectWorld,
        target: &mut CharacterRuntime,
    ) -> Result<Option<([u16; 2], CollisionBox)>> {
        let Some(victim) = target.network_identity else {
            return Ok(None);
        };
        let Some(f) = self.bodies.get_mut(&victim) else {
            return Ok(None);
        };
        let Some(id) = f.identity else {
            return Ok(None);
        };
        let Some(o) = world
            .instances
            .iter_mut()
            .find(|o| !o.dead && o.network_identity() == Some(id))
        else {
            self.bodies.remove(&victim);
            return Ok(None);
        };
        let t = target;
        if GetState(&t.action) == CharacterState::Damage {
            f.entered = true;
        }
        if t.hp.dead
            || f.entered
                && (GetState(&t.action) != CharacterState::Damage
                    || crate::global::state::GetDownState(&t.action) == DamagePhase::Recovery)
            || !f.entered
                && IsMyControlObject(t)
                && t.pending_request()
                    .is_none_or(|r| r.state != CharacterState::Damage)
        {
            o.destroy()?;
            self.bodies.remove(&victim);
            return Ok(None);
        }
        if !f.entered || f.wall {
            return Ok(None);
        }
        o.follow_thrown_body(t)?;
        if !IsMyControlObject(t)
            || t.horizontal_motion != AxisMotionState::Blocked
            || f.params.data.len() != 27
        {
            return Ok(None);
        }
        f.wall = true;
        let point = f.params.wall_contact(o, victim, t.position(), t.height);
        if GetZPos(t) >= f.params.word(8) || GetVelocity(&t.physics, 2) >= 0. {
            let right = GetDirection(&t.resources) == MovementDirection::Right;
            AddSetStatePacketActiveObject(
                &mut t.queue,
                CharacterState::Damage,
                f.params.rebound(right),
                3,
                true,
            );
        }
        Ok(Some((id, point)))
    }

    /// 撞墙时 13 指向最初在历史中排除的被击飞者，只有满蓄的已绑定物件能受理一次。
    fn receive_palm_wall(
        &mut self,
        world: &mut ObjectWorld,
        p: &HitPacket,
        target: &CharacterRuntime,
    ) -> bool {
        let Some(f) = self.bodies.get_mut(&p.target) else {
            return false;
        };
        if f.wall
            || f.params.data.len() != 27
            || f.identity != Some(p.attacker)
            || p.stuck
            || Some(p.target) != target.network_identity
        {
            return false;
        }
        let Some(o) = world
            .instances
            .iter_mut()
            .find(|o| !o.dead && o.network_identity() == Some(p.attacker))
        else {
            return false;
        };
        f.wall = true;
        f.params
            .wall_contact(o, p.target, target.position(), target.height);
        true
    }
}

#[cfg(test)]
include!("character_body_test.rs");
