//! 629670、62F570 通过地图实例召唤普通怪物。独立于破坏时释放的 MAP 箱内怪物。
use crate::global::animation::GetAnimationFrameIndex;
use super::*;
use dnf_protocol::peer::{MAP_OBJECT_NETWORK, SummonMonster, SummonPacket};

#[derive(Default)]
pub(super) struct Source {
    last: i32,
    pub(super) issued: usize,
    hatch: u8,
    cracked: bool,
    pool: bool,
}

// 630FB9…630FC7 的模板表，控制端每次独立取余。
const HATCHLINGS: [u16; 3] = [250, 252, 253];

struct Settings {
    monsters: &'static [u16],
    interval: i32,
    limit: usize,
}

/// 6297A0 和 62F670 先检查同时在场的两只，再检查累计次数。鱼巢按四项等概率取下标。
fn settings(index: u32) -> Option<Settings> {
    let (monsters, interval, limit): (&[u16], _, _) = match index {
        817 => (&[600], 6000, 4),
        1000 => (&[220, 220, 220, 221], 7500, 5),
        _ => return None,
    };
    Some(Settings { monsters, interval, limit })
}

impl PassiveObject {
    /// 630F9B 等调用 92B830 时传空种子，与其他机关共用带时间的抽样。
    fn hatch_random(&mut self, now: i32) -> u32 {
        crate::random::next_time_random(None, &mut self.random, &mut || now as u32)
    }

    /// 631260 和 631377 共用动作槽 1，重复扣血不得重新计帧或恢复待机。
    pub(super) fn burst_egg(&mut self, now: i32) -> Result<()> {
        if !self.stage.damaged {
            self.switch_map_motion(Some(1), now)?;
            self.stage.returning = false;
            self.stage.damaged = true;
        }
        Ok(())
    }

    /// 6312B0 只在基本动作查询敌人。开始快动作后离开范围也不再暂停。
    pub(super) fn advance_egg(&mut self, now: i32) -> Result<()> {
        if !self.stage.damaged {
            if !self.stage.device.active && self.device_targets(100, 70).next().is_some() {
                self.stage.device.active = true;
                self.stage.device.last = now;
                self.switch_map_motion(Some(0), now)?;
                self.stop_object_loop();
                self.start_object_loop("WRIGGLE_FAST_LOOP");
            }
            if self.stage.device.active && now.wrapping_sub(self.stage.device.last) >= 5000 {
                self.burst_egg(now)?;
            }
            return Ok(());
        }
        let frame = self
            .animation
            .as_ref()
            .and_then(|a| GetAnimationFrameIndex(a))
            .unwrap_or_default();
        if frame >= 6 && !self.stage.summons.cracked {
            self.stage.summons.cracked = true;
            self.class_sound("HATCH_EGG");
            if !self.remote && self.hp.is_some_and(|v| v > 0) {
                self.stage.summons.hatch = (1 + self.hatch_random(now) % 2) as u8;
                self.hp = Some(0);
            }
        }
        // 长帧跨过两个阈值时，先让 16 消费者完成登记，避免先回收来源。
        if frame >= 9 && !self.remote && self.stage.summons.hatch == 0 {
            self.egg_pool();
            self.destroy()?;
        }
        Ok(())
    }

    /// 63146E 的方向 4 经 4FA927 继承本体方向。接收方按 MAP 来源登记一次。
    pub(in crate::passive_object) fn egg_pool(&mut self) {
        if self.kind() == Some(Breakable::StarfishEgg) && !self.stage.summons.pool {
            self.stage.summons.pool = true;
            self.map_child(
                1031,
                0,
                self.position(),
                String::new(),
                self.motion.right.into(),
            );
        }
    }

    /// 631060…6311A7 在原足迹周围试放，首次失败后最多再试一百次，保留最后一次坐标。
    fn hatch_packet(
        &mut self,
        map: &crate::world::CNRDMap,
        basis: i32,
        now: i32,
    ) -> Result<SummonPacket> {
        let [x, y, z] = self.position();
        let mut foot = self.footprint();
        for _ in 0..=100 {
            foot.position = [
                x + (self.hatch_random(now) % 40) as i32 - 20,
                y + (self.hatch_random(now) % 20) as i32 - 10,
                0,
            ];
            if map.can_place_instance(&foot, 0, &[], &self.passage) {
                break;
            }
        }
        let vx = 100 + self.hatch_random(now) % 200;
        let vy = 50 + self.hatch_random(now) % 100;
        let dx = 1 - self.hatch_random(now) % 2;
        let dy = 3 - self.hatch_random(now) % 2;
        let height = 40 + self.hatch_random(now) % 60;
        let index = HATCHLINGS[self.hatch_random(now) as usize % HATCHLINGS.len()];
        let mut packet = self.monster_packet(index, basis.try_into()?, [u16::MAX; 2])?;
        let row = &mut packet.monsters[0];
        row.position = [
            foot.position[0].try_into()?,
            foot.position[1].try_into()?,
            (z + 10).try_into()?,
        ];
        row.action = 1;
        for n in [vx, vy, height] {
            row.data.extend_from_slice(&(n as i16).to_le_bytes());
        }
        row.data.extend_from_slice(&[dx as u8, dy as u8]);
        Ok(packet)
    }

    /// 16 的跳跃参数和位置来自控制端，副本校验同一函数能产生的范围，不重抽随机数。
    fn accepts_hatch(&self, p: &SummonPacket, row: &SummonMonster, basis: i32) -> Result<bool> {
        let [x, y, z] = self.position();
        let [a, b, c] = row.position.map(i32::from);
        if self.dead
            || self.stage.summons.issued >= 2
            || !HATCHLINGS.contains(&row.index)
            || (self.remote && self.stage.summons.issued == 0 && self.hp.is_none_or(|n| n <= 0))
            || !(-20..20).contains(&(a - x))
            || !(-10..10).contains(&(b - y))
            || c != z + 10
            || row.data.len() != 8
            || row.data[6] > 1
            || !(2..=3).contains(&row.data[7])
        {
            return Ok(false);
        }
        let value = |i: usize| i16::from_le_bytes([row.data[i], row.data[i + 1]]);
        let mut expected = self.monster_packet(row.index, basis.try_into()?, row.identity)?;
        expected.monsters[0].position = row.position;
        expected.monsters[0].action = 1;
        expected.monsters[0].data.clone_from(&row.data);
        Ok((100..300).contains(&value(0))
            && (50..150).contains(&value(2))
            && (40..100).contains(&value(4))
            && *p == expected)
    }

    /// 6297F0 的 +958 从对象时钟零开始，62F6C0 则从当前时刻加一次间隔开始。
    pub(super) fn init_monster_source(&mut self, now: i32) {
        if let Some(s) = settings(self.definition.index) {
            self.team = Some(100);
            self.stage.summons.last = if self.definition.index == 1000 {
                now.wrapping_add(s.interval)
            } else {
                now
            };
        }
    }

    /// 4FAB70…4FAF42 的直接召唤，没有召唤阵、跳跃参数和频道生成记录。
    fn monster_packet(&self, index: u16, level: u8, identity: Identity) -> Result<SummonPacket> {
        let [x, y, z] = self.position();
        Ok(SummonPacket {
            channel: false,
            source: self.peer_id.context("missing map source")?,
            inherited: 0,
            team: 100,
            monsters: vec![SummonMonster {
                index,
                level,
                identity,
                direction: self.motion.right.into(),
                position: [x.try_into()?, y.wrapping_add(1).try_into()?, z.try_into()?],
                action: 0,
                data: Vec::new(),
                parameters: None,
                factory_argument: 0,
                field_2d50: 0,
            }],
        })
    }

    /// 62FB80、625870、62154D 的来源各有自己的在场上限。
    pub(crate) fn map_summon_limit(&self) -> usize {
        if self.definition.index==1063{return 1;}
        match self.kind() {
            Some(Breakable::SpiderSpawn)=>3,
            Some(Breakable::SealedGateOfHellDungeon)=>self.definition.document.int_data[14] as usize,
            Some(Breakable::DogPost)=>1,
            Some(Breakable::MobGenerator)=>match self.definition.document.int_data[7] {
                0=>usize::MAX, n=>n as usize,
            },
            _ => 2,
        }
    }

    /// CNMobGenerator 62158C 选择方式二。接收端也必须先有状态二登记的这一批。
    pub(crate) fn generator_wave(&self) -> Option<usize> {
        (self.kind() == Some(Breakable::MobGenerator)).then_some(self.stage.mechanism.pending)
    }

    /// 62FD4E、625941 的 4FAB70 参数按来源构造。接收端使用相同的位置和队伍约束。
    pub(crate) fn mechanism_packet(&self, basis: i32, identity: Identity) -> Result<Option<SummonPacket>> {
        let s = &self.stage.mechanism;
        if s.pending == 0 || self.dead {
            return Ok(None);
        }
        let [x, y, z] = self.position();
        let d = &self.definition.document.int_data;
        let (index, level, team, pos) = match self.kind() {
            Some(Breakable::SpiderSpawn) => {
                let i = self.stage.summons.issued;
                let offset = match (i + s.pending, i) {
                    (3, 0) => [-25, 25],
                    (3, 1) => [0, -25],
                    (3, 2) => [25, 25],
                    (2, 0) => [s.spawn_side, -25],
                    (2, 1) => [s.spawn_side, 25],
                    _ => return Ok(None),
                };
                (430, basis, 100, [x + offset[0], y + offset[1], z])
            }
            Some(Breakable::DogPost)=>(d[2],basis,0,[x+11,y+25,0]),
            Some(Breakable::SealedGateOfHellDungeon)=>(1006,self.level,100,[x,y,z]),
            Some(Breakable::MobGenerator)=>(d[8],d[13+3*s.wave],100,[x+d[9],y+d[10],0]),
            _=>return Ok(None)
        };
        let mut packet = self.monster_packet(index.try_into()?, level.try_into()?, identity)?;
        packet.team = team;
        let [a, b, c] = pos;
        packet.monsters[0].position = [a.try_into()?, b.try_into()?, c.try_into()?];
        if self.kind() == Some(Breakable::DogPost) {
            packet.monsters[0].direction = 1;
        }
        Ok(Some(packet))
    }

    /// 6215D7 更新生成表下标，末项为负一时先保留来源直到最后一个生成包离开发送队列。
    fn finish_wave(&mut self) {
        let s = &mut self.stage.mechanism;
        let d = &self.definition.document.int_data;
        s.pending = 0;
        s.wave += 1;
        let i = 11 + s.wave * 3;
        if d[i] == 0 {
            match d[i + 1] {
                -1 => s.retire = true,
                n if n >= 0 => s.wave = n as usize,
                _ => {}
            }
        }
    }

    /// 62968E 和 62F58E 在更新时间后检查控制权，非控制端不抽怪物、不取号和不发送。
    pub(crate) fn next_map_summon(
        &mut self,
        map: &crate::world::CNRDMap,
        now: i32,
        basis: i32,
        active: impl FnOnce(Identity) -> usize,
    ) -> Result<Option<SummonPacket>> {
        if self.definition.index==1063 && !self.remote { return Ok(self.native_clone_packet([u16::MAX;2])); }
        if self.remote || self.dead {
            return Ok(None);
        }
        if self.stage.mechanism.pending > 0 {
            if self.kind() == Some(Breakable::MobGenerator)
                && active(self.local_identity()) >= self.map_summon_limit()
            {
                self.finish_wave();
                return Ok(None);
            }
            return self.mechanism_packet(basis, [u16::MAX; 2]);
        }
        if self.kind() == Some(Breakable::StarfishEgg)
            && !self.dead
            && !self.remote
            && self.stage.summons.hatch > 0
        {
            return self.hatch_packet(map, basis, now).map(Some);
        }
        let Some(s) = settings(self.definition.index) else { return Ok(None); };
        let Some(id @ [MAP_OBJECT_NETWORK, _]) = self.peer_id else { return Ok(None); };
        let clock = &mut self.stage.summons;
        if self.dead || clock.issued >= s.limit || now.wrapping_sub(clock.last) <= s.interval
            || active(id) >= 2
        {
            return Ok(None);
        }
        clock.last = now;
        if self.remote { return Ok(None); }
        let slot = if s.monsters.len() == 1 { 0 } else {
            self.random.next_value() as usize % s.monsters.len()
        };
        self.monster_packet(s.monsters[slot], basis.try_into()?, [u16::MAX; 2]).map(Some)
    }

    /// 62FB80 两种首只落点不相交，由房主首包确定分支和方向，避免副本角色位置滞后一帧误判。
    fn spider_start(&self, row: &SummonMonster) -> Option<(usize, i32)> {
        if self.dead
            || !self.remote
            || self.kind() != Some(Breakable::SpiderSpawn)
            || self.stage.summons.issued != 0
        {
            return None;
        }
        let [x, y, z] = self.position();
        let [a, b, c] = row.position.map(i32::from);
        match (a - x, b - y, c - z) {
            (-25, 25, 0) => Some((3, -25)),
            (side @ (-25 | 25), -25, 0) => Some((2, side)),
            _ => None,
        }
    }

    /// 945597 的 16 必须指向在场来源。用产生该包的同一组数据核对，不接受改队伍、等级或位移。
    pub(crate) fn accepts_map_summon(&self, p: &SummonPacket, basis: i32) -> Result<bool> {
        let [row] = p.monsters.as_slice() else { return Ok(false); };
        if self.definition.index==1063 {return Ok(self.native_clone_packet(row.identity).as_ref()==Some(p));}
        if self.spider_start(row).is_some() {
            let mut expected = self.monster_packet(430, basis.try_into()?, row.identity)?;
            expected.monsters[0].position = row.position;
            return Ok(expected == *p);
        }
        if let Some(expected) = self.mechanism_packet(basis, row.identity)? {
            return Ok(expected == *p);
        }
        if self.kind() == Some(Breakable::StarfishEgg) {
            return self.accepts_hatch(p, row, basis);
        }
        let Some(s) = settings(self.definition.index) else {
            return Ok(false);
        };
        Ok(!self.dead
            && self.peer_id == Some(p.source)
            && self.stage.summons.issued < s.limit
            && s.monsters.contains(&row.index)
            && *p == self.monster_packet(row.index, basis.try_into()?, row.identity)?)
    }

    /// 6298E0、62F7C0 在 +164 收到刚创建的 211h 实例。+95C 只有发起方写入。
    pub(crate) fn register_map_summon(
        &mut self,
        passage: &mut crate::world::ObjectPassList,
        row: &SummonMonster,
        now: i32,
    ) -> Result<()> {
        if self.definition.index==1063 {self.stage.native.clone=None;self.stage.native.opened=true;self.stage.summons.issued+=1;self.destroy()?;return Ok(());}
        if let Some((count, side)) = self.spider_start(row) {
            self.spider_hatch(count, now)?;
            self.stage.mechanism.started = true;
            self.stage.mechanism.pending = count;
            self.stage.mechanism.spawn_side = side;
        }
        self.stage.summons.issued += 1;
        if self.stage.mechanism.pending > 0 {
            self.stage.mechanism.pending -= 1;
            if self.kind() == Some(Breakable::MobGenerator) && self.stage.mechanism.pending == 0 {
                self.finish_wave();
            }
            return Ok(());
        }
        if self.kind() == Some(Breakable::StarfishEgg) {
            self.stage.summons.hatch = self.stage.summons.hatch.saturating_sub(1);
            self.hp = Some(0);
            return Ok(());
        }
        if !self.remote {
            self.passage.allow(passage);
        }
        Ok(())
    }
}
