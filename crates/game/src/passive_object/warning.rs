//! 4FAA40 的 CNMagicTargetWarning 持有完成后所需的定义、参数和运动，期间不产生子物件的命中。
use crate::global::animation::{IsEnd, ProcAnimation, SetAnimationCurrentTimeByFrame};
use crate::global::object::GetZPos;
use super::*;
use crate::character::equipment_effects::attack::{AttackInstances, AttackWarning};
use dnf_protocol::peer::{PassiveObjectPacket, StationaryObjectPacket, WarningChild, WarningData};

/// 618CC4、61942B、618F6B、6191B7 对应工厂类，索引由原分派表决定。
pub const MAGIC_TARGET_WARNING: u32 = 0xbb8c;

pub(crate) struct Warning {
    additional:Vec<u8>,
    rasa: Option<Box<epidemic_rasa::Parameters>>,
    tracking: Option<[i32; 7]>,
    definition: Arc<ObjectDefinition>,
    position: [i32; 3],
    right: bool,
    particle: Option<Arc<ParticleDocument>>,
    level: i32,
    master: Option<Key>,
    network: Option<(Identity, u16)>,
}

/// 预警标记使用自己的二维坐标、朝向、动作及速度，独立于随后生成的子对象。
pub(crate) struct WarningMarker {
    target: [i32; 2],
    right: bool,
    mode: i32,
    speed: Option<i16>,
}

pub(super) enum Falling {
    ShootingStar(Arc<ObjectDefinition>),
    SnowFall,
    Explosion,
}

/// 44EF4F 和 46DCF6 取得公用的流星轨迹，收发两端都验证同一模板。
fn shooting_star(pvf: &Archive) -> Result<Arc<ParticleDocument>> {
    let doc = crate::global::particle::GetParticleInfo(pvf, "passiveobject/common/particle/shootingstarpath.ptl")?;
    ensure!(doc.diagnostics.is_empty(), "invalid ShootingStarPath");
    Ok(Arc::new(doc))
}

/// 6CBDD9 先处理继承方向，再把横坐标和运动翻转写入 PTL。
fn warning_packet<const N: usize>(
    marker: &PassiveObject,
    owner: Identity,
    identity: Identity,
    mode: i32,
    data: [u8; N],
) -> PeerMessage {
    StationaryObjectPacket {
        owner: Some(owner),
        identity,
        index: MAGIC_TARGET_WARNING as u16,
        parameter: mode,
        direction: marker.motion.right.into(),
        position: marker.position().map(|v| v as i16),
        data,
    }
    .message()
}

impl ObjectWorld {
    /// 833990 到 4FAA40 的落雷参数。内层方向四继承标记，网络包保留单位比例。
    pub(crate) fn monster_warning(
        &mut self,
        pvf: &Archive,
        owner: Identity,
        p: &StationaryObjectPacket<24>,
        remote: bool,
        now: i32,
    ) -> Result<()> {
        self.monster_warning_with_data(pvf, owner, p, Vec::new(), remote, now)
    }

    /// 4FAA40、6CBE89 预警标记朝向与内层对象朝向分开保存，附加区延迟至真正创建时消费。
    pub(crate) fn monster_warning_with_data(
        &mut self,
        pvf: &Archive,
        owner: Identity,
        p: &StationaryObjectPacket<24>,
        additional: Vec<u8>,
        remote: bool,
        now: i32,
    ) -> Result<()> {
        let data = WarningData::header(&p.data)?;
        let right = p.direction.initial_right();
        let [x, y, z] = data.position.map(i32::from);
        crate::global::projectile::CreatePassiveObjectAfterWarning(
            self,
            pvf,
            Warning { additional, rasa: None,
                tracking: None,
                definition: Arc::new(ObjectDefinition::load(pvf, data.index.into())?),
                position: [x, y, z],
                right: match data.direction { 0 => false, 1 => true, _ => right },
                particle: None,
                level: data.level,
                master: Some(Key::Monster(owner)),
                network: Some((owner, p.identity[0])),
            },
            WarningMarker {
                target: [x, y],
                right,
                mode: p.parameter,
                speed: Some(data.speed),
            },
            now,
        )?;
        let marker = self
            .instances
            .last_mut()
            .context("missing monster warning")?;
        marker.peer_id = Some(p.identity);
        marker.remote = remote;
        Ok(())
    }

    /// 5A887F 和 5A99D5 都以动作一、方向四调用 4FAA40。预警和子对象同点。
    fn install_attack_warning(
        &mut self,
        pvf: &Archive,
        w: AttackWarning,
        owner: Identity,
        right: bool,
        now: i32,
    ) -> Result<u32> {
        let h = w.header;
        let position = h.position.map(i32::from);
        self.with_equipment_source(|world| crate::global::projectile::CreatePassiveObjectAfterWarning(
            world,
            pvf,
            Warning { additional:Vec::new(), rasa: None,
                tracking: w.tracking,
                definition: Arc::new(ObjectDefinition::load(pvf, h.index.into())?),
                position,
                right,
                particle: None,
                level: h.level,
                master: Some(Key::Character(owner)),
                network: None,
            },
            WarningMarker {
                target: [position[0], position[1]],
                right,
                mode: 1,
                speed: Some(h.speed),
            },
            now,
        ))
    }
    /// 离线与组队共用同一个预警实例，只有登记席位时发包。
    pub fn attack_warning(
        &mut self,
        pvf: &Archive,
        w: AttackWarning,
        owner: Identity,
        right: bool,
        net: Option<u16>,
        now: i32,
    ) -> Result<Option<PeerMessage>> {
        let id = self.install_attack_warning(pvf, w, owner, right, now)?;
        net.map(|net| self.bind_warning(id, owner, net, 1, Some(4), w.header.speed))
            .transpose()
    }
    /// 先核对发送席位、所有者、装备声明和整个附加区，避免未通过验证的标记进入世界。
    pub fn receive_attack_warning<const N: usize>(
        &mut self,
        pvf: &Archive,
        instances: &AttackInstances,
        owner: Identity,
        net: u16,
        p: &StationaryObjectPacket<N>,
        now: i32,
    ) -> Result<bool> {
        if !self.remote
            || p.owner != Some(owner)
            || p.identity[0] != net
            || p.identity == owner
            || p.index != MAGIC_TARGET_WARNING as u16
            || p.parameter != 1
            || !p.direction.horizontal()
            || self.instances.iter().any(|o| o.peer_id == Some(p.identity))
        {
            return Ok(false);
        }
        let Some(w) = instances.verify(&p.data, p.position) else {
            return Ok(false);
        };
        let id = self.install_attack_warning(pvf, w, owner, p.direction.initial_right(), now)?;
        self.bind_received_warning(id, p.identity, owner)?;
        Ok(true)
    }
    /// 46DC60 与 46DD3D 的预警位置相同，第一种从目标左或右上方射入，第二种垂直下落。
    pub(super) fn warning(
        &mut self,
        pvf: &Archive,
        origin: [i32; 3],
        target: [i32; 3],
        right: bool,
        effect: &dnf_pvf::equipment::PassiveObjectEffect,
        now: i32,
    ) -> Result<u32> {
        let definition = ObjectDefinition::load(pvf, effect.index)?.into();
        let (level, mode) = (effect.level, effect.mode);
        ensure!(matches!(mode, 1 | 2), "unknown equipment warning mode");
        let mut position = [target[0], target[1], 400];
        let mut facing = right;
        let particle = if mode == 1 {
            facing = origin[0] < target[0];
            position[0] = position[0].wrapping_add(if facing { -500 } else { 500 });
            Some(shooting_star(pvf)?)
        } else {
            None
        };
        crate::global::projectile::CreatePassiveObjectAfterWarning(
            self,
            pvf,
            Warning { additional:Vec::new(), rasa: None,
                tracking: None,
                definition,
                particle,
                position,
                right: facing,
                level,
                master: self.owner.map(Key::Character),
                network: None,
            },
            WarningMarker {
                target: [target[0], target[1]],
                right,
                mode: 2,
                speed: None,
            },
            now,
        )
    }
    /// AEBA2B 和 AEBBCF 保存子对象出生点。预警本身的 X 取逆向偏移，Y 减去声明值。
    pub(crate) fn act_warning(
        &mut self,
        pvf: &Archive,
        definition: Arc<ObjectDefinition>,
        particle: Option<Arc<ParticleDocument>>,
        c: &crate::action::Create,
        direction: dnf_protocol::peer::ObjectDirection,
        now: i32,
    ) -> Result<u32> {
        let [dx, dy, speed, mode] = c.warning.context("missing ACT warning")?;
        let target = [
            c.position[0].wrapping_add(if direction.offset_right() {
                dx.wrapping_neg()
            } else {
                dx
            }),
            c.position[1].wrapping_sub(dy),
        ];
        let facing = if direction == dnf_protocol::peer::ObjectDirection::Neutral {
            c.creator_right
        } else {
            direction.initial_right()
        };
        let id = crate::global::projectile::CreatePassiveObjectAfterWarning(
            self,
            pvf,
            Warning { additional:Vec::new(), rasa: None,
                tracking: None,
                definition,
                particle,
                position: c.position,
                right: facing,
                level: c.level,
                master: c.master,
                network: None,
            },
            WarningMarker {
                target,
                right: c.creator_right,
                mode,
                speed: Some(speed as i16),
            },
            now,
        )?;
        if let (Some(owner), Some(controller)) = (c.parent, c.controller) {
            let msg = self.bind_warning(
                id,
                owner,
                controller[0],
                mode,
                Some(direction as u8),
                speed as i16,
            )?;
            self.messages.push(msg);
        }
        Ok(id)
    }
    /// 预读动作与按需读取动作复用预警的速度、朝向和创建者登记。
    pub(crate) fn install_warning_motion(
        &mut self,
        marker: Arc<ObjectDefinition>,
        child: Warning,
        WarningMarker {
            target,
            right,
            mode,
            speed,
        }: WarningMarker,
        now: i32,
        select: impl FnOnce(&mut PassiveObject, usize) -> Result<()>,
    ) -> Result<u32> {
        let motion = warning_motion(mode)?;
        let id = self.create_at_level(
            marker,
            [target[0] as f32, target[1] as f32, 0.],
            right,
            now,
            child.level,
        )?;
        let obj = self.instances.last_mut().context("missing warning")?;
        obj.master = child.master;
        select(obj, motion)?;
        if let (Some(clock), Some(speed)) = (&mut obj.animation, speed) {
            obj.pending_frames = clock.setSpeedRate(f32::from(speed), now)?;
        }
        obj.warning = Some(child);
        Ok(id)
    }

    /// 63F176..63F1DA 子对象使用房间随机朝向，预警本身沿用创建者朝向。
    pub(crate) fn rasa_warning(
        &mut self,
        definition: Arc<ObjectDefinition>,
        field: u32,
        position: [i32; 3],
        params: Box<epidemic_rasa::Parameters>,
        received: Option<Identity>,
        now: i32,
    ) -> Result<()> {
        let factory::Class::CNEpidemicRasa(clips) = &definition.class else {
            anyhow::bail!("missing Rasa motions")
        };
        let o = self
            .instances
            .iter()
            .find(|o| o.id == field && !o.dead)
            .context("missing Rasa field")?;
        let (master, network, right) = (o.candidate().key, o.peer_id, o.motion.right);
        let direction = u8::from(params.right());
        let id = self.install_warning_motion(
            clips.marker.clone(),
            Warning { additional:Vec::new(), right: params.right(),
                rasa: Some(params),
                tracking: None,
                definition: definition.clone(),
                position,
                particle: None,
                level: 0,
                master: Some(master),
                network: None,
            },
            WarningMarker {
                target: [position[0], position[1]],
                right,
                mode: 1,
                speed: Some(100),
            },
            now,
            |o, _| {
                o.install_motion(
                    clips.warning.path.clone(),
                    Some(clips.warning.clip.clone()),
                    now,
                )
            },
        )?;
        if let Some(owner) = network {
            if let Some(identity) = received {
                self.bind_received_warning(id, identity, owner)?;
            } else {
                let message = self.bind_warning(id, owner, owner[0], 1, Some(direction), 100)?;
                self.messages.push(message);
            }
        }
        Ok(())
    }

    /// 46DD44 发出的 48012 先登记预警，再由控制端在动画结束时发出真实子对象。
    pub fn register_warning(&mut self, id: u32, owner: Identity, net: u16) -> Result<PeerMessage> {
        self.bind_warning(id, owner, net, 2, None, 100)
    }
    /// 4FAA40 共用创建入口，装备与 ACT 分别传入预警动作、方向和速度。
    fn bind_warning(
        &mut self,
        id: u32,
        owner: Identity,
        net: u16,
        mode: i32,
        direction: Option<u8>,
        speed: i16,
    ) -> Result<PeerMessage> {
        let marker = self
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing equipment warning")?;
        let w = marker.warning.as_mut().context("missing warning payload")?;
        let identity = [net, id as u16];
        let data = WarningData {
            index: w.definition.index.try_into()?,
            level: w.level,
            position: w.position.map(|v| v as i16),
            direction: direction.unwrap_or_else(|| {
                if w.particle.is_some() {
                    u8::from(w.right)
                } else {
                    4
                }
            }),
            speed,
        };
        let template = w
            .particle
            .as_deref()
            .map(|doc| moving::movement(doc, doc.creation_pos, true))
            .transpose()?;
        let tracking = w.tracking;
        let rasa = w.rasa.as_ref().map(|r| r.data);
        marker.peer_id = Some(identity);
        w.network = Some((owner, net));
        Ok(if let Some(bytes) = rasa {
            warning_packet(marker, owner, identity, mode, data.with_rasa(bytes))
        } else if let Some(words) = tracking {
            warning_packet(marker, owner, identity, mode, data.with_tracking(words))
        } else if let Some(template) = template {
            warning_packet(marker, owner, identity, mode, data.with_particle(&template))
        } else {
            warning_packet(marker, owner, identity, mode, data.encode())
        })
    }
    /// 946928 回放时已登记创建命令。验证原始方向、标记偏移、速度和局部运动模板。
    pub fn receive_act_warning<const N: usize>(
        &mut self,
        pvf: &Archive,
        p: &StationaryObjectPacket<N>,
        now: i32,
    ) -> Result<bool> {
        let Some(owner) = p.owner else {
            return Ok(false);
        };
        if !self.remote
            || p.index != MAGIC_TARGET_WARNING as u16
            || self.expected_children.is_empty()
            || !p.direction.horizontal()
            || p.position[2] != 0
            || p.identity == owner
            || self.instances.iter().any(|o| o.peer_id == Some(p.identity))
        {
            return Ok(false);
        }
        let data = WarningData::act_header(&p.data)?;
        for (i, (parent, c)) in self.expected_children.iter().enumerate() {
            let Some(params) = &c.warning_parameters else {
                continue;
            };
            if *parent != owner
                || c.controller.is_none_or(|k| k[0] != p.identity[0])
                || c.level != data.level
                || c.direction.is_none_or(|d| d as u8 != data.direction)
                || (c.index != u32::from(data.index) && !c.choices.contains(&u32::from(data.index)))
                || c.particle.is_empty() != (N == 24)
                // AEB9B3 无 PTL 且未指定 USE OBJECT ZPOS 时，Z 不随目标位移。
                || (c.particle.is_empty() && !c.object_z && c.coordinates.as_ref()
                    .is_some_and(|pos| !pos[2].contains(i32::from(data.position[2]))))
                || c.creator_right != p.direction.initial_right()
            {
                continue;
            }
            let dx = data.position[0].wrapping_sub(p.position[0]);
            let values = [
                if data.direction == 1 {
                    dx
                } else {
                    dx.wrapping_neg()
                } as i32,
                i32::from(data.position[1].wrapping_sub(p.position[1])),
                i32::from(data.speed),
                p.parameter,
            ];
            if !params.iter().zip(values).all(|(n, v)| n.contains(v)) {
                continue;
            }
            let particle = if N == 127 {
                let doc = moving::load_motion(pvf, &c.particle)?;
                let template = moving::movement(&doc, doc.creation_pos, true)?;
                if p.data.as_slice() != data.with_particle(&template) {
                    continue;
                }
                Some(doc)
            } else {
                None
            };
            let def = ObjectDefinition::load(pvf, data.index.into())?;
            let facing = if data.direction == 4 {
                c.creator_right
            } else {
                data.direction != 0
            };
            let id = crate::global::projectile::CreatePassiveObjectAfterWarning(
                self,
                pvf,
                Warning { additional:Vec::new(), rasa: None,
                    tracking: None,
                    definition: def.into(),
                    particle,
                    position: data.position.map(i32::from),
                    right: facing,
                    level: data.level,
                    master: c.master,
                    network: None,
                },
                WarningMarker {
                    target: [p.position[0].into(), p.position[1].into()],
                    right: c.creator_right,
                    mode: p.parameter,
                    speed: Some(data.speed),
                },
                now,
            )?;
            self.bind_received_warning(id, p.identity, owner)?;
            self.expected_children.remove(i);
            return Ok(true);
        }
        Ok(false)
    }
    /// 6CBFE5 读取包内真实出生点。只接受已由装备效果声明的 46DD44 参数组合。
    pub fn receive_equipment_warning<const N: usize>(
        &mut self,
        pvf: &Archive,
        p: &StationaryObjectPacket<N>,
        effect: &dnf_pvf::equipment::PassiveObjectEffect,
        now: i32,
    ) -> Result<()> {
        let data = WarningData::header(&p.data)?;
        let [x, y, z] = p.position;
        ensure!(
            self.remote
                && p.owner == self.owner
                && p.index == MAGIC_TARGET_WARNING as u16
                && p.parameter == 2
                && z == 0
                && data.speed == 100
                && u32::from(data.index) == effect.index
                && data.level == effect.level,
            "unmatched equipment warning"
        );
        ensure!(
            !self.instances.iter().any(|o| o.peer_id == Some(p.identity)),
            "duplicate warning"
        );
        let (particle, facing) = match (effect.mode, N) {
            (2, 24) if data.position == [x, y, 400] && data.direction == 4 => {
                (None, p.direction.initial_right())
            }
            (1, 127) if data.direction <= 1 => {
                let right = data.direction == 1;
                let doc = shooting_star(pvf)?;
                let template = moving::movement(&doc, doc.creation_pos, true)?;
                ensure!(
                    data.position == [x.wrapping_add(if right { -500 } else { 500 }), y, 400]
                        && p.data.as_slice() == data.with_particle(&template),
                    "invalid shooting star template"
                );
                (Some(doc), right)
            }
            _ => anyhow::bail!("unexpected equipment warning mode"),
        };
        let def = Arc::new(ObjectDefinition::load(pvf, effect.index)?);
        let id = self.with_equipment_source(|world| crate::global::projectile::CreatePassiveObjectAfterWarning(
            world,
            pvf,
            Warning { additional:Vec::new(), rasa: None,
                tracking: None,
                definition: def,
                particle,
                position: data.position.map(i32::from),
                right: facing,
                level: data.level,
                master: world.owner.map(Key::Character),
                network: None,
            },
            WarningMarker {
                target: [x.into(), y.into()],
                right: p.direction.initial_right(),
                mode: p.parameter,
                speed: Some(data.speed),
            },
            now,
        ))?;
        self.bind_received_warning(id, p.identity, p.owner.context("missing warning owner")?)
    }
    /// 将预警与实际创建者和发送席位一起保存，接收端不按本地动画时钟创建子对象。
    fn bind_received_warning(
        &mut self,
        id: u32,
        identity: Identity,
        owner: Identity,
    ) -> Result<()> {
        self.bind_equipment(id, identity)?;
        let marker = self
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing warning")?;
        marker.warning.as_mut().context("missing payload")?.network = Some((owner, identity[0]));
        Ok(())
    }
    /// 原始创建者可早于预警消失。按登记时保留的网络来源分派后续 15。
    pub fn has_warning_owner(&self, owner: Identity) -> bool {
        self.instances.iter().any(|o| {
            !o.dead && o.warning.as_ref().and_then(|w| w.network).is_some_and(|(id, _)| id == owner)
        })
    }

    /// 6CBE6D、6CBEB9 子对象必须对应同一创建者、标记、运动和单位比例。
    pub fn receive_warning_child(&mut self, p: &WarningChild, now: i32) -> Result<bool> {
        let (owner, identity, index, level, position, right) = match p {
            WarningChild::Rasa(p) => (
                p.owner,
                p.identity,
                p.index,
                p.parameter,
                p.position.map(i32::from),
                p.direction.initial_right(),
            ),
            WarningChild::Tracking(p) => (
                p.owner,
                p.identity,
                p.index,
                p.parameter,
                p.position.map(i32::from),
                p.direction.initial_right(),
            ),
            WarningChild::Stationary(p) | WarningChild::Additional(p, _) => (
                p.owner,
                p.identity,
                p.index,
                p.parameter,
                p.position.map(i32::from),
                p.direction.initial_right(),
            ),
            WarningChild::Moving(p) => (
                Some(p.owner),
                p.identity,
                p.index,
                p.parameter,
                p.motion.position,
                p.motion.right,
            ),
        };
        let Some(owner) = owner else { return Ok(false) };
        if identity == owner
            || self.instances.iter().any(|o| o.peer_id == Some(identity))
        {
            return Ok(false);
        }
        for i in 0..self.instances.len() {
            let o = &self.instances[i];
            let Some(w) = o.warning.as_ref() else {
                continue;
            };
            if o.dead
                || !(self.remote || o.remote)
                || o.peer_id.is_none_or(|id| id[0] != identity[0])
                || w.network.map(|pair| pair.0) != Some(owner)
                || w.definition.index != u32::from(index)
                || w.level != level
                || w.position != position
                || w.right != right
            {
                continue;
            }
            let binding = Some((identity[0], Some(identity[1])));
            match (p, &w.particle) {
                (WarningChild::Rasa(packet), None) if packet.direction.horizontal() => {
                    let Some(params) = w.rasa.as_ref().filter(|r| r.data == packet.data).cloned()
                    else {
                        continue;
                    };
                    let id = self.stationary(
                        ObjectSpawn {
                            definition: w.definition.clone(),
                            level,
                            master: w.master,
                        },
                        position,
                        right,
                        now,
                        identity[0],
                        Some(identity[1]),
                    )?;
                    self.start_rasa(id, params, now)?;
                }
                (WarningChild::Tracking(packet), None) if packet.direction.horizontal() => {
                    let Some(words) = w.tracking else { continue };
                    if tracking_bytes(words) != packet.data {
                        continue;
                    }
                    let id = self.stationary(
                        ObjectSpawn {
                            definition: w.definition.clone(),
                            level,
                            master: w.master,
                        },
                        position,
                        right,
                        now,
                        identity[0],
                        Some(identity[1]),
                    )?;
                    self.start_ice_wave(id, words, now)?;
                }
                (WarningChild::Moving(packet), Some(doc)) => {
                    if moving::movement(doc, position, right)? != packet.motion
                        || packet.data!=w.additional
                    {
                        continue;
                    }
                    let data=w.additional.clone();
                    let id=crate::global::projectile::AddObject(self,
                        ObjectSpawn {
                            definition: w.definition.clone(),
                            level,
                            master: w.master,
                        },
                        Some(doc.clone()),
                        moving::initial_motion(&packet.motion, now),
                        false,
                        binding,
                    )?;
                    if !data.is_empty(){self.instances.iter_mut().find(|o|o.id==id).context("missing warning child")?.pending_source_parameters=Some(data);}
                }
                (WarningChild::Stationary(packet) | WarningChild::Additional(packet, _), None)
                    if packet.direction.horizontal()
                        && w.tracking.is_none()
                        && w.rasa.is_none() =>
                {
                    let data = match p {
                        WarningChild::Additional(_, data) => data.as_slice(),
                        _ => &[],
                    };
                    if data != w.additional { continue; }
                    let id = self.stationary(
                        ObjectSpawn {
                            definition: w.definition.clone(),
                            level,
                            master: w.master,
                        },
                        position,
                        right,
                        now,
                        identity[0],
                        Some(identity[1]),
                    )?;
                    if !data.is_empty() { self.install_warning_data(id, data)?; }
                }
                _ => continue,
            }
            // 6CBDC5 仍取原创建者。先校验预警与实际子包，再按普通 15h 登记地图来源。
            self.bind_child_source(owner);
            // 预警和子物件由同一席位控制。所属怪物可能已经换主，不能继承 World 本帧的本地标志。
            let separate = self.instances[i].separate_control;
            let equipment_source = self.instances[i].equipment_source;
            let child = self.instances.iter_mut().find(|child|child.peer_id==Some(identity))
                .context("missing warning child identity")?;
            child.equipment_source = equipment_source;
            child.receive_projectile(identity);
            if separate.is_some() { child.bind_separate_controller(false); }
            self.instances[i].warning = None;
            return Ok(true);
        }
        Ok(false)
    }

    /// 6CBD8B 等待警示 ANI 结束，6CBE6D 和 6CBEB9 分别进入带 PTL 和无 PTL 的公共创建。
    pub(super) fn finish_warning(&mut self, warning: Warning, now: i32) -> Result<()> {
        if !self.permits_creation(warning.master,warning.definition.index) {return Ok(());}
        let additional=warning.additional.clone();
        if let Some((owner, network)) = warning.network {
            // 怪物共用控制席位的编号池，和炮弹子对象一起在战斗帧结束前登记。
            if warning.master == Some(Key::Monster(owner))
                && warning.tracking.is_none()
                && warning.particle.is_none()
                && warning.additional.is_empty()
            {
                self.landed.push((
                    owner,
                    warning.definition,
                    warning.level,
                    warning.position,
                    Some(warning.right),
                ));
                return Ok(());
            }
            if warning.master == Some(Key::Monster(owner)) && (warning.particle.is_some() || !warning.additional.is_empty()) {
                self.warning_shots.push(warning);
                return Ok(());
            }
            let index = warning.definition.index.try_into()?;
            let position = warning.position;
            let level = warning.level;
            let right = warning.right;
            let packet = if let Some(doc) = warning.particle {
                let motion = moving::movement(&doc, position, right)?;
                let id = crate::global::projectile::AddObject(self,
                    ObjectSpawn {
                        definition: warning.definition,
                        level,
                        master: warning.master,
                    },
                    Some(doc),
                    moving::initial_motion(&motion, now),
                    false,
                    Some((network, None)),
                )?;
                if !additional.is_empty(){self.instances.iter_mut().find(|o|o.id==id).context("missing warning child")?.pending_source_parameters=Some(additional.clone());}
                WarningChild::Moving(PassiveObjectPacket {
                    secondary: [u16::MAX, 0],
                    owner,
                    identity: [network, id as u16],
                    index,
                    parameter: level,
                    motion,
                    data: additional.clone(),
                })
            } else {
                let id = self.stationary(
                    ObjectSpawn {
                        definition: warning.definition,
                        level,
                        master: warning.master,
                    },
                    position,
                    right,
                    now,
                    network,
                    None,
                )?;
                if let Some(params) = warning.rasa {
                    let data = params.data;
                    self.start_rasa(id, params, now)?;
                    WarningChild::Rasa(StationaryObjectPacket {
                        owner: Some(owner),
                        identity: [network, id as u16],
                        index,
                        parameter: level,
                        position: position.map(|v| v as i16),
                        direction: right.into(),
                        data,
                    })
                } else if let Some(words) = warning.tracking {
                    self.start_ice_wave(id, words, now)?;
                    WarningChild::Tracking(StationaryObjectPacket {
                        owner: Some(owner),
                        identity: [network, id as u16],
                        index,
                        parameter: level,
                        position: position.map(|v| v as i16),
                        direction: right.into(),
                        data: tracking_bytes(words),
                    })
                } else {
                    let packet = StationaryObjectPacket {
                        owner: Some(owner),
                        identity: [network, id as u16],
                        index,
                        parameter: level,
                        position: position.map(|v| v as i16),
                        direction: right.into(),
                        data: [],
                    };
                    if additional.is_empty() {
                        WarningChild::Stationary(packet)
                    } else {
                        self.install_warning_data(id, &additional)?;
                        WarningChild::Additional(packet, additional)
                    }
                }
            };
            // 6CBE6D、6CBEB9 均沿用预警的父身份。房主席位只提供编号，判交仍归受击端。
            self.bind_child_source(owner);
            self.messages.push(packet.message()?);
            return Ok(());
        }
        let spawn = crate::particle::Spawn {
            object: 0,
            at: now,
            position: warning.position.map(|n| n as f32),
            rotation: [0.; 3],
            variation: Default::default(),
        };
        // 6CBDC5 取预警的直接父对象，经过延时仍保留 ACT 所选创建者。
        let id = crate::global::projectile::AddObject(self,
            ObjectSpawn {
                definition: warning.definition,
                level: warning.level,
                master: warning.master,
            },
            warning.particle,
            ParticleMotion::new(spawn, warning.right),
            false,
            None,
        )?;
        if !additional.is_empty() { self.install_warning_data(id, &additional)?; }
        if let Some(words) = warning.tracking {
            self.start_ice_wave(id, words, now)?;
        }
        if let Some(params) = warning.rasa {
            self.start_rasa(id, params, now)?;
        }
        Ok(())
    }
}

/// 6CBEB9 复用 4FAA40 传入的附加字节，子对象不再携带预警头。
fn tracking_bytes(words: [i32; 7]) -> [u8; 28] {
    let mut data = [0; 28];
    for (dst, n) in data.chunks_exact_mut(4).zip(words) {
        dst.copy_from_slice(&n.to_le_bytes());
    }
    data
}
impl PassiveObject {
    /// 6BBD1E 取 +880，负值才回退到 +87C 的创建等级。
    pub(super) fn impact_level(&self) -> i32 {
        let n = self
            .definition
            .document
            .int_data
            .get(3)
            .copied()
            .unwrap_or(0);
        if n < 0 { self.level } else { n }
    }
    /// 6BBD80 在两端各震动一次，只有控制端生成地面对象。
    pub(super) fn impact_shake(&mut self) {
        self.outputs.push((
            self.id,
            self.position(),
            self.motion.right,
            Command::Shake([8, 500]),
        ));
    }
    /// 6BBC7E 在 Z 不超过 30 时结算地面物件。6BC973 的雪落地后停止并转至动画第一帧。
    pub(super) fn advance_falling(&mut self, now: i32) -> Result<Option<Arc<ObjectDefinition>>> {
        match &self.falling {
            Some(Falling::ShootingStar(definition)) if GetZPos(self) <= 30 => {
                if self.remote && self.peer_id.is_some() {
                    return Ok(None);
                }
                let impact = definition.clone();
                self.impact_shake();
                self.destroy()?;
                return Ok(Some(impact));
            }
            Some(Falling::SnowFall) if GetZPos(self) <= 0 => {
                self.motion.velocity[2] = 0.;
                self.motion.position[2] = 0.;
                if let Some(clock) = &mut self.animation {
                    SetAnimationCurrentTimeByFrame(clock, 1, now)?;
                    // 6BC9CE 定位后帧号为 −1。4F87CC → ADABE0 在判交时立刻采样，绘制同样使用该帧。
                    ProcAnimation(clock, now)?;
                }
                self.falling = Some(Falling::Explosion);
            }
            Some(Falling::Explosion)
                if self.animation.as_ref().is_some_and(|clock| IsEnd(clock)) =>
            {
                self.destroy()?
            }
            _ => {}
        }
        Ok(None)
    }
}

/// 6CBF00 的动作选择同时用于按需装载和预读。
fn warning_motion(mode:i32)->Result<usize>{
    Ok(match mode {
        0..=2 => mode as usize,
        // 6CBF0F…6CBF82 十位一选择 ETC 3 和 4，个位仍是预警作用模式。
        10..=14 => 3,
        3 => 1,
        4 => 2,
        _ => anyhow::bail!("unsupported warning mode {mode}"),
    })
}

/// AEBA2B、AEBBCF。帧回调没有归档句柄，预读与 install_warning 相同的动作和定义。
pub(crate) struct MonsterWarning {
    marker: Arc<ObjectDefinition>,
    motion: AttachedClip,
    overlay: Option<AttachedClip>,
    pub params: [i32;4],
}
impl MonsterWarning {
    /// AEB8D9、AEB8ED、AEB910 读取定值偏移和模式。速度保留 AEB749 的初值，AEB8FC 到创建时再求值。
    pub(crate) fn load(pvf:&Archive,params:&[crate::action::Number;4])->Result<Self>{
        use crate::action::Number::Fixed;
        let [Fixed(dx), Fixed(dy), speed, Fixed(mode)] = params else {
            anyhow::bail!("variable warning offset or mode")
        };
        let values = [*dx, *dy, if let Fixed(n) = speed { *n } else { 100 }, *mode];
        let marker=Arc::new(ObjectDefinition::load(pvf,MAGIC_TARGET_WARNING)?);
        let slot=warning_motion(values[3])?;
        let name=marker.document.motions.get(slot).context("missing monster warning animation")?;
        let motion=AttachedClip::load(pvf,&marker.owner,name,0,0)?;
        let overlay = if values[3] / 10 == 1 {
            let name = marker.document.motions.get(4).context("missing warning overlay")?;
            Some(AttachedClip::load(pvf, &marker.owner, name, 0, 1)?)
        } else {None};
        Ok(Self{marker,motion,overlay,params:values})
    }

    /// 4FAA40 的预警坐标和子物件坐标各自传入，原附加字节与可选 PTL 保存在同一实例。
    pub(crate) fn install_parameters(&self,world:&mut ObjectWorld,owner:Option<Identity>,master:Option<Key>,
        target:[i32;2],position:[i32;3],right:bool,definition:Arc<ObjectDefinition>,particle:Option<Arc<ParticleDocument>>,
        level:i32,additional:Vec<u8>,now:i32,peer:Option<Identity>)->Result<u32> {
        self.install_directed(world,owner,master,target,position,right,definition,particle,level,additional,now,peer,u8::from(right),self.params[2])
    }
    /// 4FAA40 将标记朝向和子对象方向分开编码，子对象方向四在发射时继承标记的朝向。
    pub(crate) fn install_directed(&self,world:&mut ObjectWorld,owner:Option<Identity>,master:Option<Key>,
        target:[i32;2],position:[i32;3],right:bool,definition:Arc<ObjectDefinition>,particle:Option<Arc<ParticleDocument>>,
        level:i32,additional:Vec<u8>,now:i32,peer:Option<Identity>,direction:u8,speed:i32)->Result<u32> {
        let mode=self.params[3];
        let header=WarningData{index:definition.index.try_into()?,level,position:position.map(|v|v as i16),
            direction,speed:speed.try_into()?};
        let motion=particle.as_deref().map(|doc|moving::movement(doc,doc.creation_pos,true)).transpose()?;
        let data=header.with_additional_data(motion.as_ref(),&additional);
        let id=world.install_warning_motion(self.marker.clone(),Warning{additional,rasa:None,tracking:None,definition,
            particle,position,right,level,master,network:owner.map(|o|(o,peer.map_or(u16::MAX,|p|p[0])))},
            WarningMarker{target,right,mode,speed:Some(header.speed)},now,
            |o,_|o.install_motion(self.motion.path.clone(),Some(self.motion.clip.clone()),now))?;
        let marker=world.instances.iter_mut().find(|o|o.id==id).context("missing parameter warning")?;
        if let Some(clip) = &self.overlay {
            // 6CBF28、6CBF3B 和 6CC090 对两个实例分别设水平展开和速度。
            marker.animation.as_mut().context("missing warning motion")?.set_flip_type(1);
            let mut overlay = clip.start(now, 0.)?;
            overlay.clock.set_flip_type(1);
            overlay.clock.setSpeedRate(f32::from(header.speed), now)?;
            marker.attached.push(overlay);
        }
        if let Some(identity)=peer {marker.peer_id=Some(identity);marker.remote=true;}
        else if let Some(owner)=owner {
            marker.stationary_creation=Some(Box::new(StationaryCreation::Additional(StationaryObjectPacket{
                owner:Some(owner),identity:[u16::MAX,0],index:MAGIC_TARGET_WARNING as u16,parameter:mode,
                direction:right.into(),position:[target[0] as i16,target[1] as i16,0],data:[]},data)));
        }
        Ok(id)
    }

    /// 标记坐标和子弹坐标分开校验，127 字节保存的是尚未移动的 PTL 模板。
    pub(crate) fn install(&self,world:&mut ObjectWorld,me:Candidate,id:Identity,definition:Arc<ObjectDefinition>,
        particle:Option<Arc<ParticleDocument>>,c:crate::action::Create,now:i32,received:Option<&PeerMessage>)->Result<Option<PeerMessage>>{
        let [dx,dy,speed,mode]=c.warning.context("missing ACT warning")?;
        let direction=c.direction.context("missing warning direction")?;
        let owner=me.network.context("missing warning owner")?;
        let target=[c.position[0].wrapping_add(if direction.offset_right(){dx.wrapping_neg()}else{dx}),c.position[1].wrapping_sub(dy)];
        let data=WarningData{index:c.index.try_into()?,level:c.level,position:c.position.map(|n|n as i16),direction:direction as u8,speed:speed.try_into()?};
        let p=StationaryObjectPacket{owner:Some(owner),identity:id,index:MAGIC_TARGET_WARNING as u16,parameter:mode,
            direction:me.right.into(),position:[target[0] as i16,target[1] as i16,0],data:data.encode()};
        let packet=if let Some(doc)=&particle{
            let template=moving::movement(doc,doc.creation_pos,true)?;
            StationaryObjectPacket{owner:p.owner,identity:id,index:p.index,parameter:mode,direction:p.direction,position:p.position,data:data.with_particle(&template)}.message()
        }else{p.message()};
        if received.is_some_and(|v| v!=&packet){return Ok(None);}
        let right=if direction==dnf_protocol::peer::ObjectDirection::Neutral{me.right}else{direction.initial_right()};
        world.install_warning_motion(self.marker.clone(),Warning { additional:Vec::new(), rasa:None,tracking:None,definition,particle,position:c.position,
            right,level:c.level,master:Some(me.key),network:Some((owner,id[0]))},WarningMarker{target,right:me.right,mode,speed:Some(data.speed)},now,
            |o,_|o.install_motion(self.motion.path.clone(),Some(self.motion.clip.clone()),now))?;
        let marker=world.instances.last_mut().context("missing monster warning")?;
        marker.peer_id=Some(id);
        marker.remote=received.is_some();
        Ok(Some(packet))
    }
}

impl ObjectWorld {
    /// 6CBE6D、6CBEB9 让延迟发射的子对象复用怪物控制席位编号池，完整保留附加区。
    pub(crate) fn fire_warning(&mut self,w:Warning,id:Identity,now:i32)->Result<PeerMessage>{
        let (owner,_)=w.network.context("missing warning source")?;
        let Some(doc) = w.particle else {
            let packet = StationaryObjectPacket {
                owner: Some(owner),
                identity: id,
                index: w.definition.index.try_into()?,
                parameter: w.level,
                position: w.position.map(|v| v as i16),
                direction: w.right.into(),
                data: [],
            };
            let handle = self.stationary(
                ObjectSpawn { definition: w.definition, level: w.level, master: w.master },
                w.position, w.right, now, id[0], Some(id[1]),
            )?;
            self.install_warning_data(handle, &w.additional)?;
            return WarningChild::Additional(packet, w.additional).message();
        };
        let motion=moving::movement(&doc,w.position,w.right)?;
        let index=w.definition.index.try_into()?;
        crate::global::projectile::AddObject(self, ObjectSpawn{definition:w.definition,level:w.level,master:w.master},Some(doc),
            moving::initial_motion(&motion,now),false,Some((id[0],Some(id[1]))))?;
        WarningChild::Moving(PassiveObjectPacket{secondary:[u16::MAX,0],owner,identity:id,index,parameter:w.level,motion,data:vec![]}).message()
    }
}

impl PassiveObject {
    /// 原预警在实际 15h 发布后保存控制者的编号空间，随后子物件沿用同一空间。
    pub(crate) fn bind_warning_identity(&mut self,identity:Identity) {
        if let Some(w)=&mut self.warning && let Some((owner,_))=w.network {w.network=Some((owner,identity[0]));}
    }
}

impl ObjectDefinition {
    /// 7D8B85 的 48012 不带子对象区。6CBDB5 遇到 FFFF 不发射，主体仍按模式选取。
    pub(crate) fn standalone_warning(pvf: &Archive, mode: i32) -> Result<Self> {
        let mut marker = Self::load(pvf, MAGIC_TARGET_WARNING)?;
        marker.class = factory::Class::StandaloneWarning;
        let slot = warning_motion(mode)?;
        let name = marker.document.motions.get(slot).context("missing warning animation")?;
        marker.basic = ObjectAction::load(pvf, &marker.owner, name, false, &mut ResourceCheck::default())?;
        Ok(marker)
    }
}
