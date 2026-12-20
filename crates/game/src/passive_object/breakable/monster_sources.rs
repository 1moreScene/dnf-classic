//! 629670、62F570 通过地图实例召唤普通怪物。独立于破坏时释放的 MAP 箱内怪物。
use super::*;
use dnf_protocol::peer::{MAP_OBJECT_NETWORK, SummonMonster, SummonPacket};

#[derive(Default)]
pub(super) struct Source {
    last: i32,
    issued: u8,
}

struct Settings {
    monsters: &'static [u16],
    interval: i32,
    limit: u8,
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

    /// 62968E 和 62F58E 在更新时间后检查控制权，非控制端不抽怪物、不取号和不发送。
    pub(crate) fn next_map_summon(
        &mut self,
        now: i32,
        basis: i32,
        active: impl FnOnce(Identity) -> usize,
    ) -> Result<Option<SummonPacket>> {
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

    /// 945597 的 16 必须指向在场来源。用产生该包的同一组数据核对，不接受改队伍、等级或位移。
    pub(crate) fn accepts_map_summon(&self, p: &SummonPacket, basis: i32) -> Result<bool> {
        let Some(s) = settings(self.definition.index) else { return Ok(false); };
        let [row] = p.monsters.as_slice() else { return Ok(false); };
        Ok(!self.dead && self.peer_id == Some(p.source)
            && self.stage.summons.issued < s.limit
            && s.monsters.contains(&row.index)
            && *p == self.monster_packet(row.index, basis.try_into()?, row.identity)?)
    }

    /// 6298E0、62F7C0 在 +164 收到刚创建的 211h 实例。+95C 只有发起方写入。
    pub(crate) fn register_map_summon(&mut self, passage: &mut crate::world::ObjectPassList) {
        self.stage.summons.issued += 1;
        if !self.remote {
            self.passage.allow(passage);
        }
    }
}
