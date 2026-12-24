//! CNSealStone 的计时、同队 CNSpirit 数量限制和退出施法回调。
use super::*;
use dnf_protocol::peer::{SummonMonster, SummonPacket};

pub(super) struct Parameters {
    interval: i32,
    limit: usize,
}

impl Parameters {
    /// 7C21E0 安装 E621C4。87DCD1、87DD3D 按下标 1、0 分别读上限和间隔。
    pub(super) fn load(id: u16, mob: &Doc) -> Result<Option<Self>> {
        if id != 50097 {
            return Ok(None);
        }
        let [interval, limit] = mob
            .last("[int data]")
            .context("missing CNSealStone parameters")?
            .numbers()?;
        Ok(Some(Self {
            interval,
            limit: limit.try_into()?,
        }))
    }
}

/// 87DACA 动态转换到 CNSpirit。按 7C22C0 构造链到 E3162C 的登记编号识别派生类。
fn spirit(index: u16) -> bool {
    native_rtti::spirit(index)
}

impl Monster {
    /// 87D9D2 的初值为零。87DCB4 严格越过时限才检查，同队满额仍安排下一次。
    pub(super) fn advance_seal(&mut self, party: &PartyFrame<'_>, now: i32) -> Result<()> {
        let Some(p) = &self.data.seal else {
            return Ok(());
        };
        if now.wrapping_sub(self.next_attack) <= 0 {
            return Ok(());
        }
        self.next_attack = now.wrapping_add(p.interval);
        let count = party
            .before
            .iter()
            .chain(party.after)
            .filter(|m| !m.acknowledged && spirit(m.info.monster_index) && m.team() == self.team())
            .count();
        if count < p.limit
            && let Some(i) = self.data.attack_slot(0)
        {
            self.switch(State::Attack(i), now)?;
        }
        Ok(())
    }

    /// 87DDD8…87DE79 使用正 X 偏移，不随朝向翻转。控制端先判通行再抽取四种精灵之一。
    pub(super) fn seal_packet(
        &self,
        map: &CNRDMap,
        player: &mut PlayerCharacter,
    ) -> Result<Option<SummonPacket>> {
        let mut foot = self.footprint();
        foot.position[0] += 30;
        foot.position[2] = 0;
        if !map.can_place_instance(&foot, self.data.floating_height, &[], &self.passage) {
            return Ok(None);
        }
        let kind = 600 + (player.runtime.damage.random_value() % 4) as u16;
        Ok(Some(self.spirit_packet(kind, [u16::MAX; 2])?))
    }

    /// 4FAB95 的普通模式不携带 ACT 七字节参数，来源和控制者仍分开登记。
    fn spirit_packet(&self, index: u16, identity: [u16; 2]) -> Result<SummonPacket> {
        let [x, y, _] = self.position();
        Ok(SummonPacket {
            channel: false,
            source: self.identity(),
            inherited: self.inheritance(),
            team: self.team(),
            monsters: vec![SummonMonster {
                index,
                level: self.info.monster_level,
                identity,
                direction: self.right.into(),
                position: [(x + 30).try_into()?, y.try_into()?, 0],
                action: 0,
                data: vec![],
                parameters: None,
                factory_argument: 0,
                field_2d50: 0,
            }],
        })
    }

    /// 接收端按相同模板复核位置与精灵编号，不重抽随机数。
    pub(super) fn permits_seal(&self, p: &SummonPacket) -> bool {
        let [m] = p.monsters.as_slice() else {
            return false;
        };
        (600..=603).contains(&m.index)
            && self
                .spirit_packet(m.index, m.identity)
                .is_ok_and(|v| v == *p)
    }
}
