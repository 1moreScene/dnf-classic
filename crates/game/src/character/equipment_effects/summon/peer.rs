//! 普通召唤的创建者、控制席位和对象号。召唤阵和实际召唤物分别占用编号。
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
    options: SummonOptions,
    jump: Option<JumpOut>,
    stat: i16,
    start: [i16; 3],
    right: bool,
}

impl Summon {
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
            position: l.start,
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
                let data = s.circle_data(l)?.encode();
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
                && s.circle.get(1).is_some_and(|(_, clock)| clock.finished)
            {
                out.push(DestroyObjectPacket(id).message());
                l.circle = None;
                s.link = Some(l);
            }
        }
        Ok(out)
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
                && p.data == data.encode()
                && s.circle_data(l)? == data
                && p.direction == l.right.into()
                && p.identity != l.source
            {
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
            s.position = p.position.map(i32::from);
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
