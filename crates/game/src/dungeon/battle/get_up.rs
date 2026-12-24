//! 50F1C5 → +5F4：受伤转起身回调，500A60 与 86EAB0 共用 4FA3A0 创建链。
use super::*;
use crate::passive_object::ObjectDefinition;
use dnf_protocol::peer::{StationaryObjectPacket, passive_network};
mod factory;

/// 原工厂先决定虚方法，再检查地图角色。其他覆盖方法不能按默认领主兼容。
pub(super) fn definition(pvf: &Archive, index: u16, role: u8) -> Result<Option<Arc<ObjectDefinition>>> {
    factory::enabled(index, role)
        .then(|| ObjectDefinition::load(pvf, 30022).map(Arc::new))
        .transpose()
}

impl Monster {
    /// 4A8E70 和角色门先于随机抽取；接收端只消费控制端的 15，不再掷一次概率。
    pub(super) fn flush_get_up(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        now: i32,
    ) -> Result<()> {
        if !std::mem::take(&mut self.pending_get_up) || !party.controller {
            return Ok(());
        }
        let Some(def) = self.data.get_up.clone() else { return Ok(()) };
        if player.runtime.damage.random_value() % 100 >= 30 { return Ok(()) }
        let [x, y, _] = self.position();
        // 500B0B/86EB19 最后参数为零；CNFlyBombSub 使用该创建参数作为实例伤害。
        self.objects.install_native_scene(self.identity(), self.objects.snapshot());
        self.native_stationary(player, party, now, self.identity(), def,
            [x, y, 0], self.right.into(), 0, false)?;
        Ok(())
    }
}

impl Battle {
    /// 944CEE 接收控制端的静止创建。15 可以先于本帧 05 抵达，不能用滞后的状态或位置拒收。
    /// 线上不携带回调编号和随机结果，只能核对原工厂资格、创建参数、控制权及唯一身份。
    pub fn receive_get_up(
        &mut self,
        sender: u16,
        p: &StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<Option<bool>> {
        if p.index != 30022 { return Ok(None) }
        let Some(owner) = p.owner else { return Ok(Some(false)) };
        let Some(seat) = self.roster.members.iter().position(|v| *v == Some(sender)) else {
            return Ok(Some(false));
        };
        if sender == self.local_actor() || p.identity[0] != passive_network(seat as u8)
            || p.identity[1] == u16::MAX || self.has_object(p.identity)
            || p.parameter != 0 || !p.direction.horizontal() || p.position[2] != 0
        { return Ok(Some(false)) }
        let Some(m) = self.monsters.iter_mut().find(|m| m.identity() == owner
            && m.master() == Some(sender) && !m.acknowledged) else { return Ok(Some(false)) };
        let Some(def) = m.data.get_up.clone() else { return Ok(Some(false)) };
        let attack = m.attack_values();
        m.objects.install_native_scene(owner, m.objects.snapshot());
        let remote = std::mem::replace(&mut m.objects.remote, true);
        let result = m.objects.create_at_level(def, p.position.map(f32::from), p.direction.initial_right(), now, 0);
        m.objects.remote = remote;
        result?;
        let o = m.objects.instances.last_mut().context("missing get-up object")?;
        o.receive_projectile(p.identity);
        o.inherit_monster(&attack);
        Ok(Some(true))
    }
}
