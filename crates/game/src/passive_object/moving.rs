//! 4FB5F0、4FA610 和 944F0D。带 PTL 的 ACT 子对象及装备对象使用同一运动块。
use crate::global::attack::SetCurrentAttackPower;
use crate::global::object::GetXPos;
use super::*;
use dnf_protocol::peer::{ParticleMovement, PassiveObjectPacket};
use dnf_pvf::equipment::PassiveObjectEffect;
type Packet = PassiveObjectPacket<ParticleMovement>;

/// 912DE6..9130C0 的序号和 4496A0 的初值。未写入的透明度两个端点均为 100。
pub(crate) fn movement(
    d: &ParticleDocument,
    position: [i32; 3],
    right: bool,
) -> Result<ParticleMovement> {
    let mut axes = [0; 3];
    for (i, axis) in d.axes.iter().enumerate() {
        axes[i] = match axis.kind.as_str() {
            "" | "[stop]" => 0,
            "[straight line]" => 1,
            "[sin]" => 2,
            "[cos]" => 3,
            name => anyhow::bail!("unknown particle movement {name}"),
        };
    }
    Ok(ParticleMovement {
        position,
        right,
        axes,
        first: std::array::from_fn(|i| d.axes[i].first),
        second: std::array::from_fn(|i| d.axes[i].second),
        changing_term: d.changing_term,
        changing_type: match d.changing_type.as_str() {
            "" | "[keep changing]" => 0,
            "[keep last value]" => 1,
            "[ping pong]" => 2,
            name => anyhow::bail!("unknown particle changing type {name}"),
        },
        gravity: d.gravity.try_into()?,
        rotation: [
            d.rotation[0].try_into()?,
            d.rotation[1].try_into()?,
            d.rotation[2].try_into()?,
        ],
        life: d.life.unwrap_or(0),
        landing: match d.landing.as_str() {
            "" | "[pierce]" => 0,
            "[slide]" => 1,
            "[stop]" => 2,
            "[vanish]" => 3,
            name => anyhow::bail!("unknown particle landing type {name}"),
        },
        alpha: d.transparency.unwrap_or([100; 2]).map(|v| v as u8),
    })
}

/// 用同一份 PTL 初始化两端的时钟、角度和坐标，首帧行为必须在登记网络号之后执行。
pub(crate) fn initial_motion(m: &ParticleMovement, now: i32) -> ParticleMotion {
    ParticleMotion::new(
        crate::particle::Spawn {
            object: 0,
            at: now,
            position: m.position.map(|v| v as f32),
            rotation: m.rotation.map(f32::from),
            variation: Default::default(),
        },
        m.right,
    )
}

/// 93D2D2 在采样到地面的下一帧才停住，帧率不同可使同一条直线的落点不同。
/// 用原 PTL 积分器二分最后一个未越过指定 XY 的采样时刻，核对该点确实可达地面。
pub(super) fn straight_landing(
    motion: &ParticleMotion,
    doc: &ParticleDocument,
    xy: [i32; 2],
    elapsed: i32,
) -> Result<bool> {
    Ok(straight_sample(motion, doc, xy, elapsed)? == [xy[0], xy[1], 0])
}

/// 按首次采样重建运动，避免副本已触地而停止积分。消失型保留穿地时的负高度。
fn straight_sample(
    motion: &ParticleMotion,
    doc: &ParticleDocument,
    xy: [i32; 2],
    elapsed: i32,
) -> Result<[i32; 3]> {
    let sample = |age| -> Result<[i32; 3]> {
        let mut m = ParticleMotion::new(motion.spawn, motion.right);
        m.step(doc, m.spawn.at.wrapping_add(age))?;
        Ok(m.position.map(round_coordinate))
    };
    let mut lo = 0;
    let mut hi = elapsed;
    let end = sample(hi)?;
    let start = motion.spawn.position.map(round_coordinate);
    let sign = [0,1].map(|i| if end[i] < start[i] {-1_i64} else {1});
    let ordered = |x:i32,y:i32| [i64::from(x)*sign[0],i64::from(y)*sign[1]];
    while lo < hi {
        let mid = lo + (hi - lo + 1) / 2;
        let [x,y,_] = sample(mid)?;
        if ordered(x,y) <= ordered(xy[0],xy[1]) {lo=mid;} else {hi=mid-1;}
    }
    sample(lo)
}

/// 角色投掷的 15h 先核对过运动块。17h 回收油瓶后仍需保留这一段 PTL 供后继核验。
pub(super) struct ThrowLanding {
    motion: ParticleMotion,
    doc: Arc<ParticleDocument>,
    delay: i32,
}

impl ThrowLanding {
    /// 只接收角色爆弹和油瓶声明的直线运动。撞墙停弹沿用原坐标核验。
    pub(super) fn from_throw(o: &PassiveObject) -> Option<Self> {
        if !o.remote || !matches!(o.getParent(), Some(Key::Character(_))) {
            return None;
        }
        let doc = o.particle.as_ref()?;
        let delay = match (&o.definition.class, doc.landing.as_str()) {
            (factory::Class::CNKagelBomb(land, _), "[stop]") => land.clip.duration_ms(),
            (factory::Class::CNCreateOnDestroyObject(Some(child), _), "[vanish]")
                if matches!(child.class, factory::Class::CNExplosiveOil(_)) => 0,
            _ => return None,
        };
        if doc.changing_term != 0 || doc.gravity <= 0 || doc.axes[0].first[0] <= 0
            || doc.axes[0].kind != "[straight line]"
            || doc.axes[1..].iter().any(|a| !matches!(a.kind.as_str(), "" | "[stop]"))
        {
            return None;
        }
        Some(Self { motion: o.motion.clone(), doc: doc.clone(), delay })
    }

    /// 预分流按 PTL 寿命核对。无寿命的直线轴也不能越过 93D260 的速度乘年龄溢出点。
    /// 实际接收再扣除落地 ANI 所需时间，不能把等待爆炸的时间算成飞行距离。
    pub(super) fn accepts(&self, [x, y, z]: [i32; 3], now: Option<i32>) -> bool {
        if z != 0 {
            return false;
        }
        let mut limit = i32::MAX / self.doc.axes[0].first[0];
        if let Some(life) = self.doc.life.filter(|&ms| ms > 0) {
            limit = limit.min(life - 1);
        }
        if let Some(now) = now {
            limit = limit.min(self.motion.elapsed_ms(now).saturating_sub(self.delay));
        }
        if limit < 0 {
            return false;
        }
        let Ok([sx, sy, sz]) = straight_sample(&self.motion, &self.doc, [x, y], limit) else {
            return false;
        };
        [sx, sy] == [x, y] && if self.doc.landing == "[vanish]" { sz < 0 } else { sz == 0 }
    }
}

/// 仅从已获准的本地声明解析路径，报文不携带资源文件名。
pub(crate) fn load_motion(pvf: &Archive, path: &str) -> Result<Arc<ParticleDocument>> {
    let doc = crate::global::particle::GetParticleInfo(pvf, path)?;
    ensure!(
        doc.diagnostics.is_empty(),
        "invalid movement particle {path}"
    );
    Ok(Arc::new(doc))
}

impl ObjectWorld {
    /// 4FA8F0 技能的单次 PTL 副本，原始模板不能被某一击的寿命或角度污染。
    pub(crate) fn skill_particle(&mut self,definition:Arc<ObjectDefinition>,doc:&ParticleDocument,
        motion:&dnf_protocol::peer::StraightParticle,level:i32,now:i32,peer:Option<Identity>)->Result<&mut PassiveObject>{
        let mut doc=doc.clone();
        doc.life=Some(motion.life);
        let m=ParticleMovement::from(motion);
        doc.rotation=m.rotation.map(i32::from);
        let id=crate::global::projectile::AddObject(self,
            ObjectSpawn{definition,level,master:self.owner.map(Key::Character)},
            Some(Arc::new(doc)),initial_motion(&m,now),false,peer.map(|[net,id]|(net,Some(id))))?;
        self.instances.iter_mut().find(|o|o.id==id).context("missing skill particle")
    }

    /// 4FA8F0 的完整运动块保留 PTL 的变速段。技能附加数据在控制端与接收端交给同一派生类。
    pub(crate) fn skill_motion(&mut self, definition:Arc<ObjectDefinition>, doc:Arc<ParticleDocument>,
        packet:Packet, now:i32, peer:bool) -> Result<()> {
        self.skill_motion_from(definition,doc,packet,now,peer,self.owner.map(Key::Character))
    }

    /// 661191 → 4B07E0 指定 PTL 的直接创建者。4AA360 按该实例继承攻击快照。
    pub(super) fn skill_motion_from(&mut self, definition:Arc<ObjectDefinition>, doc:Arc<ParticleDocument>,
        packet:Packet, now:i32, peer:bool, master:Option<Key>) -> Result<()> {
        ensure!(packet.index as u32==definition.index, "inconsistent object index");
        let params=super::additional::Parameters::parse(&definition,&packet.data)?;
        let id=crate::global::projectile::AddObject(self,
            ObjectSpawn{definition,level:packet.parameter,master},
            Some(doc),initial_motion(&packet.motion,now),false,peer.then_some((packet.identity[0],Some(packet.identity[1]))))?;
        let obj=self.instances.iter_mut().find(|o|o.id==id).context("missing skill particle")?;
        obj.install_parameters(params)?;
        if !peer && packet.owner!=[u16::MAX,0] {obj.particle_creation=Some(Box::new(packet));}
        Ok(())
    }

    /// 4FA848 在坐标和朝向被覆盖后写出参数。先入队创建，再发该对象的首帧消息。
    pub(crate) fn create_moving(
        &mut self,
        spawn: ObjectSpawn,
        doc: Arc<ParticleDocument>,
        position: [i32; 3],
        right: bool,
        now: i32,
        sender: Option<(Identity, u16)>,
    ) -> Result<u32> {
        ensure!(sender.is_none() || !self.remote, "remote particle creation");
        let motion = movement(&doc, position, right)?;
        let index = u16::try_from(spawn.definition.index)?;
        let level = spawn.level;
        let id = crate::global::projectile::AddObject(self,
            spawn,
            Some(doc),
            initial_motion(&motion, now),
            false,
            sender.map(|(_, net)| (net, None)),
        )?;
        if let Some((owner, net)) = sender {
            self.bind_child_source(owner);
            let packet = Packet {
                secondary: [u16::MAX, 0],
                owner,
                index,
                parameter: level,
                identity: [net, id as u16],
                motion,
                data: vec![],
            };
            self.messages.push(crate::global::projectile::SendCreatePassiveObjectPacketParticleInfo(&packet)?);
        }
        Ok(id)
    }

    /// 46DE7C → 4FA8F0 以装备持有者原点和朝向计算偏移。
    pub fn create_equipment_particle(
        &mut self,
        pvf: &Archive,
        effect: &PassiveObjectEffect,
        origin: [i32; 3],
        right: bool,
        now: i32,
        sender: Option<(Identity, u16)>,
    ) -> Result<u32> {
        ensure!(
            effect.mode == 0 && !effect.particle.is_empty(),
            "invalid equipment particle"
        );
        let path = relative("equipment/character/Particle/", &effect.particle)?;
        let doc = load_motion(pvf, &path)?;
        let def = ObjectDefinition::load(pvf, effect.index)?.into();
        let [x, y, z] = effect.offset;
        let position = [
            origin[0].wrapping_add(if right { x } else { x.wrapping_neg() }),
            origin[1].wrapping_add(y),
            origin[2].wrapping_add(z),
        ];
        self.with_equipment_source(|world| world.create_moving(
            ObjectSpawn {
                definition: def,
                level: effect.level,
                master: sender.map(|s| s.0).or(world.owner).map(Key::Character),
            },
            doc,
            position,
            right,
            now,
            sender,
        ))
    }

    /// 944F0D 读取完毕后，按已登记的 ACT 或装备声明复核全部轴参数和运动类型。
    pub(crate) fn accept_moving(
        &mut self,
        pvf: &Archive,
        p: &Packet,
        path: &str,
        master: Option<Key>,
        now: i32,
    ) -> Result<bool> {
        ensure!(
            self.remote && p.identity != p.owner,
            "invalid particle source"
        );
        if self.instances.iter().any(|o| o.peer_id == Some(p.identity)) {
            return Ok(false);
        }
        let doc = load_motion(pvf, path)?;
        self.accept_motion(pvf, p, doc, master, now)
    }

    /// 动态射角与预置路径在完成本地参数核对后共用实例创建和身份检查。
    pub(crate) fn accept_motion(
        &mut self,
        pvf: &Archive,
        p: &Packet,
        doc: Arc<ParticleDocument>,
        master: Option<Key>,
        now: i32,
    ) -> Result<bool> {
        if !self.remote
            || p.identity == p.owner
            || self.instances.iter().any(|o| o.peer_id == Some(p.identity))
        {
            return Ok(false);
        }
        if movement(&doc, p.motion.position, p.motion.right)? != p.motion {
            return Ok(false);
        }
        let def = ObjectDefinition::load(pvf, p.index.into())?;
        let parameters = super::additional::Parameters::parse(&def, &p.data)?;
        crate::global::projectile::AddObject(self,
            ObjectSpawn {
                definition: def.into(),
                level: p.parameter,
                master,
            },
            Some(doc),
            initial_motion(&p.motion, now),
            false,
            Some((p.identity[0], Some(p.identity[1]))),
        )?;
        self.bind_child_source(p.owner);
        self.instances
            .last_mut()
            .context("missing created object")?
            .install_parameters(parameters)?;
        Ok(true)
    }

    /// 不允许把带 PTL 的声明当成静止对象消费。参数错误和重放都不移除待接收记录。
    pub fn receive_moving_child(&mut self, pvf: &Archive, p: &Packet, now: i32) -> Result<bool> {
        let mut index = 0;
        while index < self.expected_children.len() {
            let (owner, c) = &self.expected_children[index];
            if *owner == p.owner
                && c.warning.is_none()
                && !c.particle.is_empty()
                && c.controller.is_some_and(|s| s[0] == p.identity[0])
                && c.level == p.parameter
                && (!c.map_position || c.position == p.motion.position)
                && (c.object_z || c.position[2] == p.motion.position[2])
                // 15h 的 PTL 只传初始化后的左右值，方向 4 也按 52265A 的初始朝向编码。
                && c.direction.is_some_and(|direction|direction.initial_right()==p.motion.right)
                && (c.index == u32::from(p.index) || c.choices.contains(&u32::from(p.index)))
            {
                // spawn_registered 会清除与复用编号有关的旧引用，不能在它返回后按旧下标删除。
                let pending = self.expected_children.remove(index);
                let result = self.accept_moving(pvf, p, &pending.1.particle, pending.1.master, now);
                if matches!(result, Ok(true)) {
                    return Ok(true);
                }
                self.expected_children.insert(index, pending);
                result?;
            }
            index += 1;
        }
        Ok(false)
    }

    /// 装备激活表由 0x2D 接收端维护，一份已验证的声明只准创建一次。
    pub fn receive_equipment_particle(
        &mut self,
        pvf: &Archive,
        p: &Packet,
        effect: &PassiveObjectEffect,
        now: i32,
    ) -> Result<bool> {
        if self.owner != Some(p.owner)
            || effect.mode != 0
            || effect.particle.is_empty()
            || effect.index != u32::from(p.index)
            || effect.level != p.parameter
        {
            return Ok(false);
        }
        let path = relative("equipment/character/Particle/", &effect.particle)?;
        self.with_equipment_source(|world| world.accept_moving(pvf, p, &path, Some(Key::Character(p.owner)), now))
    }
}

impl PassiveObject {
    /// 09h、15h 可先于本轮运动更新到达。只试算 PTL 副本，核验失败不能推进现场。
    pub(super) fn particle_position_at(&self, now: i32) -> Result<[i32; 3]> {
        if self.last < now && let Some(doc) = &self.particle {
            let mut sample = self.motion.clone();
            sample.step(doc, now)?;
            return Ok(sample.position.map(round_coordinate));
        }
        Ok(self.position())
    }

    /// 943511 的新运动块与显式经过时间共用同一个物理消费者，允许保留原重力和寿命年龄。
    pub(crate) fn install_particle_motion(&mut self,doc:Arc<ParticleDocument>,motion:&ParticleMovement,elapsed:i32,now:i32)->Result<()> {
        ensure!(elapsed>=0,"negative particle elapsed");
        let mut state=initial_motion(motion,now.wrapping_sub(elapsed));
        state.step(&doc,now)?;
        self.motion=state;self.particle=Some(doc);Ok(())
    }

    /// 6306C0、6CB5DA 都以 +B8 检查落点，+BC 在 100 内按步长 3 搜索，沿用原 Z。
    pub(super) fn particle_origin(&self, map: Option<&crate::world::CNRDMap>, bodies: &[MovementBody]) -> Option<[i32; 3]> {
        let [x, y, z] = self.position();
        let [x, y] = crate::global::motion::SimpleMoveToNearMovablePos([x, y], 100, |a, b| {
            self.can_move_to([a, b, 0], map, bodies, &mut None)
        })?;
        Some([x, y, z])
    }

    /// 6CB5DA 清零 +12 至 +41 的两组速度，落点按 +B8、+BC 搜索，沿用 +48 的重力。
    pub(super) fn stop_bomb(&mut self,map:&crate::world::CNRDMap,bodies:&[MovementBody],now:i32,
        received:Option<&[u8;103]>)->Result<bool> {
        let Some(doc)=&self.particle else {return Ok(false)};
        if doc.axes.iter().all(|axis|axis.first==[0;2] && axis.second==[0;2]) {return Ok(false)}
        let Some([x,y,z]) = self.particle_origin(Some(map), bodies) else {return Ok(false)};
        let mut doc=doc.clone();
        for axis in &mut Arc::make_mut(&mut doc).axes {axis.first=[0;2];axis.second=[0;2];}
        self.restart_particle(doc, [x,y,z], self.motion.right, now, received)
    }

    /// 6CB310、6CB5A0、6CA730、6CA8D0 共用 09h，原始块和经过时间须同时匹配。
    pub(super) fn restart_particle(
        &mut self,
        doc: Arc<ParticleDocument>,
        position: [i32; 3],
        right: bool,
        now: i32,
        received: Option<&[u8; 103]>,
    ) -> Result<bool> {
        let motion = movement(&doc, position, right)?;
        let bytes = motion.raw_block();
        if received.is_some_and(|b| *b != bytes) {
            return Ok(false);
        }
        if received.is_none() && let Some(identity) = self.peer_id {
            self.messages.push(
                dnf_protocol::peer::SetParticlePacket { identity, motion: Some((bytes, 0)) }.message(),
            );
        }
        self.install_particle_motion(doc, &motion, 0, now)?;
        Ok(true)
    }

    /// D8880C 的 +274 接受角色的击打。没有运动块时 +68 不满足，保留原静止状态。
    pub(crate) fn is_kagel_bomb(&self) -> bool {
        matches!(self.definition.class, factory::Class::CNKagelBomb(..)) && self.particle.is_some()
    }

    /// 6CB3AB 复制整块，只覆写首段 X、Z 与前两个角度。保留 PTL 的重力、变速和落地方式。
    fn bounce_bomb(
        &mut self,
        pitch: i32,
        now: i32,
        received: Option<&[u8; 103]>,
    ) -> Result<bool> {
        if !matches!(pitch, 45..=64 | 116..=135) {
            return Ok(false);
        }
        let [x, y, z] = self.position();
        let Some([x, y]) = self.rebound_origin.unwrap_or(Some([x, y])) else {
            return Ok(false);
        };
        let Some(mut doc) = self.particle.clone() else { return Ok(false) };
        let block = Arc::make_mut(&mut doc);
        crate::global::particle::SetSpeedToMoveParticle(block, 0, 300);
        crate::global::particle::SetSpeedToMoveParticle(block, 2, 0);
        block.rotation[0] = 0;
        block.rotation[1] = pitch;
        self.restart_particle(doc, [x, y, z + 1], self.motion.right, now, received)
    }

    /// 6CB35A 检查角色属性来源，方向取角色位置，击打者可以是该角色的飞行物。
    pub(crate) fn strike_bomb(&mut self, source_x: i32, now: i32) -> Result<()> {
        if self.remote || self.dead || !self.is_kagel_bomb() {
            return Ok(());
        }
        let n = (crate::random::next_time_random(None, &mut self.random, &mut || now as u32) % 20)
            as i32;
        let pitch = if GetXPos(self) < source_x {
            135 - n
        } else {
            45 + n
        };
        self.bounce_bomb(pitch, now, None)?;
        Ok(())
    }

    /// 6CB750、6CB7A0 命中 211h 目标时，先以 4AE1F0 乘当前 ATK 的伤害，再回到父类。
    pub(crate) fn bomb_monster_contact(&mut self, attack: &mut AttackInfo) {
        if matches!(self.definition.class, factory::Class::CNKagelBomb(..) | factory::Class::CNKagelBombSub(..))
            && let Some(current) = &mut self.attack
        {
            current.damage *= 0.3;
            SetCurrentAttackPower(attack, current.damage);
        }
    }

    /// 6BB974..6BB9FC 将原点设为当前坐标，首个角度清零，以经过时间零重启同一运动。
    pub(super) fn roll_rock(&mut self, position: [i32; 3], now: i32) -> Result<()> {
        let mut doc = self.particle.clone().context("missing rock particle")?;
        // 4A2350 返回运动对象 +4，原始块 +4C 是首个角度。重力在原始块 +48。
        Arc::make_mut(&mut doc).rotation[0] = 0;
        let motion = movement(&doc, position, self.motion.right)?;
        if !self.remote
            && let Some(identity) = self.peer_id
        {
            self.messages.push(
                dnf_protocol::peer::SetParticlePacket {
                    identity,
                    motion: Some((motion.raw_block(), 0)),
                }
                .message(),
            );
        }
        self.motion = initial_motion(&motion, now);
        self.particle = Some(doc);
        self.class_emitted = true;
        self.class_sound("FIRELOCK_ROLLING_LOOP");
        Ok(())
    }
}
impl ObjectWorld {
    /// 玩家表的 09h 仅在爆弹受阻或被击回时需要地图。其余职业物件仍自行校验运动块与控制权。
    pub fn receive_player_particle(
        &mut self,
        p: &dnf_protocol::peer::SetParticlePacket,
        map: &crate::world::CNRDMap,
        now: i32,
    ) -> Result<bool> {
        if self.instances.iter().any(|o| o.peer_id == Some(p.identity) && o.is_kagel_bomb()) {
            self.receive_monster_particle(p, map, now)
        } else {
            self.receive_particle_change(p, now)
        }
    }

    /// 上层已核验当前控制者。09 仍以发射时的双标识查找，并核验完整运动块。
    pub fn receive_monster_particle(&mut self,p:&dnf_protocol::peer::SetParticlePacket,
        map:&crate::world::CNRDMap,now:i32)->Result<bool>{
        let Some(o)=self.instances.iter_mut().find(|o|!o.dead && o.remote && o.peer_id==Some(p.identity)) else{return Ok(false)};
        if o.is_skeleton_head() {return o.receive_head_motion(p,map,&self.bodies,now);}
        if matches!(o.definition.class,factory::Class::ProvocationDollCreater(_)) {return o.receive_doll_motion(p,map,&self.bodies,now);}
        let Some((bytes,0))=&p.motion else{return Ok(false)};
        if o.jol.is_some() || matches!(o.definition.class,factory::Class::CNSuccubusTrident(_)) {
            return o.receive_aimed_particle(p,now);
        }
        if o.is_kagel_bomb() {
            let pitch = i32::from_le_bytes(bytes[80..84].try_into()?);
            if o.bounce_bomb(pitch, now, Some(bytes))? {
                return Ok(true);
            }
        }
        // 6CC2B0 在请求爆炸后才校正坐标，禁止用 09 提前停止飞行中的红球。
        if matches!(o.definition.class, factory::Class::CNNugolBall(_)) && o.received_state != Some(3) {
            return Ok(false);
        }
        if matches!(o.definition.class, factory::Class::CNKagelBomb(..) | factory::Class::CNNugolBall(_)) {
            if o.can_move_to(o.position(),Some(map),&self.bodies,&mut None) {return Ok(false)}
            return o.stop_bomb(map,&self.bodies,now,Some(bytes));
        }
        self.receive_particle_change(p,now)
    }

    /// 943511 以实例身份分派原 09h。运动模板及角度由具体生产者校验。
    pub fn receive_particle_change(
        &mut self,
        p: &dnf_protocol::peer::SetParticlePacket,
        now: i32,
    ) -> Result<bool> {
        if let Some(o) = self.instances.iter_mut().find(|o| o.peer_id == Some(p.identity)
            && o.jol.as_ref().is_some_and(|s| s.mage)) {
            return o.receive_aimed_particle(p, now);
        }
        if let Some(o)=self.instances.iter_mut().find(|o|!o.dead && o.remote && o.peer_id==Some(p.identity)
            && matches!(o.definition.class,factory::Class::ProvocationDollCreater(_))) {
            return o.receive_doll_motion_without_map(p,now);
        }
        let Some((bytes, 0)) = p.motion else {
            return Ok(false);
        };
        if let Some(o)=self.instances.iter_mut().find(|o|!o.dead && o.remote && o.peer_id==Some(p.identity)
            && matches!(o.definition.class,factory::Class::LaunchFrostHead(_))) {
            return o.receive_frost_motion(&bytes,now);
        }
        if let Some(o)=self.instances.iter_mut().find(|o|!o.dead && o.remote && o.peer_id==Some(p.identity)
            && matches!(o.definition.class,factory::Class::CNGrenade(_))) {
            return o.grenade_particle(&bytes,now);
        }
        if let Some(o)=self.instances.iter_mut().find(|o| !o.dead && o.remote && o.peer_id==Some(p.identity)
            && matches!(o.definition.class,factory::Class::CNGhoulSkull(_))) {
            return o.receive_ghoul_skull(bytes, now);
        }
        if self.remote
            && let Some(o) = self
                .instances
                .iter_mut()
                .find(|o| !o.dead && o.peer_id == Some(p.identity) && o.ice_wave.is_some())
        {
            return o.receive_wave_motion(bytes, now);
        }
        let Some(o) = self.instances.iter_mut().find(|o| {
            (self.remote || o.remote)
                && !o.dead
                && o.peer_id == Some(p.identity)
                && !o.class_emitted
                && matches!(o.definition.class, factory::Class::RedRock)
        }) else {
            return Ok(false);
        };
        let Some(doc) = o.particle.as_ref() else {
            return Ok(false);
        };
        let pos = std::array::from_fn(|i| {
            i32::from_le_bytes(bytes[4 * i..4 * i + 4].try_into().unwrap())
        });
        let mut template = movement(doc, pos, o.motion.right)?;
        template.rotation[0] = 0;
        if pos[2] != 0 || template.raw_block() != bytes {
            return Ok(false);
        }
        let origin = o.motion.spawn.position.map(round_coordinate);
        // 水平直线的最大位移由出生位置、方向和寿命限定。不能把落地同步当作任意坐标移动。
        if template.axes == [1, 0, 0] && o.motion.spawn.rotation == [0.; 3] {
            let dx =
                (i64::from(pos[0]) - i64::from(origin[0])) * if template.right { 1 } else { -1 };
            let speed = template.first[0].into_iter().max().unwrap_or_default();
            if pos[1] != origin[1]
                || dx < 0
                || dx * 1000 > i64::from(speed) * i64::from(template.life)
            {
                return Ok(false);
            }
        } else if template.axes == [1, 0, 0] && template.changing_term == 0 && template.life > 0 {
            // 6BB974 在控制席本帧落地后写原点。异席可能还在取上一帧的 XY。
            // 按 15h 已核对的偏航、方向和重力查找寿命内可达的地面点，不能用任意斜向坐标重启。
            if !straight_landing(&o.motion, doc, [pos[0], pos[1]], template.life - 1)? {
                return Ok(false);
            }
        } else if o.position()[..2] != pos[..2] {
            return Ok(false);
        }
        o.roll_rock(pos, now)?;
        Ok(true)
    }
}
