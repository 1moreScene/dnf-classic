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
            index: 23029,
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
    /// 736B10 依次检查受击类型、+32C 和倒地动作 +39C。非控制席只记下可核验的 13。
    pub(in crate::jobs) fn record_palm_body(
        &mut self,
        target: &mut dyn HitCharacter,
    ) -> Result<()> {
        let Some(params) = self.palm_hit() else {
            return Ok(());
        };
        let Some(victim) = target.runtime().network_identity else {
            return Ok(());
        };
        let motions = &target.runtime().resources.motions;
        if motions.damage_type() != 0
            || motions.body_motion(ActionMotion::DamageDown, 0).is_none()
            || target
                .defense_against(1, &self.runtime.resources.motions.attack)?
                .kind
                != 0
        {
            return Ok(());
        }
        let flights = &mut self.mage.as_mut().unwrap().melee.bodies;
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
            && let Some(o) = self
                .objects
                .instances
                .iter_mut()
                .find(|o| !o.dead && o.network_identity() == Some(id))
        {
            o.destroy()?;
        }
        Ok(())
    }

    /// 736B01 由受击角色控制席在 13 确认后分配 UID、发送一次 15，原攻击者不变。
    pub fn publish_palm_body(
        &mut self,
        target: &mut Self,
        network: u16,
        now: i32,
        out: &mut Vec<PeerMessage>,
    ) -> Result<()> {
        let (Some(actor), Some(victim)) = (
            self.runtime.network_identity,
            target.runtime.network_identity,
        ) else {
            return Ok(());
        };
        let Some(f) = self
            .mage
            .as_mut()
            .and_then(|m| m.melee.bodies.get_mut(&victim))
        else {
            return Ok(());
        };
        if f.identity.is_some() || !IsMyControlObject(&target.runtime) {
            return Ok(());
        }
        let id = [network, target.objects.allocate_id()?];
        f.install(&mut self.objects, actor, id, &target.runtime, now)?;
        out.push(f.params.message(
            actor,
            id,
            GetObjectId(victim) as i32,
            target.runtime.position(),
        ));
        Ok(())
    }

    /// 944CEE 先按真实发送席定位被击飞者，再核对已有命中、直接归属与两种合法的附加区。
    pub fn receive_palm_body(
        &mut self,
        target: &Self,
        network: u16,
        body: &[u8],
        now: i32,
    ) -> Result<bool> {
        let (Some(actor), Some(victim)) = (
            self.runtime.network_identity,
            target.runtime.network_identity,
        ) else {
            return Ok(false);
        };
        let Some(f) = self
            .mage
            .as_mut()
            .and_then(|m| m.melee.bodies.get_mut(&victim))
        else {
            return Ok(false);
        };
        if f.identity.is_some() || IsMyControlObject(&target.runtime) {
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
            || self
                .objects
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
        f.install(&mut self.objects, actor, id, &target.runtime, now)?;
        Ok(true)
    }

    /// 6B62F0 复制实际角色的受击框。受击端在 X 轴受阻时触发墙击，其他席只回放接触。
    pub fn sync_palm_body(
        &mut self,
        target: &mut Self,
    ) -> Result<Option<([u16; 2], CollisionBox)>> {
        let Some(victim) = target.runtime.network_identity else {
            return Ok(None);
        };
        let Some(m) = self.mage.as_mut() else {
            return Ok(None);
        };
        let Some(f) = m.melee.bodies.get_mut(&victim) else {
            return Ok(None);
        };
        let Some(id) = f.identity else {
            return Ok(None);
        };
        let Some(o) = self
            .objects
            .instances
            .iter_mut()
            .find(|o| !o.dead && o.network_identity() == Some(id))
        else {
            m.melee.bodies.remove(&victim);
            return Ok(None);
        };
        let t = &mut target.runtime;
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
            m.melee.bodies.remove(&victim);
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
    pub fn receive_palm_wall(&mut self, p: &HitPacket, target: &Self) -> bool {
        let Some(f) = self
            .mage
            .as_mut()
            .and_then(|m| m.melee.bodies.get_mut(&p.target))
        else {
            return false;
        };
        if f.wall
            || f.params.data.len() != 27
            || f.identity != Some(p.attacker)
            || p.stuck
            || Some(p.target) != target.runtime.network_identity
        {
            return false;
        }
        let Some(o) = self
            .objects
            .instances
            .iter_mut()
            .find(|o| !o.dead && o.network_identity() == Some(p.attacker))
        else {
            return false;
        };
        f.wall = true;
        f.params.wall_contact(
            o,
            p.target,
            target.runtime.position(),
            target.runtime.height,
        );
        true
    }
}

/// 受击席注册，施放席核验归属，落地后双方回收。未满蓄不会因碰墙而改变攻击或请求反弹。
#[test]
fn mage_melee_palm_character_peer() -> Result<()> {
    use crate::character::StateRequest;
    use dnf_protocol::peer::passive_network;
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let hand = CharacterState::for_job(MageState::HandStrike);
    let actor = [0x111, 11];
    let victim = [0x111, 22];
    let req = |state, arguments| StateRequest {
        state,
        arguments,
        priority: 1,
        sent: true,
    };
    for held in [100, 500] {
        let setup = |controls: bool| -> Result<(PlayerCharacter, PlayerCharacter)> {
            let mut p = PlayerCharacter::load_job(&a, 3, [300., 230., 0.], 4, 0, 60, 0)?;
            let mut t = PlayerCharacter::load_job(&a, 0, [360., 230., 0.], 1, 0, 60, 0)?;
            p.runtime.network_identity = Some(actor);
            p.runtime.controlling = !controls;
            p.objects.remote = controls;
            t.runtime.network_identity = Some(victim);
            t.runtime.controlling = controls;
            p.install_skills(&a, &[[14, 1]])?;
            p.receive_state(&req(hand, vec![0, 14]))?;
            p.receive_state(&req(hand, vec![1, held]))?;
            p.record_palm_body(&mut t)?;
            Ok((p, t))
        };
        let (mut p, mut t) = setup(true)?;
        let (mut q, mut u) = setup(false)?;
        let mut out = Vec::new();
        let net = passive_network(1);
        p.publish_palm_body(&mut t, net, 10, &mut out)?;
        p.publish_palm_body(&mut t, net, 10, &mut out)?;
        assert_eq!(out.len(), 1);
        assert!(!q.receive_palm_body(&u, passive_network(0), &out[0].body, 10)?);
        assert!(q.receive_palm_body(&u, net, &out[0].body, 10)?);
        assert!(!q.receive_palm_body(&u, net, &out[0].body, 10)?);
        for (owner, target) in [(&mut p, &mut t), (&mut q, &mut u)] {
            target.receive_state(&req(CharacterState::Damage, vec![1, 0, 1, 400, 200]))?;
            owner.sync_palm_body(target)?;
            let o = owner.objects.instances.last().unwrap();
            assert!(
                o.history
                    .objects
                    .contains(&HitHistory::party_target(victim))
            );
            assert_eq!(o.network_identity().unwrap()[0], net);
            target.runtime.horizontal_motion = AxisMotionState::Blocked;
            let wall = owner.sync_palm_body(target)?;
            assert_eq!(wall.is_some(), held == 500 && target.runtime.controlling);
            assert!(owner.sync_palm_body(target)?.is_none());
            if wall.is_some() {
                assert_eq!(
                    target.runtime.pending_request().unwrap().arguments[3..],
                    [200, 500]
                );
                assert_eq!(
                    owner
                        .objects
                        .instances
                        .last()
                        .unwrap()
                        .attack
                        .as_ref()
                        .unwrap()
                        .damage_bonus,
                    -10
                );
            }
            target.receive_state(&req(CharacterState::Standing, vec![]))?;
            owner.sync_palm_body(target)?;
            assert!(owner.objects.instances.iter().all(|o| o.dead));
        }
    }
    Ok(())
}
