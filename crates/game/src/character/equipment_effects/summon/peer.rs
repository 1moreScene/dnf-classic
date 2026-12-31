//! 普通召唤的创建者、控制席位和对象号。召唤阵和实际召唤物分别占用编号。
use crate::global::object::{GetDirection, IsMyControlObject};
use super::*;
use crate::passive_object::ObjectWorld;
use anyhow::ensure;
use dnf_protocol::{nudp::PeerMessage, peer::*};
type Identity = [u16; 2];

#[derive(Clone, Copy, Debug)]
pub(super) struct Link {
    pub(super) remote: bool,
    net: u16,
    source: Identity,
    circle: Option<Identity>,
    has_circle: bool,
    item_levels: Option<[i32;2]>,
    options: SummonOptions,
    jump: Option<JumpOut>,
    stat: i16,
    start: [i16; 3],
    right: bool,
}

impl Summon {
    /// 4FAD0B 在原技能没有召唤攻击参数时也取角色两项主属性的较大值。
    pub(crate) fn refresh_inherited(&mut self,stats:[i32;4]){
        if let Some(l)=&mut self.link{l.stat=stats[0].max(stats[1]) as i16;}
    }
    /// 6BE24C 在阵真正交付时才由当前角色读取属性。保留阵内的原技能等级及持续时间。
    pub(crate) fn refresh_skill_delivery(&mut self, stats: [i32;4], parameters: [i32;17]) {
        self.refresh_inherited(stats);
        if self.link.is_some() {
            self.skill_parameters = Some(parameters);
        }
    }

    /// 550C45 移交的是已入战的主体。旧阵、等待指令和原房目标在原世界注销。
    pub(crate) fn enter_room(&mut self, id: Identity, position: [i32; 3]) {
        self.network = Some(id);
        self.position = position;
        self.circle.clear();
        self.door = Default::default();
        self.circle_effect = 0;
        self.pending_commands.clear();
        self.ai_target = None;
        if let Some(l) = &mut self.link {
            l.circle = None;
            l.has_circle = false;
        }
    }

    /// 46DF55 的来源是角色本体。单人也保留属性、阵和实际编号，只有组队时才转发。
    pub fn bind_equipment(
        &mut self, net: u16, remote: bool, options: SummonOptions, stats: [i32; 2],
    ) -> Result<()> {
        self.bind_summon(net, remote, self.owner, options, stats, None)?;
        self.equipment = true;
        Ok(())
    }

    /// 6BE180 和 ACT 共用已交付的 16、2E。远端先经 receive_creation 核对直接来源和原始参数。
    pub(crate) fn battle_creation(&self) -> Result<Option<SummonActorPacket>> {
        if self.in_battle || self.waiting.is_none() {
            return Ok(None);
        }
        match (self.link, self.network) {
            (Some(link), Some(id)) => Ok(Some(self.notification(link, id)?)),
            _ => Ok(None),
        }
    }
    /// 只给已回放的命令登记一次接收机会，不重跑原触发器的随机选择。
    pub fn expect_command(&mut self, source: Identity, command: SummonCommand) {
        self.pending_commands.push((source, command));
    }
    /// 46DF55、AEBD44。登记控制权后，受控端必须等待 0x16 或 0x2E 才能进入待机。
    pub fn bind_summon(
        &mut self,
        net: u16,
        remote: bool,
        source: Identity,
        options: SummonOptions,
        stats: [i32; 2],
        jump: Option<JumpOut>,
    ) -> Result<()> {
        ensure!(
            self.link.is_none() && self.network.is_none() && self.duration == options.duration,
            "invalid summon registration"
        );
        ensure!(
            self.kind == Kind::Monster || jump.is_none(),
            "APC does not use monster jump data"
        );
        let [strength, intelligence] = stats;
        let stat = if self.kind == Kind::Monster {
            strength.max(intelligence)
        } else {
            intelligence
        };
        self.link = Some(Link {
            net,
            remote,
            source,
            options,
            jump,
            stat: stat as i16,
            circle: None,
            has_circle: !self.circle.is_empty(),
            item_levels: None,
            start: self.position.map(|v| v as i16),
            right: self.right,
        });
        if remote {
            self.waiting = None;
            self.expires = None;
        }
        Ok(())
    }
    /// 召唤阵已经交给对应控制端且未到离场时刻时才绘制。
    pub fn visible_circle(&self) -> bool {
        self.link.is_none_or(|l| !l.remote || l.circle.is_some())
    }
    /// 15h 独立于怪物的网络编号，同一扇门的声音按此身份分组。
    pub fn circle_identity(&self) -> Option<Identity> {
        self.link.and_then(|l| l.circle)
    }
    /// 43ED20 的直接创建者与控制角色可以属于不同的对象种类。
    pub fn summoner(&self) -> Identity {
        self.link.map_or(self.owner, |l| l.source)
    }
    /// 6BE24C 重新取得阵的创建者。创建包保留原始坐标，即使下一帧已经跳出。
    fn notification(&self, l: Link, id: Identity) -> Result<SummonActorPacket> {
        Ok(SummonActorPacket {
            source: l.source,
            identity: id,
            index: self.index.try_into()?,
            team: self.team as u16,
            level: self.level as u8,
            right: l.right,
            position: self.delivery_position(l.start),
            stat: l.stat,
            options: l.options,
            actor: match self.kind {
                Kind::Monster => SummonActor::Monster(l.jump.map(|v| v.encode())),
                Kind::Apc => SummonActor::Apc,
            },
        })
    }
    /// 4FAC35 的普通阵不使用额外偏移，阵编号在召唤物生成后继续保留到动画结束。
    fn circle_data(&self, l: Link) -> Result<SummonCircleData> {
        Ok(SummonCircleData {
            index: self.index.try_into()?,
            team: self.team as u16,
            level: self.level as u8,
            options: l.options,
        })
    }
    /// 已提交的两种身份均参与其他对象的分配与重复包检查。
    fn occupied(&self) -> impl Iterator<Item = Identity> {
        [self.network, self.link.and_then(|l| l.circle)]
            .into_iter()
            .flatten()
    }
}

impl Summons {
    /// 47D390、47D540 共用五列声明。只有控制者抽等级，接收方从 15h 获取实际等级。
    pub fn from_item(
        &mut self, pvf: &Archive, r: &mut crate::character::runtime::CharacterRuntime,
        rule: dnf_pvf::equipment::ItemSummon, owner: Identity, source: Identity,
        seat: u8, team: i32, now: i32,
    ) -> Result<()> {
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        let mut target = r.position();
        target[0] += if right {75} else {-75};
        let [low,high] = rule.levels(i32::from(r.level));
        let level = if IsMyControlObject(r) && rule.levels != [-1; 2] {
            crate::random::interpolate_range(low as f32, high as f32, (r.damage.random_value()%99) as i32,100) as i32
        } else { low };
        let kind = if rule.apc {Kind::Apc} else {Kind::Monster};
        let req = SummonRequest { owner, target, right, kind, index: rule.index, level, limit:0, duration:rule.duration };
        let stats = r.attributes.primary_stats()?;
        if self.create_at(pvf, req, now, team, true)? {
            let s = self.0.last_mut().context("missing item summon")?;
            s.bind_summon(
                passive_network(seat),
                !IsMyControlObject(r),
                source,
                SummonOptions::equipment(rule.duration),
                [stats[0], stats[1]],
                None,
            )?;
            s.equipment = owner == source;
            if let Some(link) = &mut s.link { link.item_levels = Some([low,high]); }
        }
        Ok(())
    }

    /// 用归属和来源识别等待 0x16 的装备或 ACT 召唤，其他报文交给房间战斗处理。
    pub fn expects_creation(&self, owner: Identity, source: Identity) -> bool {
        self.0.iter().any(|s| {
            s.owner == owner
                && s.network.is_none()
                && s.link.is_some_and(|l| l.remote && l.source == source)
        })
    }
    /// 召唤阵和已生成的对象都持有自己的完整网络标识。
    pub fn occupied(&self, identity: Identity) -> bool {
        self.0
            .iter()
            .flat_map(Summon::occupied)
            .any(|id| id == identity)
    }
    /// 4F90D0 按控制者对象号核对归属，校验已登记的命令及其全部参数。
    pub fn receive_command(
        &mut self,
        pvf: &Archive,
        source: Identity,
        p: SummonCommandPacket,
        now: i32,
    ) -> Result<bool> {
        let Some(s) = self.0.iter_mut().find(|s| {
            s.network == Some(p.target) && s.owner[1] == p.controller && s.kind == Kind::Monster
        }) else {
            return Ok(false);
        };
        let Some(i) = s
            .pending_commands
            .iter()
            .position(|v| *v == (source, p.command))
        else {
            return Ok(false);
        };
        s.pending_commands.remove(i);
        s.apply_command(pvf, p.command, now)
    }

    /// 51E7F0 先取公共随机值再顺序避开已占用对象号。APC 还要排除所有角色对象号。
    pub fn publish(
        &mut self,
        world: &mut ObjectWorld,
        actors: &[Identity],
        now: i32,
    ) -> Result<Vec<PeerMessage>> {
        let mut out = Vec::new();
        world.reserve_summons(
            self.0
                .iter()
                .flat_map(Summon::occupied)
                .chain(actors.iter().copied()),
        );
        for s in &mut self.0 {
            let Some(mut l) = s.link else { continue };
            if l.remote {
                continue;
            }
            if l.has_circle && l.circle.is_none() && s.network.is_none() {
                let data = s.circle_data(l)?.encode_with_effect(s.circle_effect);
                let identity = world.allocate_summon(l.net, now)?;
                out.push(
                    StationaryObjectPacket {
                        owner: Some(l.source),
                        identity,
                        index: SUMMON_CIRCLE,
                        parameter: 0,
                        position: l.start,
                        direction: l.right.into(),
                        data,
                    }
                    .message(),
                );
                l.circle = Some(identity);
                s.link = Some(l);
            }
            if s.network.is_none() && s.waiting.is_some() {
                let net = if s.kind == Kind::Apc {
                    APC_NETWORK
                } else {
                    l.net
                };
                let id = world.allocate_summon(net, now)?;
                out.push(s.notification(l, id)?.message()?);
                s.network = Some(id);
            }
            if let Some(id) = l.circle
                && s.network.is_some()
                && s.circle_finished()
            {
                out.push(DestroyObjectPacket(id).message());
                l.circle = None;
                // 6BE4D3 阵的三个实例一起注销，不能跟随已入战的召唤物持续到寿命结束。
                s.circle.clear();
                s.link = Some(l);
            }
        }
        Ok(out)
    }

    /// 5A9B20 的额外召唤和普通职业召唤共用 4FAB70。先验证整条 15，再加入等待 16 的队列。
    pub fn receive_skill_circle(
        &mut self, pvf: &Archive, mut req: SummonRequest, options: SummonOptions,
        stats: [i32; 2], p: &StationaryObjectPacket<17>, data: SummonCircleData, team: u16, now: i32,
    ) -> Result<bool> {
        let owner = req.owner;
        if p.owner != Some(owner) || self.occupied(p.identity) || !p.direction.horizontal() {
            return Ok(false);
        }
        req.target = p.position.map(i32::from);
        req.right = p.direction.initial_right();
        let mut pending = Self::default();
        if !pending.create_at(pvf, req, now, team.into(), true)? {
            return Ok(false);
        }
        pending.0[0].set_circle_effect(pvf, p.data[0], now)?;
        pending.0[0].bind_equipment(p.identity[0], true, options, stats)?;
        if !pending.receive_circle(owner, p, data)? {
            return Ok(false);
        }
        self.1 = self.1.wrapping_add(1);
        pending.0[0].id = self.1;
        self.0.append(&mut pending.0);
        Ok(true)
    }

    /// 只从已经回放的 0x2D 或 0x33 中找对应的阵，不凭网络编号加载资源。
    pub fn receive_circle(
        &mut self,
        owner: Identity,
        p: &StationaryObjectPacket<17>,
        data: SummonCircleData,
    ) -> Result<bool> {
        if self.occupied(p.identity) {
            return Ok(false);
        }
        for s in &mut self.0 {
            let Some(mut l) = s.link else { continue };
            if l.remote
                && l.net == p.identity[0]
                && l.has_circle
                && l.circle.is_none()
                && s.owner == owner
                && s.network.is_none()
                && p.owner == Some(l.source)
                && p.index == SUMMON_CIRCLE
                && p.parameter == 0
                && p.data == data.encode_with_effect(s.circle_effect)
                && (l.item_levels.is_some() || p.direction == l.right.into())
                && p.identity != l.source
            {
                let mut expected = s.circle_data(l)?;
                if let Some([low,high]) = l.item_levels {
                    if !p.direction.horizontal() || !(low..=high).contains(&i32::from(data.level)) {continue;}
                    expected.level = data.level;
                    l.right = p.direction.initial_right();
                }
                if expected != data {continue;}
                s.level = i32::from(data.level);
                s.right = l.right;
                l.circle = Some(p.identity);
                l.start = p.position;
                s.position = p.position.map(i32::from);
                s.link = Some(l);
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// 945831、945852、945324 安装控制权。只接已有候选，不允许一个对象号产生第二个实例。
    pub fn receive_creation(
        &mut self,
        pvf: &Archive,
        owner: Identity,
        p: SummonActorPacket,
        now: i32,
    ) -> Result<bool> {
        if self.occupied(p.identity) {
            return Ok(false);
        }
        for s in &mut self.0 {
            let Some(l) = s.link else { continue };
            let net = if s.kind == Kind::Apc {
                APC_NETWORK
            } else {
                l.net
            };
            if !l.remote
                || s.owner != owner
                || s.network.is_some()
                || p.identity[0] != net
                || l.has_circle != l.circle.is_some()
            {
                continue;
            }
            let mut expected = s.notification(l, p.identity)?;
            // 无阵的生成点取控制端坐标，带阵的必须仍是刚才登记的坐标。
            if !l.has_circle {
                expected.position = p.position;
            }
            if p != expected {
                continue;
            }
            // 战斗安装会从 Link 重建通知，须保留控制端送来的原始生成点。
            if !l.has_circle {
                s.link = Some(Link { start: p.position, ..l });
                s.position = p.position.map(i32::from);
            }
            s.last = now;
            s.stand(now)?;
            if let SummonActor::Monster(Some(bytes)) = p.actor {
                let jump = JumpOut::decode(&bytes)?;
                if let Err(e) = s.jump_out(pvf, jump, now) {
                    s.waiting = None;
                    return Err(e);
                }
            }
            s.network = Some(p.identity);
            s.expires = (s.duration > 0).then_some(now.wrapping_add(s.duration));
            return Ok(true);
        }
        Ok(false)
    }

    /// 6BE4D3 的离场只结束阵，不能误删已生成的怪物。
    pub fn remove_circle(&mut self, owner: Identity, id: Identity) -> bool {
        for s in &mut self.0 {
            if s.owner == owner
                && let Some(l) = &mut s.link
                && l.remote
                && l.circle == Some(id)
                && s.network.is_some()
            {
                l.circle = None;
                s.circle.clear();
                return true;
            }
        }
        false
    }
}
