//! 543F23、544474 从当前按键流读取对象声明，沿用角色席位的实例号和创建消息。
use crate::global::object::{GetDirection, IsMyControlObject, getJob};
use crate::global::status::IsValidActiveStatus;
use super::*;
use crate::{
    action::{Candidate, Key, Kind, Number},
    passive_object::{ObjectDefinition, ObjectSpawn, load_motion},
};
use dnf_protocol::peer::{
    ParticleMovement, PassiveObjectPacket, StationaryObjectPacket, SummonMonster, SummonPacket,
    passive_network,
};
use dnf_pvf::monster::ai::key::{Coordinate, Creation, Spawn};

/// 543360 经 BD8030 查 AIC 所在目录。54410A 根据返回指针选分支，已有 PTL 仍严格解析。
fn key_particle(pvf: &Archive, owner: &str, name: &str) -> Result<String> {
    if name.is_empty() {
        return Ok(String::new());
    }
    let path = relative(owner, name)?;
    Ok(if pvf.find(&path).is_ok() { path } else { String::new() })
}

impl Apc {
    /// 角色本体和已经登记的物件都通过实际双标识定位。
    pub fn owns(&self, id: [u16; 2]) -> bool {
        self.identity() == id
            || self
                .player
                .objects
                .instances
                .iter()
                .any(|o| o.peer_id == Some(id))
    }
    /// ACT 选择器通过同一角色键访问自身和物件的直接来源。
    pub fn candidate(&self) -> Result<Candidate> {
        let r = &self.player.runtime;
        Ok(Candidate {
            key: Key::Character(self.identity()),
            network: Some(self.identity()),
            kind: Kind::Apc,
            team: Some(self.team.into()),
            position: r.position(),
            right: GetDirection(&r.resources) == MovementDirection::Right,
            level: r.level.into(),
            hp: Some(r.hp.value),
            max: Some(r.attributes.integer("[hp max]")?),
            mp: Some(self.player.usage.mp.value),
            alive: !r.hp.dead && !self.acknowledged && !self.unsummoning(),
            confused: IsValidActiveStatus(r, ActiveStatus::Confuse),
            master: self.summoned.and_then(|(p, _)| {
                (p.source[0] == dnf_protocol::peer::APC_NETWORK).then_some(Key::Character(p.source))
            }),
            ai_target: self.ai_target,
            attack: Some((&r.resources.motions.attack).into()),
            velocity: Some(r.physics.axes.map(|x| x.velocity)),
        })
    }
    /// 544118 无 PTL 时按所选朝向从目标起算。5442A2 有 PTL 时才读物件的 USE MY BASEPOS。
    fn resolve(&self, s: &Spawn, t: Target<'_>, stationary: bool) -> ([i32; 3], bool, i32) {
        let me = &self.player.runtime;
        let base = if s.my_base && !stationary {
            Target::Actor(&self.player)
        } else {
            t
        };
        let right = if s.my_direction {
            GetDirection(&me.resources) == MovementDirection::Right
        } else {
            t.right()
        };
        let mut rng = me.damage.random.borrow_mut();
        let [x, y, z] = s.position.each_ref().map(|v| match v {
            Coordinate::Fixed(n) => *n,
            Coordinate::Range(l, h) => Number::Range(*l, *h).draw(&mut rng),
            Coordinate::Select(a) => Number::Choice(a.clone()).draw(&mut rng),
        });
        let level = if s.level == -1 { t.level() } else { s.level };
        let [bx, by, bz] = base.position();
        let [_, ty, _] = t.position();
        let summon = matches!(s.kind, Creation::Monster { .. });
        let sign = if summon || stationary { right } else { base.right() };
        let x = bx.wrapping_add(if sign { x } else { x.wrapping_neg() });
        let pos = if summon {
            [x, ty.wrapping_add(y), z]
        } else {
            [x, by.wrapping_add(y), bz.wrapping_add(z)]
        };
        (pos, right, level)
    }
    /// 按 544758 选择出场方式，召唤记录仍经普通 16 工厂创建。
    fn summon_row(
        &self,
        s: &Spawn,
        position: [i32; 3],
        right: bool,
        level: i32,
    ) -> Result<SummonMonster> {
        let [x, y, z] = position;
        Ok(SummonMonster {
            index: s.index.try_into()?,
            level: level.try_into()?,
            identity: [u16::MAX; 2],
            direction: right.into(),
            position: [x.try_into()?, y.try_into()?, z.try_into()?],
            action: if matches!(s.kind, Creation::Monster { circle: true }) {
                8
            } else {
                0
            },
            data: vec![],
            parameters: None,
            factory_argument: 0,
            field_2d50: 0,
        })
    }
    /// 收包时校验控制席位、队伍、怪物号、等级和附加数据。
    pub(in crate::dungeon::battle) fn permits_summon(&self, sender: u16, p: &SummonPacket) -> bool {
        self.master == Some(sender)
            && !self.acknowledged
            && !self.player.runtime.hp.dead
            && self.team == p.team
            && p.inherited == 0
            && p.monsters.len() == 1
            && (self.ai.scripts.creations().any(|s| {
                let row = &p.monsters[0];
                if !matches!(s.kind, Creation::Monster { .. }) {
                    return false;
                }
                let Ok(mut expected) =
                    self.summon_row(s, row.position.map(i32::from), row.direction == 1, s.level)
                else {
                    return false;
                };
                expected.identity = row.identity;
                expected == *row
            }) || self.player.objects.accepts_doll_summon(p) || self.pending_robot(p).is_some())
    }
    /// 4FA3A0 走静止对象，带 PTL 的创建走公共运动编码。
    fn spawn_key(
        &mut self,
        pvf: &Archive,
        net: u16,
        now: i32,
        s: &Spawn,
        t: Target<'_>,
    ) -> Result<Option<SummonPacket>> {
        let owner = self.identity();
        let Creation::PassiveObject(path) = &s.kind else {
            let (position, right, level) = self.resolve(s, t, false);
            return Ok(Some(SummonPacket {
                source: owner,
                team: self.team,
                inherited: 0,
                channel: false,
                monsters: vec![self.summon_row(s, position, right, level)?],
            }));
        };
        let path = key_particle(pvf, &self.ai.scripts.path, path)?;
        let (position, right, level) = self.resolve(s, t, path.is_empty());
        self.create_object(pvf, net, now, s.index, level, &path, position, right)?;
        Ok(None)
    }
    /// 4E2382 → 4FA8F0 按角色朝向修正 X，放置物的高度偏移为零。
    fn projectile(
        &mut self,
        pvf: &Archive,
        net: u16,
        now: i32,
        projectile: items::Projectile,
    ) -> Result<()> {
        let [index, level, ..] = projectile.values;
        let (dx, dz, _) = if projectile.style == 0 {
            (0, 0, 0)
        } else {
            crate::jobs::common::throw_origin(getJob(&self.player.skill_environment))
        };
        let right = GetDirection(&self.player.runtime.resources) == MovementDirection::Right;
        let [x, y, z] = self.player.runtime.position();
        let position = [
            x + if right { dx } else { -dx },
            y,
            z + if projectile.style == 2 { 0 } else { dz },
        ];
        self.create_object(
            pvf,
            net,
            now,
            index.try_into()?,
            level,
            &projectile.particle,
            position,
            right,
        )
    }

    /// KEY 和 STK 共用所属角色、OBJ 装载、运动编码和发布记录。
    fn create_object(
        &mut self,
        pvf: &Archive,
        net: u16,
        now: i32,
        index: u32,
        level: i32,
        path: &str,
        position: [i32; 3],
        right: bool,
    ) -> Result<()> {
        if !self.ai.scripts.character.profile.permits_object(index) {
            return Ok(());
        }
        let owner = self.identity();
        let spawn = ObjectSpawn {
            definition: ObjectDefinition::load(pvf, index)?.into(),
            level,
            master: Some(Key::Character(owner)),
        };
        let world = &mut self.player.objects;
        let id = if path.is_empty() {
            world.send_child(owner, net, spawn, position, right.into(), now)?
        } else {
            world.create_moving(
                spawn,
                load_motion(pvf, path)?,
                position,
                right,
                now,
                Some((owner, net)),
            )?
        };
        world.published.insert([net, id as u16]);
        Ok(())
    }
}

impl Battle {
    /// 94427E 只处理本席位控制的已验证投掷物，一次创建只能接受一次增量。
    pub fn receive_throw_mastery(&mut self,sender:u16,p:dnf_protocol::peer::ThrowMasteryPacket)->Result<bool>{
        let Some(owner)=self.apcs.iter().find(|a|a.party.items.mastery_target==Some(p.identity)).map(Apc::identity) else{return Ok(false);};
        let Some(a)=self.remote_apc(sender,owner) else{return Ok(false);};
        if a.player.throw_mastery(p.identity,Some(p.bonus))?.is_none(){return Ok(false);}
        a.party.items.mastery_target=None;
        Ok(true)
    }

    /// 先与同席位的角色和召唤物同步占用表，再执行控制端本帧产生的创建请求。
    pub fn create_apc_objects(
        &mut self,
        pvf: &Archive,
        map: &CNRDMap,
        player: &mut PlayerCharacter,
        others: &[&PlayerCharacter],
        now: i32,
    ) -> Result<()> {
        if self.apcs.is_empty() {
            return Ok(());
        }
        let seat = self
            .roster
            .members
            .iter()
            .position(|a| *a == Some(self.roster.local))
            .context("missing APC seat")? as u8;
        let net = passive_network(seat);
        let mut summons = vec![];
        for index in 0..self.apcs.len() {
            let (before, rest) = self.apcs.split_at_mut(index);
            let (a, after) = rest.split_first_mut().unwrap();
            if a.unsummoning() { continue; }
            if !a.acknowledged {
                a.party.items.advance(&mut a.player, a.team, pvf, now)?;
            }
            let pending = std::mem::take(&mut a.ai.creations);
            if a.acknowledged || !IsMyControlObject(&a.player.runtime) || a.player.runtime.hp.dead {
                continue;
            }
            // 同席 APC 的 13h 从 Battle::hits 发送。命中产生的子 15h 不能提前混入动作消息。
            if !others.is_empty() {
                self.summons.contact_creations.append(&mut a.player.objects.contact_messages);
            }
            let projectile = a.party.items.take_projectile();
            // 技能创建记录与 15h 共用同一筛选。在对象参与碰撞、分配网络号之前丢弃受限记录。
            let profile = &a.ai.scripts.character.profile;
            if !profile.limited_objects.is_empty() {
                a.player.objects.instances.retain(|o| {
                    (o.creation.is_none() && o.stationary_creation.is_none() && o.particle_creation.is_none())
                        || profile.permits_object(o.definition.index)
                });
            }
            let skill = a.player.objects.pending_creations();
            if !pending.is_empty() || projectile.is_some() || skill {
                a.player
                    .objects
                    .summon_ids
                    .clone_from(&player.objects.summon_ids);
                a.player.objects.summon_ids.extend(
                    player
                        .objects
                        .instances
                        .iter()
                        .map(|o| o.local_identity()[1]),
                );
                a.player
                    .objects
                    .reserved_summons
                    .clone_from(&player.objects.reserved_summons);
                if skill {
                    if others.is_empty() {
                        a.player.objects.publish_creations(seat,&mut Vec::new())?;
                    } else {
                        a.player.objects.publish_creations(seat,&mut a.outgoing)?;
                    }
                }
                if let Some(throw) = projectile {
                    let count=a.player.objects.instances.len();
                    let casting=throw.style!=0;
                    a.projectile(pvf, net, now, throw)?;
                    if casting && let Some(o)=a.player.objects.instances.get(count) {
                        let identity=o.local_identity();
                        if let Some(packet)=a.player.throw_mastery(identity,None)? && !others.is_empty() {
                            a.outgoing.extend(a.player.objects.take_messages());
                            a.outgoing.push(packet.message());
                        }
                    }
                }
                if !pending.is_empty()
                    && let Some(t) = a.target(
                        player,
                        others,
                        &self.monsters,
                        before.iter().chain(after.iter()),
                        now,
                    )?
                {
                    for s in pending {
                        if let Some(packet) = a.spawn_key(pvf, net, now, &s, t)? {
                            summons.push(packet);
                        }
                    }
                }
                if !others.is_empty() {
                    self.summons.shots.extend(a.player.objects.published.iter().filter(|id|id[0]==net).copied());
                    player.objects.summon_ids.extend(
                        a.player
                            .objects
                            .published
                            .iter()
                            .filter(|id| id[0] == net)
                            .map(|id| id[1]),
                    );
                }
            }
            let messages = a.player.objects.take_messages();
            if !others.is_empty() {
                a.outgoing.extend(messages);
            } else {
                a.player.objects.published.clear();
            }
        }
        summons.extend(self.apcs.iter_mut().flat_map(|a|a.player.objects.take_doll_summons()));
        for p in summons {
            self.summon(pvf, map, player, p, now)?;
        }
        self.resolve_apc_air_units(pvf,map,player,now)?;
        self.resolve_apc_object_summons(pvf,map,player,now)?;
        Ok(())
    }

    /// 职业动作、KEY 和 STK 使用同一席位空间。换主后旧席位不得继续发布新物件。
    pub(in crate::dungeon::battle) fn permits_apc_creation(&self, sender: u16, owner: [u16;2], id: [u16;2], index: u16) -> bool {
        sender != self.roster.local
            && id[1] != u16::MAX
            && self.roster.members.iter().position(|s| *s == Some(sender))
                .is_some_and(|seat| id[0] == passive_network(seat as u8))
            && !self.has_object(id)
            && !self.summons.retired.contains(&id)
            && self.apcs.iter().any(|a| {
                a.identity() == owner
                    && a.master == Some(sender)
                    && !a.acknowledged
                    && !a.unsummoning()
                    && !IsMyControlObject(&a.player.runtime)
                    && !a.player.runtime.hp.dead
                    && a.ai.scripts.character.profile.permits_object(index.into())
            })
    }

    /// 15h 职业物件以原始消息交给职业校验，保留各自的附加数据和参数检查。
    pub fn receive_apc_mastery(&mut self, sender: u16, body: &[u8], now: i32) -> Result<bool> {
        let header = dnf_protocol::peer::PassiveObjectHeader::decode(body)?;
        let Some(owner) = header.owner else { return Ok(false) };
        if header.moving != crate::jobs::swordman::moving_mastery_object(header.index)
            || !self.permits_apc_creation(sender, owner, header.identity, header.index)
        {
            return Ok(false);
        }
        let Some(seat) = self.roster.members.iter().position(|s| *s == Some(sender)) else {return Ok(false)};
        let Some(a) = self.remote_apc(sender, owner) else { return Ok(false) };
        a.player.receive_mastery_object(body, seat as u8, now)
    }

    /// 1Ah 追加斩击以已存在的物件定位职业实例，仍需校验本体登记的目标和延时。
    pub fn receive_apc_dual(&mut self, sender: u16, p: dnf_protocol::peer::DualSwordHitPacket) -> bool {
        let Some(owner) = self.apcs.iter().find(|a| a.owns(p.identity)).map(Apc::identity) else { return false };
        self.remote_apc(sender, owner).is_some_and(|a| !a.unsummoning() && a.player.receive_dual_hit(p))
    }

    /// 螺旋彗星落的被抓目标数量可变。APC 判定与定长创建保持相同控制席和注销检查。
    pub fn receive_apc_spire(&mut self,sender:u16,p:&StationaryObjectPacket<0>,data:&[u8])->Result<bool>{
        let Some(seat)=self.roster.members.iter().position(|s|*s==Some(sender)) else{return Ok(false)};
        let Some(owner)=p.owner else{return Ok(false)};
        if !self.permits_apc_creation(sender,owner,p.identity,p.index){return Ok(false);}
        let Some(a)=self.remote_apc(sender,owner) else{return Ok(false)};
        a.player.receive_spire(p,data,seat as u8)
    }

    /// 15 技能物件先核对 APC 的控制者，再交由本人已学习的技能解析。
    pub fn receive_apc_skill_object<const N: usize>(&mut self,sender:u16,now:i32,p:StationaryObjectPacket<N>)->Result<bool>{
        let Some(seat)=self.roster.members.iter().position(|s|*s==Some(sender)) else{return Ok(false)};
        let Some(owner)=p.owner else{return Ok(false)};
        if !self.permits_apc_creation(sender,owner,p.identity,p.index) {return Ok(false);}
        let Some(a)=self.remote_apc(sender,owner) else{return Ok(false)};
        a.player.receive_skill_object(p,seat as u8,now)
    }

    /// 94500B 的金刚碎两次定点创建先检查 APC 控制者，再由主动技能核验附加参数。
    pub fn receive_apc_earth_break(&mut self, sender: u16, p: StationaryObjectPacket<9>) -> Result<bool> {
        let Some(owner) = p.owner else { return Ok(false) };
        if !self.permits_apc_creation(sender, owner, p.identity, p.index) {
            return Ok(false);
        }
        let Some(seat) = self.roster.members.iter().position(|s| *s == Some(sender)) else { return Ok(false) };
        let Some(a) = self.remote_apc(sender, owner) else { return Ok(false) };
        a.player.receive_earth_break(p, seat as u8)
    }

    /// 94500B 的雷龙子节将头部反查到实际 APC，再执行同一套控制席位和 AIC 许可检查。
    pub fn receive_apc_nen(&mut self,sender:u16,body:&[u8])->Result<bool>{
        let h=dnf_protocol::peer::PassiveObjectHeader::decode(body)?;
        let Some(mut owner)=h.owner else{return Ok(false)};
        if matches!(h.index,21042|21043){
            let Some(a)=self.apcs.iter().find(|a|a.master==Some(sender) && a.player.objects.instances.iter().any(|o|o.peer_id==Some(owner) && o.definition.index==21041 && !o.dead))else{return Ok(false)};
            owner=a.identity();
        }
        if h.moving || !self.permits_apc_creation(sender,owner,h.identity,h.index){return Ok(false);}
        let Some(seat)=self.roster.members.iter().position(|s|*s==Some(sender)) else{return Ok(false)};
        let Some(a)=self.remote_apc(sender,owner) else{return Ok(false)};
        a.player.receive_nen_object(body,seat as u8)
    }
    /// 944CEE 与角色相同，APC 还须通过控制席、对象编号与 AIC 许可表。职业再核对完整的 15h。
    fn receive_apc_skill_body(&mut self, sender: u16, body: &[u8],
        h: dnf_protocol::peer::PassiveObjectHeader,
        receive: impl FnOnce(&mut PlayerCharacter, &[u8], u8) -> Result<bool>) -> Result<bool> {
        let Some(owner) = h.owner else { return Ok(false) };
        if !self.permits_apc_creation(sender, owner, h.identity, h.index) {
            return Ok(false);
        }
        let Some(seat) = self.roster.members.iter().position(|s| *s == Some(sender)) else { return Ok(false) };
        let Some(a) = self.remote_apc(sender, owner) else { return Ok(false) };
        receive(&mut a.player, body, seat as u8)
    }

    /// 6AEB00、6A91F0 的定点攻击遵循共同控制席及 AIC 许可，附加区交给同一职业入口。
    pub fn receive_apc_monk_object(&mut self,sender:u16,body:&[u8],now:i32)->Result<bool>{
        let h=dnf_protocol::peer::PassiveObjectHeader::decode(body)?;
        if h.moving || !matches!(h.index,24007|24008|24025) {return Ok(false);}
        self.receive_apc_skill_body(sender,body,h,|p,body,seat|p.receive_monk_object(body,seat,now))
    }

    /// 94500B 符咒和式神的父级使用实际施放的 APC，派生件从该 APC 已登记的对象取得。
    pub fn receive_apc_priest_field(&mut self,sender:u16,body:&[u8],now:i32)->Result<bool>{
        let h=dnf_protocol::peer::PassiveObjectHeader::decode(body)?;
        if !h.moving && matches!(h.index,24010|24011|24019|24020) {
            return self.receive_apc_skill_body(sender,body,h,|p,body,seat|p.receive_priest_field(body,seat,now));
        }
        let Some(seat)=self.roster.members.iter().position(|s|*s==Some(sender)) else{return Ok(false)};
        let Some(id)=self.apcs.iter().find(|a|a.player.objects.instances.iter()
            .any(|o|o.peer_id.is_some()&&o.peer_id==h.owner)
            || h.owner.is_some_and(|id|h.index==24013&&a.player.objects.has_warning_owner(id)))
            .and_then(|a|a.player.runtime.network_identity) else{return Ok(false)};
        let Some(apc)=self.remote_apc(sender,id) else{return Ok(false)};
        if h.moving{apc.player.receive_baekho(body,seat as u8,now)}
        else{apc.player.receive_priest_field(body,seat as u8,now)}
    }

    /// 94500B 先验证实际控制席和 AIC 限制，再交由空投或工厂解析完整附加区。
    pub fn receive_apc_air(&mut self,sender:u16,body:&[u8],now:i32)->Result<bool>{
        let h=dnf_protocol::peer::PassiveObjectHeader::decode(body)?;
        if h.moving || !matches!(h.index,22223|22255) {return Ok(false);}
        self.receive_apc_skill_body(sender,body,h,|p,body,seat|p.receive_mechanic_air(body,seat,now))
    }

    /// 94500B 的管理对象与子件均归属实际施法者。AIC 25618 的第一快捷栏由 APC 本人使用。
    pub fn receive_apc_gseries(&mut self, sender: u16, body: &[u8], now: i32) -> Result<bool> {
        let h = dnf_protocol::peer::PassiveObjectHeader::decode(body)?;
        if h.moving || !matches!(h.index, 22247 | 22249..=22252) {
            return Ok(false);
        }
        self.receive_apc_skill_body(sender, body, h, |player, payload, seat| {
            player.receive_gseries_stationary(payload, seat, now)
        })
    }

    /// 22270 从角色的定点创建入口校验附加区和当前觉醒阶段。
    pub fn receive_apc_ancient_trigger(&mut self, sender: u16, body: &[u8]) -> Result<bool> {
        let h = dnf_protocol::peer::PassiveObjectHeader::decode(body)?;
        if h.moving || h.index != 22270 { return Ok(false) }
        self.receive_apc_skill_body(sender, body, h, PlayerCharacter::receive_ancient_trigger)
    }

    /// 70FC1D、683F56 的母子弹与 717EEF 的预警均按实际创建者读取职业和发射快照。
    pub fn receive_apc_launcher_bomb(&mut self, sender: u16, body: &[u8]) -> Result<bool> {
        let h = dnf_protocol::peer::PassiveObjectHeader::decode(body)?;
        self.receive_apc_skill_body(sender, body, h, PlayerCharacter::receive_launcher_bomb)
    }

    /// 6B2520 的通知以胜利之矛身份为来源。只查询消息所属席位尚存的 APC，接收端不再次公布。
    pub fn receive_apc_spear(&mut self, sender: u16,
        packet: dnf_protocol::peer::SkillEffectPacket<8>) -> bool {
        if sender == self.roster.local || !self.roster.members.iter().position(|s| *s == Some(sender))
            .is_some_and(|seat| packet.identity[0] == passive_network(seat as u8)) { return false; }
        self.apcs.iter_mut()
            .filter(|a| a.master == Some(sender) && !a.acknowledged && !a.unsummoning() && !IsMyControlObject(&a.player.runtime))
            .flat_map(|a| a.player.objects.instances.iter_mut())
            .find(|o| !o.dead && o.definition.index == 24022 && o.peer_id == Some(packet.identity))
            .is_some_and(|o| o.receive_spear_target(packet))
    }

    /// 667C20 的通知以球体身份为来源。只查询消息所属席位尚存的 APC，接收端不再次公布。
    pub fn receive_apc_extruder(&mut self, sender: u16,
        packet: dnf_protocol::peer::SkillEffectPacket<4>) -> bool {
        if sender == self.roster.local || !self.roster.members.iter().position(|s| *s == Some(sender))
            .is_some_and(|seat| packet.identity[0] == passive_network(seat as u8)) { return false; }
        self.apcs.iter_mut()
            .filter(|a| a.master == Some(sender) && !a.acknowledged && !a.unsummoning() && !IsMyControlObject(&a.player.runtime))
            .flat_map(|a| a.player.objects.instances.iter_mut())
            .find(|o| !o.dead && o.definition.index == 22237 && o.peer_id == Some(packet.identity))
            .is_some_and(|o| o.receive_extruder_target(packet))
    }

    /// 945CFC 的同号 0 通知先定位远端 APC 所有的 22270，其他设备继续由各自消费者处理。
    pub fn receive_apc_ancient_effect(&mut self, sender: u16,
        packet: dnf_protocol::peer::SkillEffectPacket<0>) -> Result<bool> {
        if sender == self.roster.local || !self.roster.members.iter().position(|s| *s == Some(sender))
            .is_some_and(|seat| packet.identity[0] == passive_network(seat as u8)) { return Ok(false); }
        let Some(a) = self.apcs.iter_mut().find(|a| a.master == Some(sender) && !a.acknowledged && !a.unsummoning()
            && a.player.objects.instances.iter().any(|o| !o.dead && o.definition.index == 22270
                && o.peer_id == Some(packet.identity))) else { return Ok(false) };
        a.player.receive_ancient_effect(packet)
    }

    /// 6B0B95、6B0C12 按创建物件的网络域校验控制者，再按 APC 实例查找式神。
    pub fn receive_apc_shikigami(&mut self, sender:u16, p:dnf_protocol::peer::SkillEffectPacket<1>, now:i32)->Result<bool>{
        if sender==self.roster.local || !self.roster.members.iter().position(|id|*id==Some(sender))
            .is_some_and(|seat| p.identity[0]==dnf_protocol::peer::passive_network(seat as u8)) {return Ok(false);}
        for a in self.apcs.iter_mut().filter(|a|a.master==Some(sender)&&!a.acknowledged&&!a.unsummoning()) {
            if a.player.objects.receive_shikigami(p,now)? {return Ok(true);}
        }
        Ok(false)
    }

    /// 73EA0A、73EA26 可分别绑定 APC 和它的炉体，控制者必须与该 APC 的当前席位一致。
    pub fn receive_apc_device_effect(&mut self,sender:u16,id:[u16;2],body:&[u8])->Result<bool>{
        if sender==self.roster.local||!self.roster.members.contains(&Some(sender)){return Ok(false)}
        let Some(a)=self.apcs.iter_mut().find(|a|a.master==Some(sender)&&!a.acknowledged&&!a.unsummoning()&&
            (a.identity()==id||a.player.objects.instances.iter().any(|o|!o.dead&&matches!(o.definition.index,23047|23054|23056|23062|23063|23065)&&o.peer_id==Some(id))))else{return Ok(false)};
        a.player.receive_device_effect(body)
    }

    /// 94500B 的法师原生对象先核验控制席位及 AIC 限制，再由当前职业读取自己的固定宽度。
    pub fn receive_apc_mage_stationary(&mut self,sender:u16,body:&[u8],now:i32)->Result<bool> {
        let header=dnf_protocol::peer::PassiveObjectHeader::decode(body)?;
        let Some(owner)=header.owner else{return Ok(false)};
        if !header.moving && matches!(header.index,23022|23042|23044|23045|23057..=23061) {
            let Some(seat)=self.roster.members.iter().position(|s|*s==Some(sender)) else{return Ok(false)};
            let Some(a)=self.apcs.iter_mut().find(|a|a.master==Some(sender) && !a.acknowledged &&
                a.player.objects.instances.iter().any(|o|o.peer_id==Some(owner) && !o.dead)) else{return Ok(false)};
            return a.player.receive_mage_stationary_body(body,seat as u8,now);
        }
        if header.moving || !self.permits_apc_creation(sender,owner,header.identity,header.index) {return Ok(false);}
        let Some(seat)=self.roster.members.iter().position(|s|*s==Some(sender)) else{return Ok(false)};
        let Some(a)=self.remote_apc(sender,owner) else{return Ok(false)};
        a.player.receive_mage_stationary_body(body,seat as u8,now)
    }
    /// 4FAA40 的预警与后继分别受当前 APC 控制者约束，不允许借其他角色的声明生成物件。
    pub fn receive_apc_mage_warning(&mut self,sender:u16,p:StationaryObjectPacket<129>,now:i32)->Result<bool> {
        let Some(owner)=p.owner else{return Ok(false)};
        if !self.permits_apc_creation(sender,owner,p.identity,p.index) {return Ok(false);}
        let Some(seat)=self.roster.members.iter().position(|s|*s==Some(sender)) else{return Ok(false)};
        let Some(a)=self.remote_apc(sender,owner) else{return Ok(false)};
        a.player.receive_mage_warning(p,seat as u8,now)
    }
    /// 5E06C6 的 48012 归实际持有者，先查 APC 的场景归属和 AIC 限制，再匹配 23 附加。
    pub fn receive_apc_revenge_warning(&mut self, sender: u16, p: StationaryObjectPacket<41>) -> Result<bool> {
        let Some(owner) = p.owner else { return Ok(false) };
        if !self.permits_apc_creation(sender, owner, p.identity, p.index) { return Ok(false); }
        let Some(seat) = self.roster.members.iter().position(|s| *s == Some(sender)) else { return Ok(false) };
        let Some(a) = self.remote_apc(sender, owner) else { return Ok(false) };
        a.player.receive_revenge_warning(p, seat as u8)
    }
    /// 6CBE6D 的子包必须先命中该 APC 已登记的预警，随后才向派生对象安装真实来源。
    pub fn receive_apc_source_warning_child(&mut self,sender:u16,p:&dnf_protocol::peer::WarningChild,now:i32)->Result<bool> {
        let (owner,id,index)=match p {
            dnf_protocol::peer::WarningChild::Moving(p)=>(p.owner,p.identity,p.index),
            // 6CBEB9 也创建带附加区的定点物件，必须由同一 APC 的已登记预警逐字节核对。
            dnf_protocol::peer::WarningChild::Additional(p,_) => {
                let Some(owner) = p.owner else { return Ok(false) };
                (owner,p.identity,p.index)
            }
            dnf_protocol::peer::WarningChild::Stationary(p)=>(p.owner.unwrap_or([0;2]),p.identity,p.index),
            dnf_protocol::peer::WarningChild::Rasa(p)=>(p.owner.unwrap_or([0;2]),p.identity,p.index),
            dnf_protocol::peer::WarningChild::Tracking(p)=>(p.owner.unwrap_or([0;2]),p.identity,p.index),
        };
        // 6CBE6D 的创建者可能是阵或管理对象，子包仍要通过其原始预警、参数和控制者校验。
        let Some(a)=self.apcs.iter().find(|a|a.identity()==owner||a.player.objects.has_warning_owner(owner)) else{return Ok(false)};
        let caster=a.identity();
        if !self.permits_apc_creation(sender,caster,id,index) {return Ok(false);}
        let Some(a)=self.remote_apc(sender,caster) else{return Ok(false)};
        a.player.receive_source_warning_child(p,now)
    }

    /// 15 的归属和发送端要同时匹配。只接受 AIC 已登记的 OBJ、等级和 PTL 运动。
    pub fn receive_apc_object(
        &mut self,
        pvf: &Archive,
        sender: u16,
        now: i32,
        moving: Option<&PassiveObjectPacket<ParticleMovement>>,
        stationary: Option<&StationaryObjectPacket<0>>,
    ) -> Result<bool> {
        let (owner, id, index, level) = match (moving, stationary) {
            (Some(p), None) if p.secondary == [u16::MAX, 0]
                || crate::jobs::player::PlayerCharacter::fighter_following(p.index, Some(p.owner), p.secondary) => {
                (p.owner, p.identity, p.index, p.parameter)
            }
            (None, Some(p)) if p.owner.is_some() && p.direction.horizontal() => {
                (p.owner.unwrap(), p.identity, p.index, p.parameter)
            }
            _ => return Ok(false),
        };
        if !self.permits_apc_creation(sender, owner, id, index) {
            return Ok(false);
        }
        let Some(seat)=self.roster.members.iter().position(|s|*s==Some(sender)) else{return Ok(false)};
        let Some(a) = self.remote_apc(sender, owner) else { return Ok(false) };
        if let Some(p)=moving {
            // 66F0AA 的 PTL 与 APC 本人刚发出的管理对象 05 相配，只能接收一发。
            if p.index == 22248 {
                return a.player.receive_gseries_moving(p.clone(), seat as u8, now);
            }
            // 70F69D、4FA610 的直射 15。复用玩家的 PTL 严格解码和一次发射资格。
            if p.index == 22203 {
                return a.player.receive_steyr_projectile(p.clone(), seat as u8);
            }
            // 944F0D 的手雷带引信和缩放两个 WORD，复用角色的预期发射记录。
            if crate::jobs::player::PlayerCharacter::napalm_moving(p.index) {return a.player.receive_napalm(p.clone(),seat as u8,now);}
            if crate::jobs::player::PlayerCharacter::grenade_moving(p.index) {
                return a.player.receive_grenade_moving(p.clone(), seat as u8, now);
            }
            if crate::jobs::player::PlayerCharacter::fighter_moving(p.index) {
                return a.player.receive_fighter_moving(p.clone(),seat as u8);
            }
            if p.index == 24022 { return a.player.receive_spear_of_victory(p.clone(), seat as u8); }
            if crate::jobs::mage::moving_spell_object(p.index) {
                return a.player.receive_mage_moving(p.clone(),seat as u8,now);
            }
            if !p.data.is_empty(){return Ok(false);}
        }
        // 喷火器和踏射冲击波先经 APC 控制席校验，动作和伤害再由本人复核。
        if let Some(p) = stationary && matches!(p.index, 22017 | 22201 | 22204 | 22207) {
            return a.player.receive_gunner_stationary(p.clone(), seat as u8);
        }
        if let Some(p)=stationary && crate::jobs::player::PlayerCharacter::fighter_stationary(p.index) {
            return a.player.receive_fighter_stationary(p.clone(),seat as u8);
        }
        // 18h 通知只放行已使用 STK 的一个对应对象。参数与运动路径均取接收端自己的模板。
        if let Some(throw) = &a.party.items.released
            && i32::from(index) == throw.values[0]
            && level == throw.values[1]
            && throw.particle.is_empty() == stationary.is_some()
        {
            let world = &mut a.player.objects;
            if let Some(p) = moving {
                if !world.accept_moving(
                    pvf,
                    p,
                    &throw.particle,
                    Some(Key::Character(owner)),
                    now,
                )? {
                    return Ok(false);
                }
            } else if let Some(p) = stationary {
                // 6B59A9 的喊话冲击波在构造时检查创建者。18 和 15 可能早于第一次场景快照。
                world.stationary_with_binding(
                    ObjectSpawn {
                        definition: ObjectDefinition::load(pvf, index.into())?.into(),
                        level,
                        master: Some(Key::Character(owner)),
                    },
                    p.position.map(i32::from),
                    p.direction.initial_right(),
                    now,
                    Some((id[0], Some(id[1]))),
                )?;
            }
            a.party.items.mastery_target=(throw.style!=0).then_some(id);
            a.party.items.take_projectile();
            return Ok(true);
        }
        for s in a.ai.scripts.creations() {
            let Creation::PassiveObject(name) = &s.kind else {
                continue;
            };
            if s.index != u32::from(index) || s.level != level {
                continue;
            }
            let path = key_particle(pvf, &a.ai.scripts.path, name)?;
            if path.is_empty() != stationary.is_some() {
                continue;
            }
            let world = &mut a.player.objects;
            if let Some(p) = moving {
                if world.accept_moving(pvf, p, &path, Some(Key::Character(owner)), now)? {
                    return Ok(true);
                }
            } else if let Some(p) = stationary {
                // 944CEE 已核对 KEY 的 15h 创建者。首次场景快照前到达也要保留 +528，
                // 否则 4C034B 的 +2B8 在受击控制席无法追溯到这名 APC。
                world.stationary_with_binding(
                    ObjectSpawn {
                        definition: ObjectDefinition::load(pvf, s.index)?.into(),
                        level,
                        master: Some(Key::Character(owner)),
                    },
                    p.position.map(i32::from),
                    p.direction.initial_right(),
                    now,
                    Some((id[0], Some(id[1]))),
                )?;
                return Ok(true);
            }
        }
        Ok(false)
    }
}
