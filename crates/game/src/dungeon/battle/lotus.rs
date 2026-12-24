//! 81F94D 落石与增援独立抽取，16h 的落地、控制权和对象号复用公共召唤流程。
use super::*;
use dnf_protocol::peer::{SummonMonster, SummonPacket};

impl Monster {
    /// 81EF10、82CC80 的同队计数包含 251，但 81FB33 创建候选中没有它。
    pub(super) fn starfish_count(&self, party: &PartyFrame<'_>) -> usize {
        party
            .before
            .iter()
            .chain(party.after)
            .filter(|m| {
                !m.acknowledged
                    && (250..=253).contains(&m.info.monster_index)
                    && m.team() == self.team()
            })
            .count()
    }

    /// 81FA84 至 81FC71 每个目标有两次独立机会。81E7C0 在存活且 +3020 为零时拒绝位置查询，
    /// 所以保留倒数至零时的最后一次抽样，+3020 仅在实际 +2DC 调用期间打开。
    pub(super) fn draw_starfish(
        &mut self,
        [x, y, z]: [i32; 3],
        count: usize,
        mut draw: impl FnMut(u32) -> i32,
    ) -> bool {
        if count >= 3 {
            return false;
        }
        let mut fired = false;
        for _ in 0..2 {
            if draw(100) >= 50 {
                continue;
            }
            let height = z + 500 + draw(200);
            let mut point = [x, y, height];
            for _ in 0..=100 {
                point[0] = x + draw(40) - 20;
                point[1] = y + draw(20) - 10;
            }
            let index = [250, 252, 253][draw(3) as usize];
            self.native.starfish.push((index, point));
            fired = true;
        }
        fired
    }

    /// 7A6880(3) 的当前等级减一，普通模式不带出场参数，FFFF 走公共继承值计算。
    pub(super) fn starfish_packet(
        &self,
        index: u16,
        point: [i32; 3],
        identity: [u16; 2],
    ) -> SummonPacket {
        SummonPacket {
            channel: false,
            source: self.identity(),
            inherited: self.inheritance(),
            team: self.team(),
            monsters: vec![SummonMonster {
                index,
                identity,
                action: 0,
                data: Vec::new(),
                direction: self.right.into(),
                level: self.info.monster_level.saturating_sub(1),
                position: point.map(|v| v as i16),
                parameters: None,
                factory_argument: 0,
                field_2d50: 0,
            }],
        }
    }

    /// 控制端抽取结果通过 16h 下发，接收方复核来源、同队、当前招式、编号、等级和出场参数。
    pub(super) fn permits_starfish(&self, p: &SummonPacket) -> bool {
        let [row] = p.monsters.as_slice() else {
            return false;
        };
        self.hp > 0
            && !self.acknowledged
            && matches!(self.state,State::Attack(i) if self.data.skills[i].index==14)
            && matches!(row.index, 250 | 252 | 253)
            && row.position[2] >= 500
            && *p == self.starfish_packet(row.index, row.position.map(i32::from), row.identity)
    }
}

impl Battle {
    /// 6CA3E0 在受体控制端与悬空拘束共用角色的定位、状态九和释放通知。
    pub fn lotus_hold(&self, target: [u16; 2]) -> Option<crate::character::grab::Suspension> {
        self.monsters
            .iter()
            .filter(|m| m.info.monster_index == 3002)
            .flat_map(|m| &m.objects.instances)
            .find_map(|o| o.lotus_hold(target))
    }
}
