//! 7B1700 通过 48024 交付的怪物召唤，出生位置、继承和收包核对共用。
use super::*;

impl Monster {
    /// 7B17D1 传入非空七字节块，三个标志为零，鼠群持续时间取来源 D5，沿用完整法阵和 16h。
    fn circle_summon(
        &self,
        basis: i32,
        index: u16,
        position: [i32; 3],
        right: bool,
    ) -> crate::action::SpawnSummon {
        crate::action::SpawnSummon {
            index: index.into(),
            level: basis,
            kind: dnf_pvf::summon::Kind::Monster,
            team: self.team().into(),
            duration: self.piper_child_duration(index).unwrap_or_default(),
            circle: true,
            jump: None,
            position,
            right,
        }
    }

    /// 除共享声明外，按同一七字节扩展、朝向和继承资料重建接收的单行 16h。
    pub(super) fn permits_circle_summon(
        &self,
        p: &dnf_protocol::peer::SummonPacket,
        basis: i32,
    ) -> bool {
        let [row] = p.monsters.as_slice() else {
            return false;
        };
        if self.acknowledged || !self.circle_child(row.index, basis) || row.position[2] != 0 {
            return false;
        }
        let child = self.circle_summon(
            basis,
            row.index,
            row.position.map(i32::from),
            row.direction != 0,
        );
        let Ok(mut expected) = last_action::packet(self.identity(), &child) else {
            return false;
        };
        expected.inherited = self.inheritance();
        expected.monsters[0].identity = row.identity;
        *p == expected
    }

    /// 7B1730 的随机偏移开关为零。7B179B 与 7B17B7 在原点各尝试一次 4A6830，失败只终止本组。
    pub(super) fn summon_circle_children(
        &mut self,
        map: &CNRDMap,
        basis: i32,
        children: &[(u16, usize)],
        [x, y, _]: [i32; 3],
        right: bool,
    ) -> bool {
        let mut queued = false;
        for &(index, count) in children {
            for _ in 0..count {
                let Some(point) = self
                    .summon_position(map, [x, y])
                    .or_else(|| self.summon_position(map, [x, y]))
                else {
                    break;
                };
                self.act_summons
                    .push(self.circle_summon(basis, index, point, right));
                queued = true;
            }
        }
        queued
    }

    /// 7B1808…7B1816 沿用队伍、地下城基准等级和方式二。15h 可对应任一组，不能只承认首组。
    pub(super) fn circle_child(&self, id: u16, basis: i32) -> bool {
        self.piper_child_duration(id).is_some() || self.data
            .hakudo
            .as_ref()
            .is_some_and(|p| p.basis == basis && p.child.0 == id && p.child.1 > 0)
            || self.data.rebirth.as_ref().is_some_and(|p| {
                p.basis == basis && p.children.iter().any(|&(i, n)| i == id && n > 0)
            })
    }
}
