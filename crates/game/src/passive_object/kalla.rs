//! CNKallaShadow 的命中通知与 CNKallaFire 的附身、直击和动画。
use crate::global::animation::{GetAnimationFrameIndex, IsEnd, ProcAnimation, Rewind};
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::GetSkillLevel;
use super::*;
use crate::character::{
    action_entry::ActionMotion, movement::MovementDirection, runtime::CharacterRuntime,
};
use crate::collision::CollisionBox;
use crate::jobs::swordman::state::SwordmanState;
use dnf_protocol::peer::{SetStatePacket, StationaryObjectPacket, passive_network};

/// 78A8A8 按角色的地面、空中阶段依次选择同版 PTL 与模板。
pub(crate) const KALLA_GROUND: u16 = 20045;
pub(crate) const KALLA_AIR: u16 = 20046;
pub(crate) const SHADOWS: [u16; 2] = [KALLA_GROUND, KALLA_AIR];

/// 78F7EA 同一施放者的影子只有在对应的退出参数前发布。其他跳跃状态仍先发 05h。
pub(super) fn before_exit(index: u16, state: &SetStatePacket) -> bool {
    use crate::character::state::{CharacterState, JumpMode, JumpPhase};
    match (index, CharacterState::from_native(state.state.into()), state.arguments.as_slice()) {
        (KALLA_GROUND, CharacterState::Standing, []) => true,
        (KALLA_AIR, CharacterState::Jump, [phase, mode, 0]) => {
            matches!(JumpPhase::from_native(*phase), JumpPhase::Airborne | JumpPhase::Landing)
                && JumpMode::from_native(*mode) == JumpMode::Normal
        }
        _ => false,
    }
}

#[derive(Clone, Copy)]
pub(super) struct Parameters {
    count: u8,
    interval: u16,
    damage: i32,
}

impl Parameters {
    /// 646AF0 的一次、两次和四次字节读取分别是次数、间隔与每次攻击力。
    fn parse(data: &[u8]) -> Result<Self> {
        let &[count, a, b, c, d, e, f] = data else {
            anyhow::bail!("invalid Kalla shadow parameters")
        };
        let interval = u16::from_le_bytes([a, b]);
        ensure!(count > 0 && interval > 0, "invalid Kalla fire timer");
        Ok(Self {
            count,
            interval,
            damage: i32::from_le_bytes([c, d, e, f]),
        })
    }

    /// 6471A3、785D60 将攻击力单独交给构造函数，七字节附加数据从受击者的双标识开始。
    fn data(self, [net, uid]: Identity) -> [u8; 7] {
        let [a, b] = net.to_le_bytes();
        let [c, d] = uid.to_le_bytes();
        let [e, f] = self.interval.to_le_bytes();
        [a, b, c, d, self.count, e, f]
    }
}

pub(super) enum State {
    Shadow(Parameters),
    Fire {
        target: Option<Identity>,
        offset: [i32; 3],
        remaining: u8,
        due: bool,
    },
}

/// 角色命中回调暂存创建所需的接触框和方向，物件表遍历结束后由同一角色安装。
pub(crate) struct Contact {
    target: Identity,
    position: [i32; 3],
    right: bool,
    shadow: Option<Parameters>,
}

impl CharacterRuntime {
    /// 647160 和 785D60 只响应投射物或最后一斩的有效命中，附身的后续命中不递归触发。
    pub(crate) fn kalla_contact(
        &mut self,
        object: Option<&PassiveObject>,
        target: Identity,
        bounds: CollisionBox,
        position: [i32; 3],
    ) {
        if !IsMyControlObject(self) {
            return;
        }
        let (right, shadow) = if let Some(o) = object {
            let Some(State::Shadow(params)) = o.kalla.as_deref() else {
                return;
            };
            (o.motion.right, Some(*params))
        } else {
            if GetState(&self.action).job::<SwordmanState>() != Some(SwordmanState::Kalla)
                || GetSkillLevel(&self.skills, crate::jobs::constants::swordman::KALLA) <= 0
                || !self
                    .resources
                    .current_motion()
                    .is_some_and(|(m, _)| m.action == ActionMotion::Extra && m.index == 73)
            {
                return;
            }
            (
                GetDirection(&self.resources) == MovementDirection::Right,
                None,
            )
        };
        let [x, _, z] = bounds.center();
        self.kalla_contacts.push(Contact {
            target,
            position: [x, position[1] + 1, z],
            right,
            shadow,
        });
    }

    /// 只在存在创建请求时读取技能列及装备修正。
    pub(crate) fn has_kalla_contacts(&self) -> bool {
        !self.kalla_contacts.is_empty()
    }
}

/// 51CC50 查找活动对象，不能误绑同编号的场地或其他被动物件。
fn active(scene: &[Candidate], target: Identity) -> Option<Candidate> {
    scene
        .iter()
        .copied()
        .find(|o| o.network == Some(target) && !matches!(o.kind, Kind::Passive(_)))
}

impl ObjectWorld {
    /// 4FA3A0 使用施放角色而非投射物作为归属。发射时保存的攻击力不会因中途换装改变。
    pub(crate) fn create_kalla_fires(
        &mut self,
        def: &Arc<ObjectDefinition>,
        r: &mut CharacterRuntime,
        data: &[u8],
        now: i32,
    ) -> Result<()> {
        for hit in r.kalla_contacts.drain(..) {
            let Some(t) = active(&self.scene, hit.target) else {
                continue;
            };
            let params = match hit.shadow {
                Some(p) => p,
                None => Parameters::parse(data)?,
            };
            let p = StationaryObjectPacket {
                owner: r.network_identity,
                identity: [0; 2],
                index: def.index.try_into()?,
                parameter: params.damage,
                direction: hit.right.into(),
                position: hit.position.map(|v| v as i16),
                data: params.data(hit.target),
            };
            self.install_kalla_fire(def, p, t, now, false)?;
        }
        Ok(())
    }

    /// 944CEE 重新核对控制席、技能 82 的三个字段和绑定对象。接收端不发送另一次创建。
    pub(crate) fn receive_kalla_fire(
        &mut self,
        def: Option<&Arc<ObjectDefinition>>,
        r: &CharacterRuntime,
        body: &[u8],
        seat: u8,
        now: i32,
        data: &[u8],
    ) -> Result<bool> {
        let (Some(def), Some(owner)) = (def, r.network_identity) else {
            return Ok(false);
        };
        if IsMyControlObject(r) || GetSkillLevel(&r.skills, crate::jobs::constants::swordman::KALLA) <= 0 {
            return Ok(false);
        }
        let p = StationaryObjectPacket::<7>::decode_body(body)?;
        let [a, b, c, d, ..] = p.data;
        let target = [u16::from_le_bytes([a, b]), u16::from_le_bytes([c, d])];
        let params = Parameters::parse(data)?;
        if p.index != 20047
            || p.owner != Some(owner)
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || !p.direction.horizontal()
            || self
                .instances
                .iter()
                .any(|o| o.local_identity() == p.identity)
            || p.parameter != params.damage
            || p.data != params.data(target)
            || target == owner
        {
            return Ok(false);
        }
        let Some(t) = active(&self.scene, target) else {
            return Ok(false);
        };
        self.install_kalla_fire(def, p, t, now, true)?;
        Ok(true)
    }

    /// 646810 保存相对朝向的横向偏移和绝对纵深、高度差。646CD4 首次选出最老的一团。
    fn install_kalla_fire(
        &mut self,
        def: &Arc<ObjectDefinition>,
        p: StationaryObjectPacket<7>,
        t: Candidate,
        now: i32,
        remote: bool,
    ) -> Result<()> {
        let position = p.position.map(i32::from);
        let right = p.direction.initial_right();
        if remote {
            self.create_stationary(
                def.clone(),
                position,
                right,
                p.parameter,
                now,
                (p.identity[0], Some(p.identity[1])),
            )?;
        } else {
            self.create_at_level(
                def.clone(),
                position.map(|v| v as f32),
                right,
                now,
                p.parameter,
            )?;
        }
        let o = self.instances.last_mut().unwrap();
        let mut offset: [i32; 3] = std::array::from_fn(|i| position[i] - t.position[i]);
        if !t.right {
            offset[0] = -offset[0];
        }
        o.kalla = Some(Box::new(State::Fire {
            target: t.network,
            offset,
            remaining: p.data[4],
            due: false,
        }));
        o.additional
            .start_interval(u16::from_le_bytes([p.data[5], p.data[6]]).into());
        if !remote && p.owner.is_some() {
            o.stationary_creation = Some(Box::new(StationaryCreation::KallaFire(p)));
        }
        Ok(())
    }
}

impl PassiveObject {
    /// 78A913 发射的参数只从对应地面或空中影子读取。
    pub(crate) fn install_kalla_shadow(&mut self, data: &[u8]) -> Result<()> {
        ensure!(
            matches!(self.definition.class, factory::Class::KallaShadow(_)),
            "not a Kalla shadow"
        );
        self.kalla = Some(Box::new(State::Shadow(Parameters::parse(data)?)));
        Ok(())
    }

    /// 6470B0..6470F4 取投射物自身的坐标；落地和受阻检查 +894 避免重复生成。
    pub(super) fn kalla_explosion(&mut self, now: i32) -> Result<()> {
        if self.class_emitted {
            return Ok(());
        }
        let factory::Class::KallaShadow(clips) = &self.definition.class else {
            anyhow::bail!("not a Kalla shadow")
        };
        let i = crate::random::next_time_random(None, &mut self.random, &mut || now as u32)
            as usize
            & 1;
        self.contact_effects
            .push(clips[i].CreatePooledObject(now, self.position(), self.motion.right)?);
        self.class_emitted = true;
        Ok(())
    }

    /// 646A00 移除目标后不允许用相同编号重绑，也不接受发往其他对象的 13。
    pub(super) fn kalla_excludes(&self, id: Identity) -> bool {
        matches!(self.kalla.as_deref(), Some(State::Fire {target,..}) if *target!=Some(id))
    }

    /// 646DF5 和 4FAF50 只对指定目标传入零尺寸命中框。远端等待 13，不能重复抽取 STUCK。
    pub fn kalla_contact_point(&self, id: Identity) -> Option<CollisionBox> {
        if self.dead
            || !self.attack_enabled
            || self.remote
            || !matches!(self.kalla.as_deref(),Some(State::Fire{target:Some(target),due:true,..}) if *target==id)
        {
            return None;
        }
        let [x, y, z] = self.position();
        Some(crate::global::attack::GetBoundRect(x, y, z))
    }

    /// 646960 跟随目标，646DB3 按间隔开放一次直击。主层及后两层分别重启，不复用上次的时钟。
    pub(super) fn advance_kalla(&mut self, now: i32) -> Result<()> {
        let Some(State::Fire {
            target,
            remaining,
            offset,
            due,
        }) = self.kalla.as_deref_mut()
        else {
            return Ok(());
        };
        let factory::Class::KallaFire(clips) = &self.definition.class else {
            return Ok(());
        };
        // 646D74 时钟相同时后扫描的对象先淘汰。跨所有者复用同一轮场景快照。
        let list = &self.state.flags.room.kalla;
        if list.len() > 3 {
            let me = Key::Passive(self.owner, self.id);
            if let Some(i) = list.iter().position(|&(key, _)| key == me) {
                let age = now.wrapping_sub(self.motion.spawn.at);
                let newer = list
                    .iter()
                    .enumerate()
                    .filter(|(j, (_, at))| {
                        let other = now.wrapping_sub(*at);
                        other < age || other == age && *j < i
                    })
                    .take(3)
                    .count();
                if newer == 3 {
                    return self.destroy();
                }
            }
        }
        *due = false;
        if let Some(t) = target.and_then(|id| active(&self.scene, id)) {
            let [x, y, z] = t.position;
            let [dx, dy, dz] = *offset;
            self.motion.position =
                [if t.right { x + dx } else { x - dx }, y + dy, z + dz].map(|n| n as f32);
            if *remaining > 0 && self.additional.reset_due(now) {
                *remaining -= 1;
                self.history.reset_for_attack();
                *due = true;
            }
        } else {
            *target = None;
        }
        let looping = target.is_some() && *remaining > 0;
        let body = self.animation.as_mut().context("missing Kalla fire ANI")?;
        if !self.class_emitted && GetAnimationFrameIndex(body).is_some_and(|n| n >= 5) {
            self.class_emitted = true;
            for clip in &clips[1..] {
                self.attached.push(clip.start(now, 0.)?);
            }
        }
        if IsEnd(body) {
            if !looping && !*due {
                return self.destroy();
            }
            if looping {
                Rewind(body, now)?;
                ProcAnimation(body, now)?;
                AttachedAnimation::removeLayerAnimation(&mut self.attached, 1);
                self.attached.push(clips[0].start(now, 0.)?);
                self.attached.sort_by_key(|a| a.layer);
            }
        }
        if self.class_emitted && looping && AttachedAnimation::getLayerAnimation(&self.attached, 2).is_none() {
            AttachedAnimation::removeLayerAnimation(&mut self.attached, 3);
            for clip in &clips[1..] {
                self.attached.push(clip.start(now, 0.)?);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "kalla_test.rs"]
mod tests;
