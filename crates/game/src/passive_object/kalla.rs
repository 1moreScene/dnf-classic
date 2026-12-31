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
use dnf_protocol::peer::{StationaryObjectPacket, passive_network};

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
                || GetSkillLevel(&self.skills, 82) <= 0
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
        if IsMyControlObject(r) || GetSkillLevel(&r.skills, 82) <= 0 {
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
mod tests {
    use super::*;
    use crate::combat::{character_hit::receive_attack_hit, damage::DamageRules};
    use crate::jobs::player::PlayerCharacter;
    use dnf_protocol::peer::HitPacket;

    const OWNER: Identity = [0x111, 11];
    const TARGET: Identity = [0x111, 22];

    /// 使用真实鬼泣技能列，保持两端等级与场景完全相同。
    fn actor(a: &Archive, remote: bool) -> Result<PlayerCharacter> {
        let mut p = PlayerCharacter::load_job(a, 0, [300., 180., 0.], 0, 0, 60, 2)?;
        p.install_skills(a, &[[82, 1]])?;
        p.runtime.network_identity = Some(OWNER);
        p.runtime.controlling = !remote;
        p.objects
            .install_scene(OWNER, remote, Arc::from([victim()]));
        Ok(p)
    }

    /// 候选对象提供目标转身时沿 X 轴镜像所需的初始方向。
    fn victim() -> Candidate {
        Candidate {
            key: Key::Character(TARGET),
            network: Some(TARGET),
            kind: Kind::Character(0),
            team: Some(1),
            position: [400, 180, 0],
            right: true,
            level: 60,
            hp: Some(100),
            max: Some(100),
            mp: None,
            alive: true,
            confused: false,
            master: None,
            ai_target: None,
            attack: None,
            velocity: None,
        }
    }

    /// 读取 PVF 的 5、6、7 列，测试不依赖具体等级的间隔或次数。
    fn data(p: &mut PlayerCharacter) -> Vec<u8> {
        let s = &p.runtime.skills.skills[&82];
        let m = &mut p.skill_environment.modifier;
        let mut out = vec![crate::global::skill::GetLevelData(s, 5, s.level, Some(m)) as u8];
        out.extend((crate::global::skill::GetLevelData(s, 6, s.level, Some(m)) as u16).to_le_bytes());
        out.extend(crate::global::skill::GetPower(s, 7, Some(m)).to_le_bytes());
        out
    }

    /// 真实 13 回调验证地面、空中命中与 STUCK；15 复用职业分派，验证拒绝重放和错目标。
    #[test]
    fn kalla_shadow_hit_and_peer() -> Result<()> {
        let a = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &dnf_pvf::KeyMaterial::default(),
        )?;
        let rules = DamageRules::load(&a)?;
        for index in [20045, 20046] {
            let mut p = actor(&a, false)?;
            let mut replica = actor(&a, true)?;
            let mut v = PlayerCharacter::load_job(&a, 0, [400., 180., 0.], 0, 0, 60, 3)?;
            v.runtime.network_identity = Some(TARGET);
            v.runtime.hp.value = v.runtime.attributes.integer("[hp max]")?;
            let data = data(&mut p);
            let params = Parameters::parse(&data)?;
            let shadow = Arc::new(ObjectDefinition::load(&a, index)?);
            let attack = crate::global::skill::GetPower(&p.runtime.skills.skills[&82], 1, Some(&mut p.skill_environment.modifier));
            p.objects
                .create_at_level(shadow.clone(), [390., 180., 50.], true, 0, attack)?;
            let mut obj = p.objects.instances.pop().unwrap();
            obj.install_kalla_shadow(&data)?;
            assert!(obj.install_kalla_shadow(&data[..6]).is_err());
            let mut packet = HitPacket {
                attacker: obj.local_identity(),
                target: TARGET,
                contact_x_bits: 385f32.to_bits(),
                contact_remaining: [180, 40, 10, 0, 20],
                stuck: true,
                random_seed: 123,
            };
            assert!(receive_attack_hit(&packet, &mut p, &mut v, &rules, Some(&mut obj))?.received);
            assert!(!p.runtime.has_kalla_contacts());
            assert!(obj.contact_effects.is_empty());
            p.objects
                .create_at_level(shadow, [390., 180., 50.], true, 0, attack)?;
            let mut obj = p.objects.instances.pop().unwrap();
            obj.attack.as_mut().unwrap().damage = attack as f32;
            obj.install_kalla_shadow(&data)?;
            packet.attacker = obj.local_identity();
            packet.stuck = false;
            assert!(receive_attack_hit(&packet, &mut p, &mut v, &rules, Some(&mut obj))?.received);
            assert!(p.runtime.has_kalla_contacts());
            assert_eq!(obj.contact_effects.len(), 1);
            obj.move_collision(0)?;
            assert_eq!(obj.contact_effects.len(), 1);
            p.update(10, &Default::default(), None)?;
            assert!(!p.runtime.has_kalla_contacts());
            let mut msgs = vec![];
            p.objects.publish_creations(0, &mut msgs)?;
            assert_eq!(msgs.len(), 1);
            let payload = &msgs[0].body;
            let creation = StationaryObjectPacket::<7>::decode_body(payload)?;
            assert_eq!(creation.index, 20047);
            assert_eq!(creation.owner, Some(OWNER));
            assert_eq!(creation.data, params.data(TARGET));
            assert_eq!(creation.position, [390, 181, 50]);
            let mut forged = creation.clone();
            forged.data[2] ^= 1;
            assert!(!replica.receive_mastery_object(&forged.message().body, 0, 10)?);
            assert!(!replica.receive_mastery_object(payload, 1, 10)?);
            assert!(replica.receive_mastery_object(payload, 0, 10)?);
            assert!(!replica.receive_mastery_object(payload, 0, 10)?);
            let mut hits = vec![];
            let mut layers = false;
            let mut t = victim();
            t.right = false;
            t.position = [480, 200, 10];
            for actor in [&mut p, &mut replica] {
                actor
                    .objects
                    .install_scene(OWNER, !actor.runtime.controlling, Arc::from([t]));
            }
            let interval = i32::from(params.interval);
            for dt in (0..=interval * i32::from(params.count) + 2500).step_by(10) {
                for actor in [&mut p, &mut replica] {
                    let w = &mut actor.objects;
                    w.advance(10 + dt, [300, 180, 0], true)?;
                    if let Some(o) = w.instances.first() {
                        assert_eq!(o.position(), [490, 201, 60]);
                        assert_eq!(o.attack.as_ref().unwrap().damage, params.damage as f32);
                        layers |= o.attached.len() == 3;
                        assert!(o.excludes_target(OWNER));
                        if let Some(point) = o.kalla_contact_point(TARGET) {
                            assert!(actor.runtime.controlling);
                            assert_eq!(point.center(), o.position());
                            hits.push(dt);
                            let mut fire = w.instances.pop().unwrap();
                            packet.attacker = fire.local_identity();
                            packet.contact_x_bits = 490f32.to_bits();
                            packet.contact_remaining = [201, 60, 0, 0, 0];
                            let hp = v.runtime.hp.value;
                            let result = receive_attack_hit(
                                &packet,
                                actor,
                                &mut v,
                                &rules,
                                Some(&mut fire),
                            )?;
                            assert!(result.received && v.runtime.hp.value < hp);
                            assert!(!actor.runtime.has_kalla_contacts());
                            actor.objects.instances.push(fire);
                        }
                    }
                }
            }
            assert_eq!(hits.len(), usize::from(params.count));
            for (i, dt) in hits.iter().enumerate() {
                assert!((0..10).contains(&(dt - (i as i32 + 1) * interval)));
            }
            assert!(layers);
            assert!(p.objects.instances.is_empty() && replica.objects.instances.is_empty());
        }
        Ok(())
    }

    /// 第四团覆盖最早创建的冥炎；目标消失后编号复用不会恢复跟随或命中。
    #[test]
    fn kalla_fire_stack_and_detach() -> Result<()> {
        let a = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &dnf_pvf::KeyMaterial::default(),
        )?;
        let mut p = actor(&a, false)?;
        let def = Arc::new(ObjectDefinition::load(&a, 20047)?);
        let spec = data(&mut p);
        for now in [0, 10, 20, 30] {
            p.runtime.kalla_contacts.push(Contact {
                target: TARGET,
                position: [390, 181, 50],
                right: true,
                shadow: None,
            });
            p.objects
                .create_kalla_fires(&def, &mut p.runtime, &spec, now)?;
            p.objects.advance(now, [0; 3], true)?;
        }
        assert_eq!(p.objects.instances.len(), 3);
        assert_eq!(p.objects.instances[0].motion.spawn.at, 10);
        let mut q = actor(&a, false)?;
        let other = [0x111, 33];
        q.runtime.network_identity = Some(other);
        q.objects.install_scene(other, false, Arc::from([victim()]));
        q.runtime.kalla_contacts.push(Contact {
            target: TARGET,
            position: [395, 181, 50],
            right: true,
            shadow: None,
        });
        q.objects
            .create_kalla_fires(&def, &mut q.runtime, &spec, 35)?;
        let flags = ObjectWorld::room_triggers([&p.objects, &q.objects].into_iter());
        for actor in [&mut p, &mut q] {
            actor.objects.install_trigger_scene(flags.clone());
            actor.objects.advance(35, [0; 3], true)?;
        }
        assert_eq!(q.objects.instances.len(), 1);
        assert_eq!(p.objects.instances.len(), 2);
        assert_eq!(p.objects.instances[0].motion.spawn.at, 20);
        p.objects.install_scene(OWNER, false, Arc::from([]));
        p.objects.advance(40, [0; 3], true)?;
        p.objects.install_scene(OWNER, false, Arc::from([victim()]));
        for now in (50..2500).step_by(10) {
            p.objects.advance(now, [0; 3], true)?;
            for o in &p.objects.instances {
                assert!(o.excludes_target(TARGET));
            }
        }
        assert!(p.objects.instances.is_empty());
        Ok(())
    }
}
