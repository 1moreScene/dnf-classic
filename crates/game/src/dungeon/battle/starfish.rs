//! 7B94C0、7B95F0 构造的 CNStarFish、CNStarFishRukuku。分裂标志属于实例，不能随攻击重置。
use super::*;
use crate::character::active_status::ActiveStatus;
use dnf_protocol::peer::{ObjectMessage, SetStatePacket, SummonMonster, SummonPacket};

#[derive(Default, PartialEq)]
enum Division {
    #[default]
    Available,
    Pending,
    Created([u16; 2]),
    Completed,
}

#[derive(Default)]
pub(super) struct Instance {
    division: Division,
    blind: bool,
    completed: bool,
}

impl Monster {
    /// 82EEDB…82EF65 直装最高等级的失明。退出时若未完成全部次数，83035F 解除该槽。
    /// 次数满足时 82F622 另取等级十五的表值，通过 +424 尝试等级为施放者等级加十五的状态。
    pub(super) fn starfish_blind(&mut self, player: &mut PlayerCharacter) -> Result<()> {
        let r = &mut player.runtime;
        let local = self
            .bite_target()
            .is_some_and(|id| Some(id) == r.network_identity && self.biting(id));
        let blind = ActiveStatus::Blind;
        if self.starfish.blind == local {
            return Ok(());
        }
        self.starfish.blind = local;
        if local {
            self.starfish.completed = false;
            let t = &r.resources.statuses.table;
            let slot = blind.parameters(t, t.max_level, MONSTER);
            r.set_active_status(
                blind,
                slot.level,
                slot.duration,
                &slot.parameters,
                self.status_source(),
            )?;
        } else if self.starfish.completed && !r.hp.dead {
            let source = self.status_source();
            let mut slot = blind.parameters(&r.resources.statuses.table, 15, r.queue.object_flags);
            slot.probability = 100.;
            slot.level = source.level + 15;
            r.try_active_status(&slot, source)?;
        } else if r.has_active_status(blind) {
            r.remove_active_status(blind, true)?;
        }
        Ok(())
    }

    /// 82F506 比较原始次数，挣脱时提前到达的上限不满足这个条件。
    pub(super) fn starfish_completed(&mut self) {
        self.starfish.completed = true;
    }

    /// 这两张虚表的 +194、+238、+60C 相同。吞噬者与王另有派生覆盖。
    pub(super) fn starfish_actor(&self) -> bool {
        matches!(self.info.monster_index, 250 | 252)
    }

    /// 82CD70 先让 50B180 更新公共模式。模式零只执行 +6DC，下次检查才进入追击。
    pub(super) fn starfish_mode(&mut self, target: bool, now: i32) -> Result<()> {
        self.advance_native_ai_mode_base(target, now)?;
        match self.native_ai_mode.mode {
            0 => self.initialize_native_ai_mode(now),
            4 if !target => self.change_native_ai_mode(13, now),
            13..=15 if target => self.change_native_ai_mode(4, now),
            _ => Ok(()),
        }
    }

    /// 830B5F 和 82ED20 → 4CAE0F 都从 +118 播放，在两端随换动作触发。
    pub(super) fn enter_starfish(&mut self) {
        match self.state {
            State::Attack(i) if matches!(self.data.skills[i].index, 0 | 1) => {
                self.native.sounds.push("ZGM_SPRING");
            }
            State::Down => self.native.sounds.push("ZGM_DIE"),
            _ => {}
        }
    }

    /// 82E3DF…82E47C 在父受击结束后检查剩余生命和 ATK +17C，只有 Rukuku 会创建同模板的子代。
    pub(super) fn starfish_hit(
        &mut self,
        blood: bool,
        stuck: bool,
        controller: bool,
        mut draw: impl FnMut() -> u32,
    ) {
        if !stuck {
            self.native.sounds.push("R_ZGM_HIT");
        }
        if self.hp > 0
            && controller
            && blood
            && self.starfish.division == Division::Available
            && draw() % 100 < 2
            && self.info.monster_index == 252
        {
            self.starfish.division = Division::Pending;
        }
    }

    /// 82DF70 取副本基准等级，+B8 检查的是 Z=0 的脚底，实际 16h 出生高度再加十。
    pub(super) fn take_rukuku(
        &mut self,
        map: &CNRDMap,
        basis: i32,
        mut draw: impl FnMut(u32) -> i32,
    ) -> Result<Option<SummonPacket>> {
        if self.starfish.division != Division::Pending || self.hp <= 0 || self.acknowledged {
            return Ok(None);
        }
        let [x, y, z] = self.position();
        let mut foot = self.footprint();
        // 82DF89 对 [1,1] 仍取一次随机数。
        draw(1);
        for _ in 0..=100 {
            foot.position = [x + draw(40) - 20, y + draw(20) - 10, 0];
            if map.can_place_instance(&foot, self.data.floating_height, &[], &self.passage) {
                break;
            }
        }
        let data = summon::starfish_launch(|n| draw(n) as u32);
        foot.position[2] = z + 10;
        Ok(Some(SummonPacket {
            channel: false,
            source: self.identity(),
            inherited: self.inheritance(),
            team: self.team(),
            monsters: vec![SummonMonster {
                index: self.info.monster_index,
                level: basis.try_into()?,
                identity: [u16::MAX; 2],
                direction: self.right.into(),
                position: foot.position.map(|v| v as i16),
                action: 1,
                data,
                parameters: None,
                factory_argument: 0,
                field_2d50: 0,
            }],
        }))
    }

    /// 先核对 82E05E…82E15A 的速度、方向和出生方式，再交给通用 945597 校验控制者和身份。
    pub(super) fn permits_rukuku(&self, p: &SummonPacket, basis: i32) -> bool {
        let [m] = p.monsters.as_slice() else {
            return false;
        };
        !self.acknowledged
            && self.hp > 0
            && matches!(
                self.starfish.division,
                Division::Available | Division::Pending
            )
            && p.inherited == self.inheritance()
            && m.index == 252
            && i32::from(m.level) == basis
            && summon::valid_starfish_launch(m)
            && m.parameters.is_none()
            && m.field_2d50 == 0
            && m.factory_argument == 0
            && m.position[2] >= 10
    }
}

impl Battle {
    /// 82FE00 在 +164 的新对象回调核对 UID。16h 已登记后才广播 05 的状态二十。
    pub(super) fn register_rukuku(&mut self, parent: [u16; 2], child: &Monster) {
        if child.info.monster_index == 252
            && let Some(m) = self
                .monsters
                .iter_mut()
                .find(|m| m.identity() == parent && m.info.monster_index == 252)
        {
            m.starfish.division = Division::Created(child.identity());
        }
    }

    /// 8308CF 解析两个双标识。目标必须是该父代刚登记的同族，不能指定任意对象或再次复制生命。
    pub(super) fn copy_rukuku(&mut self, sender: u16, p: &SetStatePacket) -> bool {
        let parent = [p.network_id, p.object_id];
        let Some(i) = self.monsters.iter().position(|m| {
            m.identity() == parent
                && m.info.monster_index == 252
                && m.master() == Some(sender)
                && m.hp > 0
                && !m.acknowledged
        }) else {
            return false;
        };
        let Division::Created(child) = self.monsters[i].starfish.division else {
            return false;
        };
        if p.arguments != [child[1], child[0], child[1], parent[0], parent[1]].map(i32::from) {
            return false;
        }
        let hp = self.monsters[i].hp;
        let Some(m) = self.monsters.iter_mut().find(|m| {
            m.identity() == child
                && m.source() == Some(parent)
                && m.info.monster_index == 252
                && m.hp > 0
                && !m.acknowledged
        }) else {
            return false;
        };
        m.hp = hp.min(m.max_hp());
        m.starfish.division = Division::Completed;
        self.monsters[i].starfish.division = Division::Completed;
        true
    }

    /// 82E0DD 分配的编号走项目已有席位域，控制端也回放同一份 8308CF 参数。
    pub(super) fn create_rukuku(
        &mut self,
        pvf: &Archive,
        map: &CNRDMap,
        player: &mut PlayerCharacter,
        packet: SummonPacket,
        now: i32,
    ) -> Result<()> {
        let [network_id, object_id] = packet.source;
        let ids = self.summon(pvf, map, player, packet, now)?;
        let [domain, uid] = ids[0];
        let state = SetStatePacket {
            network_id,
            object_id,
            state: 20,
            arguments: vec![
                uid.into(),
                domain.into(),
                uid.into(),
                network_id.into(),
                object_id.into(),
            ],
        };
        ensure!(
            self.copy_rukuku(self.local_actor(), &state),
            "unregistered Rukuku"
        );
        if self.roster.members.iter().flatten().count() > 1 {
            // 830968 取来源当前 HP。先发布本次受击的生命变动，避免观察端复制上一帧。
            if let Some(parent) = self
                .monsters
                .iter_mut()
                .find(|m| m.identity() == [network_id, object_id])
            {
                parent.collect_hp(&mut self.summons.created);
            }
            self.summons
                .created
                .push(ObjectMessage::State(state).message()?);
        }
        Ok(())
    }
}
