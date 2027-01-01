//! 4DE6D9 从 CNUser +214 初始化双方生命。战斗中仅本机扣血交给 B013C0。
use super::*;
use dnf_game::character::hp::HpOutput;
use dnf_protocol::guild::power::{CHANGE_HP, ChangeHp, PowerWar};

#[derive(Clone, Copy)]
struct Entry {
    actor: u16,
    current: i32,
    maximum: i32,
    percent: u32,
}

/// +244 与 +240 在扣血和收场时重新读取，强化、装备和状态都能改变上限。
fn maximum(actor: &ActiveCharacter) -> Result<i32> {
    let hp = actor.player.runtime.attributes.integer("[hp max]")?;
    ensure!(hp > 0, "无效的突袭生命上限");
    Ok(hp)
}

impl Entry {
    /// 4DE721..4DE75F 先乘后整除。项目约定存活的 0% 也须保留一点，死亡由 157 判定。
    fn restore(actor: &mut ActiveCharacter, war: &PowerWar) -> Result<Self> {
        let maximum = maximum(actor)?;
        let percent = war.hp_percent(actor.actor_id);
        let current = (i64::from(maximum) * i64::from(percent) / 100).max(1) as i32;
        let runtime = &mut actor.player.runtime;
        runtime.assign_hp(current, true);
        // 先前装载角色与强化产生的 0C 还没投递。丢弃旧基准，由 collect_status 发最终值。
        runtime.hp_outputs.clear();
        runtime.hp.pvp_decrease = Some(0);
        Ok(Self {
            actor: actor.actor_id,
            current,
            maximum,
            percent,
        })
    }

    /// 入场和收场均向下取整会无故损失百分比。生命及上限完全相同时沿用入场原值。
    fn remaining(self, current: i32, maximum: i32) -> u32 {
        if current == self.current && maximum == self.maximum {
            self.percent
        } else {
            percent(current, maximum)
        }
    }
}

/// B013E7..B013F2 当前值乘一百再整除上限，满血上限按本次属性取值。
fn percent(current: i32, maximum: i32) -> u32 {
    (i64::from(current.clamp(0, maximum)) * 100 / i64::from(maximum)) as u32
}

pub(crate) struct Reports {
    entry: Option<Entry>,
    first_decrease: Option<u64>,
    previous: u32,
}

impl Default for Reports {
    /// 10710AC 初值 100。1163A7C 的写入由 1163A80 守卫，同一次角色会话跨局保留。
    fn default() -> Self {
        Self {
            entry: None,
            first_decrease: None,
            previous: 100,
        }
    }
}

impl Reports {
    /// 140 已确认参战席，45 安装双方对象后再读取 148。普通决斗和旁观席不进入此流程。
    pub(crate) fn enter(
        &mut self,
        room: &mut DungeonScene,
        local: &mut ActiveCharacter,
        war: &PowerWar,
    ) -> Result<()> {
        self.entry = None;
        let Some(pvp) = room.pvp.as_ref() else {
            return Ok(());
        };
        if !war.active || !war.joined || pvp.observes(local.actor_id) {
            return Ok(());
        }
        for member in &mut room.others {
            if !pvp.observes(member.active.actor_id) {
                Entry::restore(&mut member.active, war)?;
            }
        }
        self.entry = Some(Entry::restore(local, war)?);
        Ok(())
    }

    /// B013FB..B01429 比较两次除以 20 的商。首个扣血请求启动三秒门，成功上报不重置它。
    fn crossed(&mut self, now: u64, hp: u32) -> bool {
        let first = *self.first_decrease.get_or_insert(now);
        if hp / 20 == self.previous / 20 || now.saturating_sub(first) < 3000 {
            return false;
        }
        self.previous = hp;
        true
    }

    /// 4EF550、4EF644 只处理本机减少量。排空前按赋值顺序检查多段伤害，不重复提交同档。
    pub(crate) fn observe(
        &mut self,
        room: &mut DungeonScene,
        local: &ActiveCharacter,
        now: u64,
    ) -> Result<()> {
        if self.entry.is_none_or(|entry| entry.actor != local.actor_id)
            || local.player.runtime.hp.dead
        {
            return Ok(());
        }
        for output in &local.player.runtime.hp_outputs {
            if let HpOutput::Changed { old, new } = output
                && old > new
                && *new > 0
            {
                let hp = percent(*new, maximum(local)?);
                if self.crossed(now, hp) {
                    room.commands.push((CHANGE_HP, ChangeHp::report_body(hp)?));
                }
            }
        }
        Ok(())
    }

    /// 项目收场约定。144 时直接读取幸存角色，同一场只补报一次，不受战中分档影响。
    pub(crate) fn finish(
        &mut self,
        room: &DungeonScene,
        local: &ActiveCharacter,
    ) -> Result<Option<Vec<u8>>> {
        let Some(entry) = self.entry.take() else {
            return Ok(None);
        };
        let hp = local.player.runtime.hp;
        if entry.actor != local.actor_id
            || hp.dead
            || hp.value <= 0
            || room
                .pvp
                .as_ref()
                .is_none_or(|p| p.confirmed_dead(local.actor_id))
        {
            return Ok(None);
        }
        self.previous = entry.remaining(hp.value, maximum(local)?);
        Ok(Some(ChangeHp::report_body(self.previous)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dungeon::pvp::team_render::setup_players;
    use dnf_protocol::peer::SET_HP;
    use dnf_protocol::pvp::{EMPTY, OPEN};

    /// B013FB 的静态三秒门、分档，以及未受伤时两次向下取整的差异。
    #[test]
    fn assault_hp_thresholds() {
        let mut reports = Reports::default();
        assert!(!reports.crossed(30, 99));
        assert!(!reports.crossed(3029, 95));
        assert!(reports.crossed(3030, 94));
        assert!(!reports.crossed(3031, 80));
        assert!(reports.crossed(3032, 79));
        assert!(!reports.crossed(3033, 60));
        assert!(reports.crossed(3034, 59));
        assert!(reports.crossed(3035, 0));
        let entry = Entry {
            actor: 11,
            current: 197,
            maximum: 313,
            percent: 63,
        };
        assert_eq!(percent(197, 313), 62);
        assert_eq!(entry.remaining(197, 313), 63);
        assert_eq!(entry.remaining(196, 313), 62);
        assert_eq!(entry.remaining(197, 400), 49);
    }

    /// 复用真实双席、强化和 0C。自己与对手各跑一次本机和非控制端，检查恢复后的精确收场。
    #[test]
    fn assault_hp_actors() -> Result<()> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
        let mut assets = Assets::open(&root)?;
        let maps = MapCatalog::load(&assets.pvf)?;
        let mut roster = [(EMPTY, OPEN); 8];
        roster[0] = (21, 2);
        roster[1] = (11, 1);
        let (mut room, mut local, _) = setup_players(&mut assets, roster, &maps, 50025, 11, None)?;
        let (mut other, mut peer, _) = setup_players(&mut assets, roster, &maps, 50025, 21, None)?;
        let mut war = PowerWar::default();
        war.set_hp_percent(11, 63);
        war.set_hp_percent(21, 0);
        let mut reports = Reports::default();
        let mut second = Reports::default();
        let normal = local.player.runtime.hp;
        reports.enter(&mut room, &mut local, &war)?;
        assert_eq!(local.player.runtime.hp, normal);
        assert!(reports.finish(&room, &local)?.is_none());
        war.active = true;
        war.joined = true;
        let rules = assets.power_rules()?;
        let before = maximum(&local)?;
        let mp = peer.player.usage.mp.value;
        local
            .projection
            .sync_power_up(&mut local.player, Some(&rules))?;
        other.sync_assault_power_up(|a| a.projection.sync_power_up(&mut a.player, Some(&rules)))?;
        let max = maximum(&local)?;
        assert!(max > before);
        reports.enter(&mut room, &mut local, &war)?;
        second.enter(&mut other, &mut peer, &war)?;
        let start = max * 63 / 100;
        assert_eq!(local.player.runtime.hp.value, start);
        assert_eq!(local.player.runtime.hp.pvp_decrease, Some(0));
        assert_eq!(peer.player.runtime.hp.value, 1);
        assert_eq!(peer.player.usage.mp.value, mp);
        assert!(!peer.player.runtime.hp.dead);
        assert_eq!(room.others[0].active.player.runtime.hp.value, 1);
        let remote = &mut other.others[0].active;
        assert_eq!(remote.player.runtime.hp.value, start);
        room.collect_status(&mut local)?;
        let packets = local.drain_notifications();
        let mut sync = packets.iter().filter(|p| p.opcode == SET_HP);
        let first = sync.next().unwrap();
        assert!(sync.next().is_none());
        assert!(remote.receive(first.opcode, &first.body)?);
        assert_eq!(remote.player.runtime.hp.value, start);
        // 148 不回写战斗对象。受伤后再回复，恢复本身不触发 159，但收场要使用最新值。
        war.set_hp_percent(11, 23);
        assert_eq!(local.player.runtime.hp.value, start);
        assert!(local.player.runtime.request_hp(max / 2, true)?);
        reports.observe(&mut room, &local, 20)?;
        local.drain_notifications();
        assert!(room.commands.is_empty());
        assert!(local.player.runtime.request_hp(max / 3, true)?);
        reports.observe(&mut room, &local, 3020)?;
        let delta = local.drain_notifications();
        let hp = delta.iter().find(|p| p.opcode == SET_HP).unwrap();
        assert!(remote.receive(hp.opcode, &hp.body)?);
        assert_eq!(remote.player.runtime.hp.value, max / 3);
        assert!(
            remote
                .drain_notifications()
                .iter()
                .all(|p| p.opcode != SET_HP)
        );
        assert_eq!(room.commands, [(CHANGE_HP, ChangeHp::report_body(33)?)]);
        assert!(local.player.runtime.request_hp(max * 7 / 8, true)?);
        reports.observe(&mut room, &local, 4000)?;
        assert_eq!(room.commands.len(), 1);
        assert_eq!(
            reports.finish(&room, &local)?,
            Some(ChangeHp::report_body(87)?)
        );
        assert!(reports.finish(&room, &local)?.is_none());
        peer.player.runtime.assign_hp(0, true);
        assert!(second.finish(&other, &peer)?.is_none());
        Ok(())
    }
}
