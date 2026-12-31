//! 717C0A、718D1A、67C58F、6821D9 均使用施法角色，控制端的席位只用于分配实例号。
use crate::global::object::IsMyControlObject;
use super::*;

impl Battle {
    /// 22223 和 22255 即使没有 KEY 的 [create monster]，仍会在后续帧发出 16h。
    pub(in crate::dungeon::battle) fn resolve_apc_air_units(
        &mut self,
        pvf: &Archive,
        map: &CNRDMap,
        player: &mut PlayerCharacter,
        now: i32,
    ) -> Result<()> {
        let sender = self.local_actor();
        for i in 0..self.apcs.len() {
            let a = &self.apcs[i];
            if a.player.gunner_actions.mechanic_air.is_none()
                || a.master != Some(sender)
                || !IsMyControlObject(&a.player.runtime)
                || a.acknowledged
                || a.unsummoning()
                || a.player.runtime.hp.dead
            {
                continue;
            }
            let (source, team) = (a.identity(), a.team);
            let mut pending = vec![];
            for o in &mut self.apcs[i].player.objects.instances {
                if !o.dead
                    && let Some(field) = &mut o.mechanic_air
                {
                    if field.factory() {
                        field.live(Self::count_sparrows(&self.monsters, source, o.id));
                    }
                    pending.append(&mut field.pending);
                }
            }
            for f in pending {
                let [x, y, _] = f.position;
                if (0..map.columns() as i32 * 16).contains(&x)
                    && (0..map.rows() as i32 * 12).contains(&y)
                {
                    self.summon(pvf, map, player, f.packet(source, team, [u16::MAX; 2]), now)?;
                }
                if let Some(o) = self.apcs[i]
                    .player
                    .objects
                    .instances
                    .iter_mut()
                    .find(|o| o.id == f.parent)
                {
                    o.finish_air_delivery()?;
                }
            }
        }
        Ok(())
    }

    /// KEY 直接创建与投放器的 16h 分开验证。必须有当前 APC 的 15h 和可用槽位才能走后一条路径。
    pub(in crate::dungeon::battle) fn verify_apc_air(
        &self,
        a: &Apc,
        sender: u16,
        p: &SummonPacket,
    ) -> Option<Flight> {
        if a.master != Some(sender)
            || a.acknowledged
            || a.unsummoning()
            || a.player.runtime.hp.dead
            || IsMyControlObject(&a.player.runtime) != (self.local_actor() == sender)
            || a.player.gunner_actions.mechanic_air.is_none()
            || !matches!(p.monsters.as_slice(),[m] if matches!(m.index,60013..=60017|60025))
        {
            return None;
        }
        self.verify_air_team(&a.player, p, a.team, false)
    }

    /// 945597 的怪物身份必须先通过同一批次安装。成功后只结算一次投放配额和技能数据。
    pub(in crate::dungeon::battle) fn create_apc_air_unit(
        &mut self,
        pvf: &Archive,
        map: &CNRDMap,
        seat: usize,
        p: SummonPacket,
        now: i32,
        f: Flight,
    ) -> Result<bool> {
        let id = p.monsters[0].identity;
        if !self.install_summon_batch(pvf, map, seat, p.clone(), now, None, None)? {
            return Ok(false);
        }
        let a = self
            .apcs
            .iter()
            .find(|a| a.identity() == p.source)
            .context("missing APC air owner")?;
        let m = self
            .monsters
            .iter_mut()
            .find(|m| m.identity() == id)
            .context("missing APC aircraft")?;
        Self::configure_air_unit(m, pvf, &a.player, &f, now)?;
        // 同一帧发出最后一架时，存活数已经达到上限。只提交先前核实的这一处实例。
        if let Some(field) = a
            .player
            .objects
            .instances
            .iter()
            .find(|o| o.id == f.parent)
            .and_then(|o| o.mechanic_air.as_ref())
        {
            field.accept(f.index, f.position, f.level, f.right, true);
        }
        Ok(true)
    }
}
