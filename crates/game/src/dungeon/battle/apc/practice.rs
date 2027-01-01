//! B1BCB0 创建练习对手，B1CAD5 按房间设置接通或停止 AI 输入。
use super::*;
use dnf_pvf::parameter::PvpEqualization;

pub(super) struct Practice {
    pub(super) table: Arc<PvpEqualization>,
    enabled: bool,
}

impl Battle {
    /// B1D6A1…B1D739 以本人编号起算，再加所有在场对象的编号和组号。
    /// CNVirtualUser 在 4D8677 → 56D1E0 用 FFFF 初始化，本地碰撞表另分配可用编号。
    pub fn practice_spawn_seed(local: u16, opponent: bool) -> u32 {
        let local = u32::from(local);
        let virtual_user = u32::from(u16::MAX);
        local + virtual_user + 1 + if opponent { virtual_user } else { local }
    }

    /// 练习只通过 [AI LIST] 选择 AIC，不把本地虚拟用户加入频道席位或召唤表。
    pub fn install_practice_apc(
        &mut self,
        pvf: &Archive,
        maps: &MapCatalog,
        equipment: &Catalog,
        rules: &EquipmentRules,
        room: &Room,
        index: u32,
        area: [i32; 4],
        ai: bool,
        now: i32,
    ) -> Result<&mut Apc> {
        let local = self.local_actor();
        ensure!(
            self.roster.groups.is_some()
                && !self.monster_difficulty.war_room
                && self.roster.members.iter().flatten().count() == 1
                && self.roster.group(local) == Some(0)
                && self.practice_apc().is_none(),
            "expected a solo PVP practice room"
        );
        ensure!(
            dnf_pvf::pvp::Rules::load(pvf)?
                .practice
                .values()
                .any(|&id| id == index),
            "invalid PVP practice opponent"
        );
        let path = relative(
            "aicharacter/aicharacter.lst",
            maps.apc_paths.get(&index).context("unknown practice APC")?,
        )?;
        let values = dnf_pvf::monster::ai::OperatingValues::load(pvf)?;
        let scripts = Arc::new(Scripts::load(
            pvf,
            &values,
            &path,
            room.monster_difficulty.difficulty,
        )?);
        // Rust 抓取及物件目标用 FFFF 表示空目标，保留原出场种子，角色域避开该值及已登记对象。
        let uid = (0..u16::MAX)
            .rev()
            .find(|&id| id != local && !self.has_object([dnf_protocol::peer::APC_NETWORK, id]))
            .context("no free practice APC identity")?;
        let info = MapMonster {
            monster_index: index.try_into()?,
            monster_level: scripts.character.profile.identity.level,
            monster_unique_id: uid,
            prefix: 0,
            list_index: 1,
            monster_type: 5,
            is_box_monster: 0,
            box_index: 0,
        };
        // B1BE19 设置一组，B1BC57 进场前登记等级。技能从首次安装起就按决斗场段解析。
        let mut actor = crate::global::object::CreateAICharacter(
            pvf,
            equipment,
            rules,
            scripts,
            info,
            [area[0], area[1], 0],
            1,
            now,
            4,
        )?;
        let table = self
            .rules
            .pvp_equalization
            .as_ref()
            .context("missing PVP equalization")?;
        actor.register_practice(pvf, equipment, rules, table, ai)?;
        actor.setMaster(local, local);
        let point = room.practice_spawn(
            Self::practice_spawn_seed(local, true),
            actor.player.runtime.footprint,
            area,
            actor.team,
        )?;
        actor.player.runtime.resources.facing =
            if point[0] < room.collision.columns() as i32 * 16 / 2 {
                MovementDirection::Right
            } else {
                MovementDirection::Left
            };
        actor.player.place_in_room(room, now, point)?;
        self.target_registry
            .register(crate::action::Key::Character(actor.identity()));
        self.apcs.push(actor);
        Ok(self.apcs.last_mut().unwrap())
    }

    /// 虚拟用户有独立登记，不能把战斗中后来召出的 APC 当成练习对手。
    pub fn practice_apc(&self) -> Option<&Apc> {
        self.apcs.iter().find(|a| a.practice.is_some())
    }

    /// 供练习菜单即时修改当前对手，保留其余场景角色的 AI 和保护规则。
    pub fn practice_apc_mut(&mut self) -> Option<&mut Apc> {
        self.apcs.iter_mut().find(|a| a.practice.is_some())
    }
}

impl Apc {
    /// 只由练习房登记的虚拟用户占用对手席，普通 APC 和战斗中召出的人偶仍绘制各自的标志。
    pub fn is_practice_opponent(&self) -> bool {
        self.practice.is_some()
    }

    /// B1BC49…B1BC62 取 AIC 实际等级，与玩家共用天平和技能登记，保留 AIC 的修正和穿戴。
    fn register_practice(
        &mut self,
        pvf: &Archive,
        catalog: &Catalog,
        rules: &EquipmentRules,
        table: &Arc<PvpEqualization>,
        enabled: bool,
    ) -> Result<()> {
        let profile = &self.ai.scripts.character.profile;
        let p = &mut self.player;
        let mut bonuses = rules.collect(pvf, catalog, profile.identity.job, &self.worn)?;
        p.install_pvp_skills(pvf, table, &bonuses.common.skills)?;
        for &(index, rate) in &profile.skill_corrections {
            correct_skill(p, &self.base_cooltimes, index, rate);
        }
        let mut attributes = crate::character::attributes::CharacterAttributes::from_apc(
            pvf,
            p.runtime.level,
            profile,
        )?;
        attributes.register_pvp(table)?;
        bonuses.refresh_mastery(p)?;
        bonuses.install_attacks(&mut p.runtime.resources);
        bonuses.apply(&mut attributes)?;
        p.runtime.attributes = attributes;
        p.on_attributes_changed(true, false)?;
        p.runtime.hp = initial_hp(&p.runtime.attributes)?;
        p.usage.mp = crate::combat::mp::MpState::initialized(p.skill_environment.maximum_mp);
        p.enter_pvp(pvf)?;
        p.runtime.pvp_group = Some(self.team);
        p.runtime.hp.pvp_decrease = Some(0);
        p.runtime.set_pvp_standing_protection(true);
        self.practice = Some(Practice {
            table: table.clone(),
            enabled,
        });
        Ok(())
    }

    /// 4D0E57 的 -2 遇到动作和事件返回时均不选 KEY，仍由本机控制受击、抓取和落地。
    pub(super) fn ai_enabled(&self) -> bool {
        self.practice.as_ref().is_none_or(|p| p.enabled)
    }

    /// 4CD670 改变自动操作并撤销原移动。关闭时释放原按键，不清除在途物件和受击状态。
    pub fn set_practice_ai(&mut self, enabled: bool) {
        let Some(practice) = &mut self.practice else {
            return;
        };
        if practice.enabled == enabled {
            return;
        }
        practice.enabled = enabled;
        self.ai.release_input();
        self.ai.movement = None;
        self.ai.destination = None;
        self.reaction = Default::default();
        self.devices = Default::default();
        self.party.items.edge(0);
        self.party.route = movement::Route::new(self.player.runtime.resources.now_ms);
        self.player.runtime.attack_buffer = 0;
        self.player.runtime.skill_input.pending_skill = None;
        self.install_ai_target(None);
    }
}

#[cfg(test)]
#[path = "practice_test.rs"]
mod tests;
