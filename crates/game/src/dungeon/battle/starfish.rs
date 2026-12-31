//! CNStarFish 及其派生类。分裂标志、吞噬目标与墨汁时钟属于实例，不随攻击重置。
use crate::global::status::{IsSetActiveStatus, IsValidActiveStatus, ReleaseActiveStatus};
mod devourer;
mod king;
use super::*;
use crate::character::active_status::ActiveStatus;
pub(super) use devourer::edible;
use dnf_protocol::peer::{ObjectMessage, SetStatePacket, SummonMonster, SummonPacket};
pub(super) use king::KingData;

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
    king: Option<Box<king::King>>,
    devourer: Option<Box<devourer::Devourer>>,
    pub(super) captor: Option<[u16; 2]>,
    pub(super) devoured: bool,
    division: Division,
    blind: bool,
    completed: bool,
}

impl Monster {
    /// 82EEDB…82EF65 直装最高等级的失明。退出时若未完成全部次数，83035F 解除该槽。
    /// 次数满足时 82F622 另取等级十五的表值，通过 +424 尝试等级为施放者等级加十五的状态。
    pub(super) fn starfish_blind(&mut self, player: &mut PlayerCharacter) -> Result<()> {
        let r = &mut player.runtime;
        let local = self.starfish_slot(0)
            && self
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
            IsSetActiveStatus(r, &slot, source)?;
        } else if IsValidActiveStatus(r, blind) {
            ReleaseActiveStatus(r, blind, true)?;
        }
        Ok(())
    }

    /// 82F506 比较原始次数，挣脱时提前到达的上限不满足这个条件。
    pub(super) fn starfish_completed(&mut self) {
        self.starfish.completed = true;
    }

    /// 82D2E0、8304A0、82D2B0 在注册和进入首个待机时初始化各自的独立字段。
    pub(super) fn init_starfish(&mut self, now: i32) -> Result<()> {
        if self.data.attack_motion.king.is_some() {
            self.starfish.king = Some(Box::new(king::King::new(now)));
        }
        if native_rtti::devourer(self.info.monster_index) {
            self.starfish.devourer = Some(Box::default());
            self.initialize_native_ai_mode(now)?;
        }
        Ok(())
    }

    /// 82FAA0 和各派生类沿同一原始槽派发。
    pub(super) fn starfish_slot(&self, slot: usize) -> bool {
        matches!(self.state,State::Attack(i) if self.data.skills[i].index==slot)
    }

    /// 82D330 的反射开关比较的是当前动作实例，已经松口或进入状态十七均不再判定。
    pub(super) fn starfish_reflects(&self) -> bool {
        if !self.starfish_actor() || self.bite_packet().is_some() {
            return false;
        }
        let State::Attack(i) = self.state else {
            return false;
        };
        matches!(
            (self.data.skills[i].index, self.attack_motion.extra),
            (1 | 4, Some(2)) | (3, None) | (5, Some(5)) | (6, Some(6))
        )
    }

    /// 工厂给王、吞噬者以及同族召唤物安装同一基类回调。
    pub(super) fn starfish_actor(&self) -> bool {
        native_rtti::starfish(self.info.monster_index)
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
    pub(super) fn enter_starfish(&mut self, previous: State, now: i32) -> Result<()> {
        match self.state {
            State::Attack(i) if matches!(self.data.skills[i].index, 0 | 1 | 2 | 6) => {
                self.native.sounds.push("ZGM_SPRING");
            }
            State::Down => self.native.sounds.push("ZGM_DIE"),
            _ => {}
        }
        if self.starfish.king.is_some() {
            self.enter_king(previous, now)?;
        }
        if let Some(dev) = self.starfish.devourer.as_mut() {
            dev.contact = None;
        }
        if self.land_rolling() {
            self.position[2] = if self.starfish_slot(3) {
                self.position[2].max(30.)
            } else {
                30.
            };
            if self.starfish_slot(3) {
                self.start_horizontal_slide(self.right, 400, 200)?;
            } else {
                // 第一个 04 已有高度，和短冲一样要求 05 先于运动，蓄力阶段速度为零。
                self.attack_motion.axes = Some(self.attack_physics().axes);
            }
        }
        Ok(())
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
        // 82DF89 对 [1,1] 仍取一次随机数。
        draw(1);
        Ok(Some(self.launch_starfish(map, basis, Some(252), draw)?))
    }

    /// 82DF70 先取位置和初速度，来源传入 -1 时才从三种章鱼中抽取。
    fn launch_starfish(
        &self,
        map: &CNRDMap,
        basis: i32,
        index: Option<u16>,
        mut draw: impl FnMut(u32) -> i32,
    ) -> Result<SummonPacket> {
        let [x, y, z] = self.position();
        let mut foot = self.footprint();
        for _ in 0..=100 {
            foot.position = [x + draw(40) - 20, y + draw(20) - 10, 0];
            if map.can_place_instance(&foot, self.data.floating_height, &[], &self.passage) {
                break;
            }
        }
        let data = summon::starfish_launch(|n| draw(n) as u32);
        foot.position[2] = z + 10;
        Ok(SummonPacket {
            channel: false,
            source: self.identity(),
            inherited: self.inheritance(),
            team: self.team(),
            monsters: vec![SummonMonster {
                index: index.unwrap_or_else(|| [250, 252, 253][draw(3) as usize]),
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
        })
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
            && m.index == 252
            && self.valid_starfish_child(p, m, basis)
    }

    /// 82DF70 的两种调用共用 16h 的继承字段和物理参数约束。
    fn valid_starfish_child(&self, p: &SummonPacket, m: &SummonMonster, basis: i32) -> bool {
        p.inherited == self.inheritance()
            && i32::from(m.level) == basis
            && summon::valid_starfish_launch(m)
            && m.parameters.is_none()
            && m.field_2d50 == 0
            && m.factory_argument == 0
            && m.position[2] >= 10
    }
}

impl Battle {
    /// 遍历对象时收集命中意图，脱离本体借用后再处理其余对象。
    pub(super) fn resolve_starfish(
        &mut self,
        i: usize,
        player: &mut PlayerCharacter,
        now: i32,
        controller: bool,
    ) -> Result<()> {
        if self.monsters[i].starfish.king.is_some() {
            self.resolve_king(i, player, now, controller)?;
        }
        if self.monsters[i].starfish.devourer.is_some() {
            self.resolve_devourer(i, now, controller)?;
        }
        Ok(())
    }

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
