//! CNBodyHit 追加区与抛出者、被抛对象分开的归属。身体和撞墙共用同一状态 4 的实例。
use crate::global::attack::AddHitObject;
use crate::global::object::IsMyControlObject;
use super::*;
use crate::{
    action::Key,
    animation::AnimationFrame,
    character::state::DamagePhase,
    passive_object::{ObjectDefinition, ObjectSpawn, PassiveObject, ResourceCheck},
};
use dnf_protocol::peer::{StationaryObjectPacket, passive_network};
/// 844096 被抛角色本人发布的碰撞物。格斗家 48028 的所有者和附加区不同。
pub const THROWN_BODY: u16 = 30250;

impl crate::passive_object::ObjectWorld {
    /// 取本帧已经推进的承载者动作。来源相同的其他 CNBodyHit 在各自的绑定处更新。
    pub(crate) fn follow_owner_body(&mut self, owner: &crate::character::runtime::CharacterRuntime) -> Result<()> {
        for o in self.instances.iter_mut().filter(|o| !o.dead
            && o.definition.index == u32::from(THROWN_BODY) && o.body_target.is_some())
        {
            o.follow_thrown_body(owner)?;
        }
        Ok(())
    }
}

impl PassiveObject {
    /// 6B6337、6B6462 以被投掷者的受击框替换本体攻击框，恢复阶段移除碰撞物。
    pub(crate) fn follow_thrown_body(&mut self, t: &crate::character::runtime::CharacterRuntime) -> Result<()> {
        use crate::global::object::{GetDirection, GetState};
        use crate::character::state::CharacterState;
        if GetState(&t.action) != CharacterState::Damage
            || t.hp.dead
            || crate::global::state::GetDownState(&t.action) == crate::character::state::DamagePhase::Recovery
        {
            self.destroy()?;
        } else {
            self.copy_body_boxes(
                t.position(),
                GetDirection(&t.resources) == crate::character::movement::MovementDirection::Right,
                t.resources.motions.current_frame(),
            );
        }
        Ok(())
    }
}

mod palm;
mod smasher;
mod anti_gravity;
pub(super) use palm::PalmFlight;

pub(super) struct Parameters {
    definition: Arc<ObjectDefinition>,
    data: [u8; 23],
    wall: Vec<(String, Arc<AnimationClip>)>,
}

impl Parameters {
    /// 86E530..86E6DF 逐字段写入，墙、地伤害、附加值和末位标记均置零。
    pub(super) fn load(
        pvf: &Archive,
        index: u16,
        damage: i32,
        lift: i32,
        push: i32,
    ) -> Result<Self> {
        let mut data = [0; 23];
        data[..4].copy_from_slice(&damage.to_le_bytes());
        for (out, value) in data[4..10].chunks_exact_mut(2).zip([lift, push, -1]) {
            out.copy_from_slice(&(value as i16).to_le_bytes());
        }
        let mut wall = Vec::new();
        let mut resources = ResourceCheck::default();
        for i in 0..3 {
            let path = format!("character/fighter/effect/animation/throwenemy/wall{i}.ani");
            let clip = resources
                .animation(pvf, &path)?
                .context("missing BodyHit wall animation")?;
            wall.push((path, clip));
        }
        Ok(Self {
            definition: Arc::new(ObjectDefinition::load(pvf, index.into())?),
            data,
            wall,
        })
    }
    /// 6B6755..6B67D5 以 449870 反转朝向，先传 +884 的横向值，再传 +880 的纵向值。
    fn rebound(&self, right: bool) -> Vec<i32> {
        let word = |i: usize| i16::from_le_bytes([self.data[i], self.data[i + 1]]) as i32;
        vec![i32::from(!right), 0, 1, word(6), word(4)]
    }
}

#[derive(Default)]
pub(super) struct Tracker {
    source: Option<Source>,
    flight: Option<Flight>,
}
#[derive(Clone, Copy)]
struct Source {
    actor: [u16; 2],
    attacker: [u16; 2],
}
struct Flight {
    source: Source,
    origin: [i32; 3],
    right: bool,
    identity: Option<[u16; 2]>,
    wall: Option<[i32; 3]>,
    emitted: bool,
}

impl PassiveObject {
    /// 6B5C9C 和 6B5FF6 依据被抛对象自重修正攻击力。自身免于本次身体接触。
    pub(crate) fn install_body_hit(
        &mut self,
        target: u32,
        key: u32,
        damage: u32,
        weight: i32,
    ) -> Result<()> {
        self.body_target = Some(target);
        AddHitObject(&mut self.history, key);
        let factor = 1. + (weight - 100000).max(0) as f32 * 5. * 0.000001;
        self.attack.as_mut().context("missing BodyHit ATK")?.damage = damage as f32 * factor;
        Ok(())
    }
    /// 6B636D..6B6470 的当前主体提供位置、方向和动态受击框。身体 ANI 不带攻击框。
    pub(crate) fn copy_body_boxes(
        &mut self,
        position: [i32; 3],
        right: bool,
        frame: Option<&AnimationFrame>,
    ) {
        self.motion.position = position.map(|v| v as f32);
        self.motion.right = right;
        if let Some(f) = frame {
            self.body_boxes.clone_from(&f.damage_boxes);
        } else {
            self.body_boxes.clear();
        }
    }
}

impl Monster {
    /// 86D8B0 在基类结算前登记真实攻击者，15h 归该对象所属席，参数仍指向被击飞者。
    pub(super) fn remember_body_source(&mut self, actor: Option<[u16; 2]>, attacker: [u16; 2]) {
        if matches!(self.state, State::Attack(_)) && self.body_parameters().is_some() {
            self.cold.as_mut().unwrap().body.source = actor.map(|actor| Source { actor, attacker });
        }
    }
    /// 6B5A7C 用参数高位、低位依次查找目标。状态回放和控制席从同一次受击提取绑定。
    pub(super) fn enter_body_fall(&mut self, args: &[i32]) {
        self.observe_palm_rebound(args);
        let Some(p) = self.body_parameters() else {
            return;
        };
        let origin = self.position();
        if self.toy_fall().as_deref() == Some(args) {
            let body = &mut self.cold.as_mut().unwrap().body;
            body.flight = body.source.take().map(|source| Flight {
                source,
                origin,
                right: self.right,
                identity: None,
                wall: None,
                emitted: false,
            });
        } else if let Some(f) = self.body_flight()
            && f.wall.is_none()
            && args == p.rebound(f.right)
        {
            self.cold
                .as_mut()
                .unwrap()
                .body
                .flight
                .as_mut()
                .unwrap()
                .wall = Some(origin);
        }
    }
    /// 6B65B9 的物理状态 4 是横轴受阻。初高 -1 使用第一次跟随时的高度，低于初高且下降时不反弹。
    pub(super) fn body_rebound(&mut self, vertical: f32) -> Option<Vec<i32>> {
        if let Some((origin,[x,z]))=self.throw_rebound.take() {
            self.throw_wall=true;
            return (self.position()[2]>=origin || vertical>=0.).then(||vec![i32::from(!self.right),0,1,x,z]);
        }
        if self.palm_flight.is_some() {return self.palm_rebound(vertical);}
        let f = self.body_flight()?;
        if f.wall.is_some() || (self.position()[2] < f.origin[2] && vertical < 0.) {
            return None;
        }
        Some(self.body_parameters()?.rebound(f.right))
    }
    /// 6B633F..6B6359 在离开状态 4 或进入恢复段后停止身体碰撞。
    fn body_flight(&self) -> Option<&Flight> {
        if self.state != State::Damage
            || self.reaction.phase == DamagePhase::Recovery
            || self.acknowledged
        {
            return None;
        }
        self.cold.as_ref()?.body.flight.as_ref()
    }
    /// 原始参数完整编码目标，不能把房间怪物的行号用作网络域。
    fn body_parameter(&self) -> i32 {
        super::thrown::packed(self.identity())
    }
    /// 4FA3A0 和 944CEE 共用登记，保留源物件、控制席以及受体三种互不替代的身份。
    fn create_body_hit(
        &mut self,
        player: &mut PlayerCharacter,
        net: u16,
        uid: Option<u16>,
        now: i32,
    ) -> Result<StationaryObjectPacket<23>> {
        let p = self
            .body_parameters()
            .context("missing BodyHit declaration")?;
        let f = self.body_flight().context("inactive BodyHit")?;
        let parameter = self.body_parameter();
        let master = player
            .objects
            .instances
            .iter()
            .find(|o| o.local_identity() == f.source.attacker)
            .map_or(Key::Character(f.source.actor), |o| o.candidate().key);
        let id = player.objects.stationary_with_binding(
            ObjectSpawn {
                definition: p.definition.clone(),
                level: parameter,
                master: Some(master),
            },
            f.origin,
            f.right,
            now,
            Some((net, uid)),
        )?;
        let o = player
            .objects
            .instances
            .last_mut()
            .context("missing BodyHit")?;
        o.install_body_hit(
            parameter as u32,
            self.hit_key(),
            u32::from_le_bytes(p.data[..4].try_into()?),
            self.data.weight,
        )?;
        o.copy_body_boxes(self.position(), self.right, self.animation.current_frame());
        let packet = StationaryObjectPacket {
            owner: Some(f.source.attacker),
            index: p.definition.index.try_into()?,
            identity: [net, uid.unwrap_or(id as u16)],
            parameter,
            position: f.origin.map(|v| v as i16),
            direction: f.right.into(),
            data: p.data,
        };
        self.cold
            .as_mut()
            .unwrap()
            .body
            .flight
            .as_mut()
            .unwrap()
            .identity = Some(packet.identity);
        Ok(packet)
    }
}

impl Battle {
    /// 6B62F0 同步物件与怪物。撞墙后 +8BC 锁定，墙光效三层各用原朝向和身高缩放。
    pub fn sync_body_hits(
        &mut self,
        player: &mut PlayerCharacter,
        online: bool,
        now: i32,
    ) -> Result<()> {
        let Some(actor) = player.runtime.network_identity else {
            return Ok(());
        };
        self.follow_smasher_body(player)?;
        self.display_desperado_character(player,now)?;
        if player.runtime.regeneration_scene.pvp_elapsed_ms.is_none() && player.has_gravity_hits() {
            self.sync_gravity_hits(player,&[],now)?;
        }
        if player.palm_loaded() {
            self.sync_palm_hits(player,actor,online,now)?;
        }
        if IsMyControlObject(&player.runtime) {
            for m in &mut self.monsters {
                if m.body_flight()
                    .is_some_and(|f| f.source.actor == actor && f.identity.is_none())
                {
                    let seat = self
                        .roster
                        .members
                        .iter()
                        .position(|a| *a == Some(actor[1]))
                        .context("missing BodyHit seat")?;
                    let p = m.create_body_hit(player, passive_network(seat as u8), None, now)?;
                    if online {
                        self.summons.created.push(p.message());
                        player.objects.published.insert(p.identity);
                    }
                }
            }
        }
        for o in player
            .objects
            .instances
            .iter_mut()
            .filter(|o| o.definition.index == 48028 && !o.dead)
        {
            // 6B62F0 被抛出的角色由 sync_target_with 同步，怪物只在持有同一组合身份时接管。
            if o.thrown_by_skill() {
                let Some(key)=o.body_target else{continue;};
                if let Some(m)=self.monsters.iter_mut().find(|m|m.body_parameter() as u32==key) {
                    if m.hp<=0 || m.acknowledged || m.reaction.phase==DamagePhase::Recovery && m.state==State::Damage {
                        m.throw_rebound=None;
                        m.throw_wall=false;
                        o.destroy()?;
                    }else if m.state==State::Damage {
                        o.copy_body_boxes(m.position(),m.right,m.animation.current_frame());
                        let wall=std::mem::take(&mut m.throw_wall);
                        o.follow_throw(m.identity(),m.hit_key(),m.position(),m.right,m.hit_height(),m.data.weight,wall,now,&mut player.objects.effects)?;
                        m.throw_rebound=o.throw_rebound();
                    }else if m.held.is_none() && !o.body_boxes.is_empty() {
                        m.throw_rebound=None;
                        o.destroy()?;
                    }
                }
                continue;
            }
            let Some(m) = self.monsters.iter_mut().find(|m| {
                m.body_flight().is_some_and(|f| {
                    f.identity == o.network_identity()
                        && f.source.actor == actor
                        && f.identity.is_some()
                })
            }) else {
                o.destroy()?;
                continue;
            };
            let f = m.body_flight().unwrap();
            if let Some(mut point) = f.wall {
                if !f.emitted {
                    let height = m.hit_height();
                    point[2] += height / 2;
                    for (path, clip) in &m.body_parameters().unwrap().wall {
                        let a = player.particles.animation(path, clip, point, now)?;
                        a.scale = height as f32 * 0.00625;
                        a.motion.right = f.right;
                    }
                    m.cold
                        .as_mut()
                        .unwrap()
                        .body
                        .flight
                        .as_mut()
                        .unwrap()
                        .emitted = true;
                }
            } else {
                o.copy_body_boxes(m.position(), m.right, m.animation.current_frame());
            }
        }
        Ok(())
    }

    /// 15h 只接受已确认的攻击者对被击飞对象的一次创建，数据由 MOB 重新编码后核对。
    pub fn receive_body_hit(
        &mut self,
        player: &mut PlayerCharacter,
        seat: u8,
        p: &StationaryObjectPacket<23>,
        map: &CNRDMap,
        now: i32,
    ) -> Result<bool> {
        let Some(actor @ [0x111, id]) = player.runtime.network_identity else {
            return Ok(false);
        };
        let [x, y, z] = p.position.map(i32::from);
        if id == self.local_actor()
            || self.roster.members.get(usize::from(seat)) != Some(&Some(id))
            || p.identity[0] != passive_network(seat)
            || self.has_object(p.identity)
            || player
                .objects
                .instances
                .iter()
                .any(|o| o.network_identity() == Some(p.identity))
            || !(0..map.columns() as i32 * 16).contains(&x)
            || !(0..map.rows() as i32 * 12).contains(&y)
            || z < 0
        {
            return Ok(false);
        }
        let Some(m) = self
            .monsters
            .iter_mut()
            .find(|m| m.body_parameter() == p.parameter)
        else {
            return Ok(false);
        };
        let Some(f) = m.body_flight() else {
            return Ok(false);
        };
        let params = m.body_parameters().unwrap();
        if f.identity.is_some()
            || f.source.actor != actor
            || Some(f.source.attacker) != p.owner
            || params.definition.index != u32::from(p.index)
            || params.data != p.data
            || p.direction != f.right.into()
        {
            return Ok(false);
        }
        m.create_body_hit(player, p.identity[0], Some(p.identity[1]), now)?;
        Ok(true)
    }
}
