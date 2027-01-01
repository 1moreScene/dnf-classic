//! 494FAF → 7A2940 按职业建立地图 AI 角色，495035 登记 111 与通知中的对象号。
use crate::global::animation::{CreateAnimation, ProcAnimation};
use crate::global::object::{GetDirection, GetState, IsMyControlObject, getJob};
use crate::global::skill::GetSkill;
use crate::global::status::{IsValidActiveStatus, ReleaseActiveStatus};
use super::*;
mod creation;
mod items;
mod practice;
pub(super) mod movement;
mod reaction;
mod room;
mod speech;
mod targeting;
mod skills;
mod objects;
#[cfg(test)]
#[path = "apc/audit_test.rs"]
mod audit;
#[cfg(test)]
#[path = "apc/noirpera_test.rs"]
mod noirpera;
#[cfg(test)]
#[path = "apc/priest_area_test.rs"]
mod priest_area;
#[cfg(test)]
#[path = "apc/fortress_test.rs"]
mod fortress;
#[cfg(test)]
#[path = "apc/antberr_test.rs"]
mod antberr;
#[cfg(test)]
#[path = "apc/charnak_test.rs"]
mod charnak;
use crate::ai_character::{Controller, Environment, Scripts};
use crate::character::{active_status::ActiveStatus, equipment::EquipmentRules, hp::initial_hp};
use dnf_protocol::{
    nudp::PeerMessage,
    peer::{MotionPacket, ObjectMessage},
    player::EquippedItem,
};
use dnf_pvf::{
    equipment::Catalog,
    monster::ai::{Context as AiContext, Field, Operation, Query},
    town::dungeon_map::AiCharacter,
};
use std::collections::BTreeSet;

#[cfg(test)]
#[path = "apc_test.rs"]
mod tests;

/// 角色和怪物通过同一目标接口提供决策与 KEY 的坐标、等级和状态。
#[derive(Clone, Copy)]
pub(super) enum Target<'a> {
    Actor(&'a PlayerCharacter),
    Monster(&'a Monster),
}
impl Target<'_> {
    /// 取脚底坐标。
    pub(super) fn position(self) -> [i32; 3] {
        match self {
            Self::Actor(p) => p.runtime.position(),
            Self::Monster(m) => m.position(),
        }
    }
    /// 取当前方向。
    pub(super) fn right(self) -> bool {
        match self {
            Self::Actor(p) => GetDirection(&p.runtime.resources) == MovementDirection::Right,
            Self::Monster(m) => m.right,
        }
    }
    /// 取角色或怪物的实际等级。
    fn level(self) -> i32 {
        match self {
            Self::Actor(p) => p.runtime.level.into(),
            Self::Monster(m) => m.info.monster_level.into(),
        }
    }
    /// 取原始状态编号。
    pub(super) fn state(self) -> i32 {
        match self {
            Self::Actor(p) => GetState(&p.runtime.action).native_code(),
            Self::Monster(m) => m.state_packet().state.into(),
        }
    }
    /// 目的地模式零读取目标宽度。
    pub(super) fn width(self) -> i32 {
        match self {
            Self::Actor(p) => p.runtime.footprint[0],
            Self::Monster(m) => m.data.width[0],
        }
    }
    /// 取目标实例的异常状态。
    fn has(self, status: ActiveStatus) -> bool {
        match self {
            Self::Actor(p) => p.runtime.resources.statuses.has(status),
            Self::Monster(m) => m.statuses.as_ref().is_some_and(|s| s.has(status)),
        }
    }
}

#[derive(Clone, Copy)]
struct MemberHp {
    hp: i32,
    max: i32,
    alive: bool,
    buffs: crate::character::runtime::skill_on::PartyBuffs,
}
impl MemberHp {
    /// 以同帧角色实际生命读取选中队员，保留死亡状态与数值的区别。
    fn get(p: &PlayerCharacter) -> Result<Self> {
        Ok(Self {
            hp: p.runtime.hp.value,
            max: p.runtime.attributes.integer("[hp max]")?,
            alive: !p.runtime.hp.dead,
            buffs: crate::character::runtime::skill_on::PartyBuffs::from_target(&p.runtime),
        })
    }
}
#[derive(Default)]
struct PartyView {
    route: movement::Route,
    combo: super::events::Combo,
    cube: Option<(i32, bool)>,
    items: items::QuickItems,
    scene: Arc<[(Option<[u16; 2]>, super::ai::Actor)]>,
    team: i32,
    selected: i32,
    named: Vec<Option<MemberHp>>,
    others: Vec<MemberHp>,
    size: usize,
}
impl PartyView {
    /// 4CFEB0 正负索引分别从两张表取值，越界保持前一次选择，空引用回到自身。
    fn select(&mut self, index: i32) {
        if index == 0 {
            self.selected = 0;
        } else if index > 0 {
            if let Some(value) = self.named.get(index as usize - 1) {
                self.selected = if value.is_some() { index } else { 0 };
            }
        } else if index.unsigned_abs() as usize <= self.others.len() {
            self.selected = index;
        }
    }
    /// 545440 槽位为空时使用自身。
    fn member(&self, p: &PlayerCharacter) -> Option<MemberHp> {
        match self.selected {
            0 => MemberHp::get(p).ok(),
            i if i > 0 => self.named.get(i as usize - 1)?.as_ref().copied(),
            i => self.others.get(i.unsigned_abs() as usize - 1).copied(),
        }
    }
}

pub struct Apc {
    /// B1BCB0 的练习对手拥有独立人工智能开关和决斗场等级登记，地图和召唤 APC 均为空。
    practice: Option<practice::Practice>,
    /// 9452B6 和 4CDF00：直接来源、继承参数、创建时刻。地图静态行没有该记录。
    pub(super) summoned: Option<(dnf_protocol::peer::SummonActorPacket, i32)>,
    exit_clip: Option<Arc<AnimationClip>>,
    exit: Option<(i32, CNRDAnimation)>,
    death_delay: Option<i32>,
    worn: Vec<EquippedItem>,
    tower_hp: Option<f32>,
    pub(super) tower_level: Option<i32>,
    learned: Vec<[u8; 2]>,
    party: PartyView,
    speech: speech::SpeechState,
    /// 4AAF80 → 7AB3F0 保留 AI 本帧实际目标的完整对象域，供所属物件查询。
    ai_target:Option<crate::action::Key>,
    reaction: reaction::Reaction,
    last_attacker: Option<[u16; 2]>,
    pub info: MapMonster,
    pub player: PlayerCharacter,
    pub field: crate::passive_object::breakable::FieldContact,
    pub ai: Controller,
    pub team: u16,
    pub acknowledged: bool,
    pub master: Option<u16>,
    pub killer: Option<u16>,
    reported: bool,
    devices: crate::input::BindingInputContext,
    pub(super) outgoing: Vec<PeerMessage>,
    pub(super) sent: Option<(MotionPacket, i32)>,
    pub(super) received: Option<MotionPacket>,
    /// 同一控制席收到的非 STUCK 本体抓取试探，供紧随其后的确认状态使用一次。
    pub(super) grab_contact: Option<[u16;2]>,
    pub last_hit: Option<i32>,
    pub last_stuck: i32,
    base_cooltimes: BTreeMap<i32, Vec<i32>>,
}

impl Apc {
    /// 4952D7、B09150 在地图对象创建后登记实际等级。角色 HP 与伤害参数分别取带对象和无对象的列。
    pub fn register_tower(
        &mut self, table: &dnf_pvf::parameter::TowerEqualization,
    ) -> Result<()> {
        self.register_tower_level(table, self.player.runtime.level.into())
    }

    /// 9453EA 召唤 APC 使用来源登记行。地图 APC 由 B09150 传入自身等级。
    pub(super) fn register_tower_level(
        &mut self, table: &dnf_pvf::parameter::TowerEqualization, level: i32,
    ) -> Result<()> {
        self.player.register_tower_level(table, self.team, level)?;
        self.tower_level = Some(level);
        self.tower_hp = Some(table.rate(level, 2, self.team, 0x111));
        Ok(())
    }

    /// AIC 装备按 EQU 实际部位建立穿戴表。角色的技能和装备修正使用同一份所有者。
    pub(super) fn load(
        pvf: &Archive,
        catalog: &Catalog,
        rules: &EquipmentRules,
        scripts: Arc<Scripts>,
        info: MapMonster,
        row: &AiCharacter,
        now: i32,
        mode: i32,
    ) -> Result<Self> {
        let team = match row.team.as_str() {
            "[monster]" => 100,
            "[character]" => 0,
            "[neutral]" => 200,
            _ => anyhow::bail!("invalid APC team"),
        };
        crate::global::object::CreateAICharacter(pvf, catalog, rules, scripts, info, row.position, team, now, mode)
    }

    /// 494FAF、94524C 共用 7A2940，坐标和队伍分别来自地图行或 2E。
    pub fn from_scripts(
        pvf: &Archive, catalog: &Catalog, rules: &EquipmentRules, scripts: Arc<Scripts>,
        info: MapMonster, position: [i32; 3], team: u16, now: i32,
    ) -> Result<Self> {
        crate::global::object::CreateAICharacter(pvf, catalog, rules, scripts, info, position, team, now, 3)
    }

    /// 7A2940 创建角色时先选场景再处理 4D5045 的技能表，零等级换算也读选中段。
    pub fn from_scripts_in_mode(
        pvf: &Archive, catalog: &Catalog, rules: &EquipmentRules, scripts: Arc<Scripts>,
        info: MapMonster, position: [i32; 3], team: u16, now: i32, mode: i32,
    ) -> Result<Self> {
        let profile = &scripts.character.profile;
        let id = &profile.identity;
        let mut worn = BTreeMap::new();
        for &[index, _, _] in &profile.equipment {
            let item = index.try_into()?;
            let piece = items::equipment_instance(catalog, item)?;
            worn.insert(piece.slot, piece);
        }
        let worn: Vec<_> = worn.into_values().collect();
        let mut equipment = rules.collect(pvf, catalog, id.job, &worn)?;
        let mut player = PlayerCharacter::load_job_in_mode(
            pvf,
            id.job,
            position.map(|v| v as f32),
            equipment.weapon_index()?,
            now,
            info.monster_level.try_into()?,
            id.growth,
            mode,
        )?;
        player.runtime.attributes = crate::character::attributes::CharacterAttributes::from_apc(
            pvf,
            info.monster_level.try_into()?,
            profile,
        )?;
        equipment.install_modifiers(&mut player.skill_environment.modifier);
        player.skill_environment.modifier.ai = Some(profile.modifications.clone());
        if getJob(&player.skill_environment) == crate::jobs::constants::job::PRIEST {
            let sd = dnf_pvf::sd::Document::parse(&pvf.read("data/skill/priest.sd")?)?;
            player.runtime.skill_effects.baek_ho_x = sd.integers.get("bh x offset").copied();
        }
        let levels = skills::prepare(pvf, &mut player, profile)?;
        player.install_skills_with_equipment(pvf, &levels, &equipment.common.skills)?;
        EquipmentRules::install_worn_weapon_data(catalog, &worn, &mut player)?;
        equipment.install_motion_layers(pvf,catalog,&mut player.runtime.resources)?;
        equipment.refresh_mastery(&mut player)?;
        equipment.install_attacks(&mut player.runtime.resources);
        equipment.apply(&mut player.runtime.attributes)?;
        player.on_attributes_changed(true, false)?;
        player.runtime.hp = initial_hp(&player.runtime.attributes)?;
        player.usage.mp =
            crate::combat::mp::MpState::initialized(player.skill_environment.maximum_mp);
        player.runtime.network_identity = Some([0x111, info.monster_unique_id]);
        player.objects.install_creation_limits(crate::action::Key::Character(player.runtime.network_identity.unwrap()),&profile.limited_objects);
        player.skill_environment.network_identity = player.runtime.network_identity;
        player.runtime.controlling = false;
        if let Some(rate) = profile.attack_damage_rate {
            player.runtime.attack_damage_rate = rate;
        }
        let base_cooltimes = player
            .runtime
            .skills
            .skills
            .iter()
            .map(|(&i, s)| (i, s.data.cool_time.clone()))
            .collect();
        let items = items::QuickItems::load(pvf, catalog, &profile.quick_items)?;

        let mut actor = Self {
            practice: None,
            summoned: None,
            field: Default::default(),
            exit_clip: None,
            exit: None,
            death_delay: None,
            worn,
            tower_hp: None,
            tower_level: None,
            learned: levels,
            info,
            player,
            party: PartyView {
                route: movement::Route::new(now),
                items,
                ..Default::default()
            },
            speech: Default::default(),
            ai_target:None,
            reaction: Default::default(),
            last_attacker: None,
            base_cooltimes,
            ai: Controller::new(scripts, now),
            team,
            master: None,
            acknowledged: false,
            reported: false,
            killer: None,
            devices: Default::default(),
            outgoing: vec![],
            sent: None,
            received: None,
            grab_contact: None,
            last_hit: None,
            last_stuck: -1,
        };
        for &(index, rate) in &actor.ai.scripts.character.profile.skill_corrections {
            correct_skill(&mut actor.player, &actor.base_cooltimes, index, rate);
        }
        Ok(actor)
    }

    /// 2E 两端都从当前场景选择技能段，不能在装配完成后只改状态模式。
    pub(super) fn from_summon_in_mode(
        pvf: &Archive, catalog: &Catalog, rules: &EquipmentRules, room: &Room,
        path: &str, packet: dnf_protocol::peer::SummonActorPacket, now: i32, mode: i32,
    ) -> Result<Self> {
        let values = dnf_pvf::monster::ai::OperatingValues::load(pvf)?;
        let scripts = Arc::new(Scripts::load(pvf, &values, path, room.monster_difficulty.difficulty)?);
        let info = MapMonster {
            monster_index: packet.index, monster_level: packet.level, monster_unique_id: packet.identity[1],
            prefix: 0, list_index: 0, monster_type: 5, is_box_monster: 0, box_index: 0,
        };
        let mut actor = crate::global::object::CreateAICharacter(pvf, catalog, rules, scripts, info,
            packet.position.map(i32::from), packet.team, now, mode)?;
        actor.player.runtime.resources.surface = room.movement_surface();
        actor.player.runtime.resources.statuses.room_seed = room.start.map_random_seed;
        actor.player.runtime.resources.facing = if packet.right {
            MovementDirection::Right
        } else {
            MovementDirection::Left
        };
        actor.summoned = Some((packet, now));
        let ani = Animation::parse_for_playback(&pvf.read(Self::UNSUMMON)?)?;
        actor.exit_clip = Some(Arc::new(AnimationClip::from_animation(&ani)?));
        Ok(actor)
    }

    /// 4D1983 引用 D26BC0，动作 18 在 4D18C1 安装等待动作和独立的召唤解除动画。
    pub const UNSUMMON: &'static str = "monster/common/animation/unsummon.ani";
    pub(super) const UNSUMMON_STATE: u8 = 0x12;

    /// 退场期间保留角色图层与网络身份，禁止新的战斗、选敌和按键输入。
    pub fn unsummoning(&self) -> bool {
        self.exit.is_some()
    }

    /// 4D19A4..4D19E6 以角色高度调整附加动画的图像比例。
    pub fn unsummon_animation(&self) -> Option<&CNRDAnimation> {
        self.exit.as_ref().map(|(_, clock)| clock)
    }

    /// 4D18C1..4D1A1E 在进入 18 时清空横纵速度、状态槽和交互开关。重复 05 不重置时钟。
    pub(super) fn begin_unsummon(&mut self, now: i32) -> Result<bool> {
        use crate::character::{action_entry::ActionEntryRequest, state::CharacterState};
        if self.acknowledged || self.unsummoning() || self.player.runtime.hp.dead {
            return Ok(false);
        }
        let Some(clip) = &self.exit_clip else { return Ok(false) };
        let mut clock = CreateAnimation(clip.clone(), now)?;
        let r = &mut self.player.runtime;
        r.resources.now_ms = now;
        r.enter_common_action(ActionEntryRequest {
            state: CharacterState::Standing, arguments: vec![],
            reset_state_timer: true, reset_body_motion: true,
        })?;
        r.attack_enabled = false;
        r.hit_enabled = false;
        r.damage_box_enabled = false;
        for axis in &mut r.physics.axes[..2] {
            axis.velocity = 0.;
            axis.acceleration = 0;
            axis.acceleration_remaining_ms = 0;
        }
        for &kind in &ActiveStatus::ALL[..ActiveStatus::ArmorBreak as usize] {
            if IsValidActiveStatus(r, kind) {
                ReleaseActiveStatus(r, kind, false)?;
            }
        }
        self.ai.release_input();
        self.ai.creations.clear();
        self.devices = Default::default();
        clock.setImageRate([r.height as f32 * 0.008; 2]);
        ProcAnimation(&mut clock, now)?;
        self.exit = Some((now, clock));
        Ok(true)
    }

    /// 4CF1DB..4CF24A 角色在 300 毫秒后淡出，只有控制者在 850 毫秒提交 17。
    pub(super) fn update_unsummon(&mut self, now: i32) -> Result<bool> {
        let Some((start, clock)) = &mut self.exit else { return Ok(false) };
        let elapsed = now.wrapping_sub(*start);
        ProcAnimation(clock, now)?;
        self.player.runtime.resources.now_ms = now;
        self.player.effects.equipment_alpha =
            Some(crate::random::interpolate_range(255., 0., elapsed.saturating_sub(300), 550) as u8);
        Ok(IsMyControlObject(&self.player.runtime) && elapsed >= 850)
    }

    /// 4D1802..4D1841 和 4D122E..4D128A。状态 5 自己计时，HP 归零时可能还在浮空或倒地。
    pub(super) fn death_finished(&mut self, now: i32) -> Result<bool> {
        let r = &self.player.runtime;
        if !r.hp.dead || GetState(&r.action) != crate::character::state::CharacterState::Dead {
            return Ok(false);
        }
        let wait = match self.death_delay {
            Some(delay) => delay,
            None => {
                let delay = super::death::duration(r.attributes.integer("[hp max]")?, self.identity()[1]);
                self.death_delay = Some(delay);
                delay
            }
        };
        Ok(now.wrapping_sub(r.resources.state_started_ms) >= wait)
    }

    /// 4D0F75..4D104E 检查来源消失与 7A8A30 的有符号时长，普通攻击期间延后退场。
    pub(super) fn summon_finished(&self, source_present: bool, now: i32) -> bool {
        use crate::character::state::CharacterState::*;
        let Some((p, _)) = self.summoned else { return false };
        let state = GetState(&self.player.runtime.action);
        (!source_present && p.options.flags[1] == 2)
            || (self.expired(now)
                && matches!(state, Standing | SittingMotion | SittingHold | Knockback | Down))
    }

    /// 4D0FDA 以首次创建为起点，换图和重新安装外观均不重启时钟。
    fn expired(&self, now: i32) -> bool {
        self.summoned.is_some_and(|(p, born)| {
            p.options.duration != 0 && now.wrapping_sub(born) >= p.options.duration
        })
    }

    /// 角色域和普通地图怪物域必须分开。
    pub fn identity(&self) -> [u16; 2] {
        [0x111, self.info.monster_unique_id]
    }
    /// 4AAF80 在同一帧新建物件前同步已选目标，未发生变化时沿用原共享快照。
    pub(crate) fn install_ai_target(&mut self, target: Option<crate::action::Key>) {
        self.ai_target = target;
        self.player.objects.update_ai_target(crate::action::Key::Character(self.identity()), target);
    }

    /// 79772B、5C5110 按 +48 组合身份绑定角色，状态九和释放通知由 APC 控制端发出。
    pub fn sync_grab(
        &mut self,
        source: &mut PlayerCharacter,
        map: &CNRDMap,
        network: bool,
    ) -> Result<Option<crate::collision::CollisionBox>> {
        source.sync_apc_grab(&mut self.player, map, network.then_some(&mut self.outgoing))
    }

    /// 13h 的对象命中、闪避以及已通过确认的后续攻击不登记为试探。
    pub fn remember_grab(&mut self, p: &dnf_protocol::peer::HitPacket) {
        if !IsMyControlObject(&self.player.runtime)
            && p.attacker == self.identity()
            && !p.stuck
            && self.player.probing_grab()
        {
            self.grab_contact = Some(p.target);
        }
    }

    /// 参考服仅把队伍 100 计入存活表。
    pub fn hostile(&self) -> bool {
        self.team == 100
    }
    /// A393 438C40 取已经用于生成该 APC 的模板编号，不是网络对象的唯一编号。
    #[allow(non_snake_case)]
    pub(super) fn getAICharacterIndex(&self) -> u16 {
        self.info.monster_index
    }

    /// A389、A390 换主清空上一控制端的运动差值和键盘快照，不改写已确认生命和召唤来源。
    #[allow(non_snake_case)]
    pub(super) fn setMaster(&mut self, master: u16, local: u16) {
        if self.master != Some(master) {
            self.master = Some(master);
            self.sent = None;
            self.received = None;
            self.grab_contact = None;
            self.devices = Default::default();
            if master != local {
                self.ai.release_input();
            }
            self.party.items.change_master(master == local);
            self.reaction = Default::default();
            let states = &mut self.player.runtime.resources.statuses;
            states.outgoing.clear();
            states.outgoing_shakes.clear();
            states.attacks.clear();
            self.outgoing.clear();
        }
        self.player.objects.remote = master != local;
        self.player.runtime.controlling = master == local;
        self.player.skill_environment.controlling = master == local;
    }

    /// 槽零也可在首次思考之前触发。
    pub(super) fn install_event_scene(
        &mut self,
        scene: Arc<[(Option<[u16; 2]>, super::ai::Actor)]>,
        members: usize,
    ) {
        self.party.scene = scene;
        self.party.team = self.team.into();
        self.party.size = members;
    }

    /// 546030 的 53、54 只在本次事件内有效。
    pub(super) fn cube_event(
        &mut self,
        source: &PlayerCharacter,
        cube: (i32, bool),
        now: i32,
    ) -> Result<()> {
        self.party.cube = Some(cube);
        let result = self.event(source, self.player.runtime.hp.value, false, false, now);
        self.party.cube = None;
        result
    }

    /// 4D13B2 在公共受击处理前保存生命，4D13F5 在回调结束后才执行事件。
    pub fn event(
        &mut self,
        target: &PlayerCharacter,
        previous: i32,
        hit: bool,
        success: bool,
        now: i32,
    ) -> Result<()> {
        self.combat_event(Target::Actor(target), previous, hit, success, now)
    }

    /// 4D13B2 的事件目标来自实际攻击者，怪物和角色走同一套 AI 条件。
    pub(super) fn monster_event(
        &mut self, target: &Monster, previous: i32, hit: bool, now: i32,
    ) -> Result<()> {
        self.combat_event(Target::Monster(target), previous, hit, !hit, now)
    }

    /// 沿用 545C32 的来源登记、生命旧值和动作按键触发顺序。
    fn combat_event(
        &mut self, target: Target<'_>, previous: i32, hit: bool, success: bool, now: i32,
    ) -> Result<()> {
        if IsMyControlObject(&self.player.runtime)
            && self.ai_enabled()
            && !self.player.runtime.hp.dead
            && !self.unsummoning()
        {
            if hit {
                // 545C32 → 544F80 在槽零求值前登记攻击来源。
                self.last_attacker = target.id();
            }
            let mut env = Scene::new(
                &mut self.player,
                target,
                now,
                &self.base_cooltimes,
                &mut self.party,
            )?;
            env.event = Some((previous, hit, success));
            if success { env.party.combo.hit(now); }
            if let Some(key) = self.ai.event(now, &mut env) {
                self.speech
                    .key(&self.ai.scripts.character, &self.player, key);
            }
            if hit {
                self.reaction.hit(
                    self.player.runtime.position(),
                    target.position(),
                    self.ai.scripts.character.profile.far_reaction_rate,
                    &mut self.player.skill_environment.channel_seed,
                    now,
                );
            }
        }
        Ok(())
    }

    /// 4CDC00 与 4CDC40。失明分支覆盖 AIC 的无限视野，正常视野为零才跳过距离检查。
    pub(super) fn sees(&self, position: [i32; 3]) -> bool {
        let vision = if IsValidActiveStatus(&self.player.runtime, ActiveStatus::Blind) {
            10
        } else {
            self.ai.scripts.character.pattern.vision
        };
        vision == 0 || super::ai::within_vision(self.player.runtime.position(), position, vision)
    }

    /// 54762D…54763A 仅严格超过当前分数时换目标，初始下界为 −1。
    fn target<'a>(
        &self,
        player: &'a PlayerCharacter,
        others: &[&'a PlayerCharacter],
        monsters: &'a [Monster],
        apcs: impl Iterator<Item = &'a Apc>,
        now: i32,
    ) -> Result<Option<Target<'a>>> {
        if !self.ai_enabled() {
            return Ok(None);
        }
        let mut best = None;
        let mut score = -1;
        // 同分只保留第一个候选。观察端按控制席的本机角色在前，避免两端的追踪物件分别锁住自己的玩家。
        let actors = std::iter::once(player).chain(others.iter().copied());
        let master = self.master.map(|actor| [0x111, actor]);
        let candidates = actors.clone().filter(|p| p.runtime.network_identity == master)
            .chain(actors.filter(|p| p.runtime.network_identity != master))
            .filter(|p| !p.runtime.hp.dead && if p.runtime.regeneration_scene.pvp_elapsed_ms.is_some() {
                p.runtime.pvp_hit_group().is_some_and(|id| id != self.team)
            } else { self.hostile() })
            .map(Target::Actor)
            .chain(
                monsters
                    .iter()
                    .filter(|m| {
                        m.active() && !m.acknowledged && m.hp > 0
                            && m.enemy_of_character(&self.player, self.team)
                    })
                    .map(Target::Monster),
            )
            .chain(
                apcs.filter(|a| {
                    !a.acknowledged && !a.unsummoning() && a.team != self.team && !a.player.runtime.hp.dead
                })
                .map(|a| Target::Actor(&a.player)),
            );
        let keep = self.reaction.active(now)
            || (!self.ai.refresh_target(now) && self.speech.target.is_some());
        for candidate in candidates {
            if keep {
                if candidate.id() == self.speech.target {
                    return Ok(Some(candidate));
                }
                continue;
            }
            if !self.sees(candidate.position()) { continue; }
            let value = self.score(candidate)?;
            if value > score {
                score = value;
                best = Some(candidate);
            }
        }
        Ok(best)
    }

    /// 按键先采集，再由公共角色执行器做状态仲裁，副本只播放接收的动作。
    fn advance(
        &mut self,
        target: Option<Target<'_>>,
        map: &CNRDMap,
        now: i32,
        network: bool,
    ) -> Result<()> {
        if !IsMyControlObject(&self.player.runtime) {
            self.advance_equipment(now)?;
        }
        crate::global::object::SetTargetObjectAICharacter(self, target.and_then(Target::key));
        let ai_enabled = self.ai_enabled();
        let p = &mut self.player;
        let mut held = BTreeSet::new();
        self.speech
            .target(&self.ai.scripts.character, p, target.and_then(Target::id));
        if ai_enabled && IsMyControlObject(&p.runtime) && !p.runtime.hp.dead {
            let from = p.runtime.position();
            let right = GetDirection(&p.runtime.resources) == MovementDirection::Right;
            self.devices.primary.current_scan_codes.clear();
            if let Some(direction) = self.reaction.sample(now, p, self.team, map) {
                self.devices.primary.set_key(direction, true);
                self.party.items.edge(0);
            } else {
                if let Some(t) = target {
                    let mut env = Scene::new(p, t, now, &self.base_cooltimes, &mut self.party)?;
                    if let Some(key) = self.ai.think(now, &mut env) {
                        self.speech.key(&self.ai.scripts.character, p, key);
                    }
                }
                let state = GetState(&p.runtime.action).native_code();
                let input = self
                    .ai
                    .advance_input(now, state, || p.runtime.damage.random_value())?;
                // 53E7C3 → 4E0F00。第一段仍提交 X，余下段数由普通攻击窗口 +774 逐次扣除。
                if let Some(count) = input.and_then(|i| {
                    i.combo_buffer(p.runtime.resources.motions.normal_attack_count() as usize)
                }) {
                    p.runtime.attack_buffer = count;
                }
                let pair = target.map(|t| {
                    let to = t.position();
                    ([from[0], from[1]], [to[0], to[1]])
                });
                let mut quick = 0u8;
                for key in self
                    .ai
                    .press(now, input, right, pair, || p.runtime.damage.random_value())
                {
                    if (0x2e..=0x33).contains(&key) {
                        quick |= 1 << (key - 0x2e);
                    }
                    self.devices.primary.set_key(key, true);
                }
                if let Some(item) = self.party.items.input(quick, p, now)?
                    && network
                {
                    let identity = p
                        .runtime
                        .network_identity
                        .context("missing APC item identity")?;
                    self.outgoing.push(
                        dnf_protocol::peer::UseItemPacket {
                            identity,
                            item,
                            time: now as u32,
                        }
                        .message(),
                    );
                }
                if let Some(input) = input
                    && input.code >= 0x100
                {
                    p.runtime.skill_input.pending_skill = Some(input.code - 0x100);
                }
                self.party.route.advance(
                    p,
                    target,
                    self.summoned.as_ref().map(|(s, _)| s.source),
                    map,
                    now,
                    &mut self.ai,
                    self.party.team,
                    &self.party.scene,
                    &mut self.devices,
                );
            }
            held = p
                .skill_environment
                .bindings
                .sample(&mut self.devices, &mut p.runtime, true);
        }
        p.update(now, &held, Some(map))?;
        self.speech.update(&self.ai.scripts.character, p);
        if IsMyControlObject(&p.runtime) {
            let used: Vec<_> = p
                .skill_environment
                .outputs
                .iter()
                .filter_map(|o| match o {
                    crate::character::player_skill_environment::PlayerSkillOutput::Used(n) => {
                        Some(i32::from(n.skill))
                    }
                    _ => None,
                })
                .collect();
            p.apply_notifications(network.then_some(&mut self.outgoing))?;
            // 4D14BC → 546180 成功使用技能时同时写变量 26、39。
            if let Some(t) = target {
                for index in used {
                    let mut env = Scene::new(p, t, now, &self.base_cooltimes, &mut self.party)?;
                    env.skill = Some(index);
                    self.speech.attack(&self.ai.scripts.character, env.actor);
                    if let Some(key) = self.ai.event(now, &mut env) {
                        self.speech.key(&self.ai.scripts.character, p, key);
                    }
                }
            }
            // 4BFB20 目标控制端只发一次已换算的参数，单人也消费本帧队列。
            let states = &mut p.runtime.resources.statuses;
            for shake in states.outgoing_shakes.drain(..) {
                if network {
                    self.outgoing.push(shake.message());
                }
            }
            for status in states.outgoing.drain(..) {
                if network {
                    self.outgoing.push(status.message()?);
                }
            }
            for output in p.runtime.hp_outputs.drain(..) {
                if network && let crate::character::hp::HpOutput::Synchronize(packet) = output {
                    self.outgoing.push(ObjectMessage::Hp(packet).message()?);
                }
            }
        }
        Ok(())
    }
}

/// 56B0C0 每次用原始冷却表乘倍率，重算不会累乘，也不修改正在计时的截止点。
fn correct_skill(p: &mut PlayerCharacter, base: &BTreeMap<i32, Vec<i32>>, id: i32, rate: f32) {
    if let Some(s) = p.runtime.skills.skills.get_mut(&id)
        && let Some(rows) = base.get(&id)
    {
        for (out, &v) in s.data.cool_time.iter_mut().zip(rows) {
            *out = crate::numeric::truncate_i32(f64::from(v) * f64::from(rate));
        }
    }
}

struct Scene<'a> {
    base: &'a BTreeMap<i32, Vec<i32>>,
    skill: Option<i32>,
    actor: &'a mut PlayerCharacter,
    target: Target<'a>,
    party: &'a mut PartyView,
    maximum: i32,
    now: i32,
    event: Option<(i32, bool, bool)>,
}

impl<'a> Scene<'a> {
    /// 每次进入决策树读取对象当前属性，避免沿用旧的生命上限。
    fn new(
        actor: &'a mut PlayerCharacter,
        target: Target<'a>,
        now: i32,
        base: &'a BTreeMap<i32, Vec<i32>>,
        party: &'a mut PartyView,
    ) -> Result<Self> {
        let maximum = actor.runtime.attributes.integer("[hp max]")?;
        Ok(Self {
            actor,
            target,
            maximum,
            now,
            party,
            base,
            skill: None,
            event: None,
        })
    }
}
impl Environment for Scene<'_> {
    /// 根脚本的状态、位置和随机数都取自当前控制端。
    fn context(&mut self) -> AiContext {
        let r = &mut self.actor.runtime;
        AiContext {
            from: r.position(),
            to: self.target.position(),
            right: GetDirection(&r.resources) == MovementDirection::Right,
            hp: [r.hp.value, self.maximum],
            level: r.level.into(),
            state: GetState(&r.action).native_code(),
            target_state: self.target.state(),
            command: -1,
            random: r.damage.random_value() as i32 % 100,
        }
    }
    /// 角色实际魔力。
    fn mp(&self) -> [i32; 2] {
        [
            self.actor.usage.mp.value,
            self.actor.skill_environment.maximum_mp,
        ]
    }
    /// 545770 → 539FA0 将未写入的事件变量置为 −1。未发生 HP 跨界时仍须执行假分支。
    fn previous_hp(&self) -> Option<i32> {
        Some(self.event.map_or(-1, |v| v.0))
    }
    /// 共用角色随机源。
    fn random(&mut self) -> u32 {
        self.actor.runtime.damage.random_value()
    }
    /// 使用已安装技能的到期时刻。
    fn cooling(&self, index: usize) -> bool {
        GetSkill(&self.actor.runtime.skills, index as i32)
            .is_some_and(|s| s.isInCoolTime(self.now))
    }
    /// 408580 读取对象间距离。
    fn query(&self, q: Query) -> Option<i32> {
        match q {
            Query::PartySize => Some(self.party.size as i32),
            Query::Enemies(_) | Query::Count { .. } => {
                let r = &self.actor.runtime;
                let from = r.position();
                let right = GetDirection(&r.resources) == MovementDirection::Right;
                let confused = IsValidActiveStatus(r, ActiveStatus::Confuse);
                Some(
                    self.party
                        .scene
                        .iter()
                        .filter(|(id, a)| {
                            a.accepts(
                                q,
                                from,
                                right,
                                self.party.team,
                                confused,
                                true,
                                *id == r.network_identity,
                            )
                        })
                        .count() as i32,
                )
            }
            Query::TargetDistance => Some(crate::global::motion::GetDistanceObject(
                self.actor.runtime.position(),
                self.target.position(), false,
            )),
            _ => None,
        }
    }
    /// 5454F0 清除旧的对象筛选和边界。
    fn reset_destination(&mut self) {
        self.party.route.reset();
    }
    /// 546520 通过角色的随机源设置目标范围。
    fn select_destination(&mut self, mode: i32, range: Option<[i32; 4]>) {
        self.party
            .route
            .select(mode, || self.actor.runtime.damage.random_value(), range);
    }
    /// 技能、事件和异常状态共用角色所有者，缺少环境的操作中止当前分支。
    fn operation(&mut self, op: Operation) -> Option<f32> {
        if self.party.route.parameter(op) {
            return Some(1.);
        }
        let r = &self.actor.runtime;
        let pass = match op {
            Operation::CheckItemSlotCooltime(n) => self.party.items.cooling(n, self.now),
            Operation::MyActiveStatus(id) => ActiveStatus::ai_matches(id, |s| r.resources.statuses.has(s))?,
            Operation::TargetActiveStatus(id) => ActiveStatus::ai_matches(id, |s| self.target.has(s))?,
            Operation::SetPartyMember(i) => {
                self.party.select(i);
                true
            }
            Operation::PartyMemberAlive => self.party.member(self.actor).is_some_and(|m| m.alive),
            Operation::Value(Field::PartyHp) => {
                let m = self.party.member(self.actor)?;
                return Some((f64::from(m.hp) * 100. / f64::from(m.max)) as f32);
            }
            Operation::Value(Field::Combo) => return Some(self.party.combo.count(self.now) as f32),
            Operation::Value(Field::CubeItemNumber) => return Some(self.party.cube.map_or(-1, |v| v.0) as f32),
            Operation::Value(Field::SecondType) => {
                return Some(self.party.cube.map_or(-1., |v| i32::from(v.1) as f32));
            }
            Operation::Value(Field::Hit) => {
                return Some(if self.event.is_some_and(|v| v.1) { 1. } else { -1. });
            }
            // 54626B、546277 只在用技事件同时写 26、39，546364 在攻击事件单独写 39。
            Operation::Value(Field::UseSkill) => return Some(self.skill.unwrap_or(-1) as f32),
            Operation::MyAttack(id) => {
                self.skill.or_else(|| {
                    self.event
                        .filter(|v| v.2)
                        .map(|_| r.action.getCurrentSkillIndex())
                }).unwrap_or(-1) == id
            }
            Operation::SkillCooltimeCorrection(id, rate) => {
                correct_skill(self.actor, self.base, id, rate);
                true
            }
            Operation::Value(Field::AttackSuccess) => {
                return Some(if self.event.is_some_and(|v| v.2) { 1. } else { -1. });
            }
            Operation::Value(Field::Distance) => {
                crate::global::motion::GetDistanceObject(r.position(), self.target.position(), false) >= 150
            }
            Operation::CheckSkillOn(id) => self.actor.ai_skill_on(id),
            Operation::CheckPartyBuffOn(job, id) => self
                .party
                .member(self.actor)
                .is_some_and(|m| m.buffs.has(job, id)),
            Operation::CheckUseSkill(id) => self.actor.ai_can_use_skill(id, self.now)?,
            _ => return None,
        };
        Some(i32::from(pass) as f32)
    }
}

impl Battle {
    /// 一次只允许控制席位推进 KEY 并发起击杀，收到频道 38 后停止该实例。
    pub(super) fn advance_apcs(
        &mut self,
        player: &PlayerCharacter,
        others: &[&PlayerCharacter],
        map: &CNRDMap,
        now: i32,
        deaths: &mut Vec<(MapMonster, u16)>,
    ) -> Result<()> {
        if self.apcs.is_empty() {
            return Ok(());
        }
        let scene = super::ai::Actor::snapshot(player, others, &self.monsters, &self.apcs, &self.map_actors);
        let team = self
            .apcs
            .iter()
            .filter(|a| !a.acknowledged)
            .map(|a| {
                Ok((
                    a.identity(),
                    a.team,
                    a.getAICharacterIndex(),
                    MemberHp::get(&a.player)?,
                ))
            })
            .collect::<Result<Vec<_>>>()?;
        for index in 0..self.apcs.len() {
            let (before, rest) = self.apcs.split_at_mut(index);
            let (a, after) = rest.split_first_mut().unwrap();
            if a.acknowledged || a.unsummoning() {
                continue;
            }
            a.party.scene = scene.clone();
            a.party.team = i32::from(a.team);
            a.party.size = self.roster.members.iter().flatten().count();
            // 4D1EB8..4D1EEE 第二列为零时经 +37C 查直接来源，不跟随 06 换主。
            a.party.named.clear();
            for &[_, index] in &a.ai.scripts.character.profile.party {
                if index == 0 {
                    let source = a.summoned.map(|(p, _)| p.source);
                    let member = std::iter::once(player).chain(others.iter().copied())
                        .find(|p| source.is_some() && p.runtime.network_identity == source)
                        .map(MemberHp::get).transpose()?;
                    a.party.named.push(member);
                    continue;
                }
                a.party.named.push(
                    team.iter()
                        .find(|(id, t, i, _)| {
                            *id != a.identity() && *t == a.team && i32::from(*i) == index
                        })
                        .map(|v| v.3),
                );
            }
            a.party.others.clear();
            if a.team == 0 || self.roster.groups.is_some() {
                for id in self.roster.members.iter().flatten().filter(|&&id| self.roster.group(id)==Some(a.team)) {
                    if let Some(p) = std::iter::once(player)
                        .chain(others.iter().copied())
                        .find(|p| p.runtime.network_identity == Some([0x111, *id]))
                    {
                        a.party.others.push(MemberHp::get(p)?);
                    }
                }
            }
            let target = a.target(
                player,
                others,
                &self.monsters,
                before.iter().chain(after.iter()),
                now,
            )?;
            // APC 在本帧碰撞后就提交确认。先发送对应的试探 13，接收端才能按该目标核验 05。
            if !others.is_empty()
                && IsMyControlObject(&a.player.runtime)
                && let Some(request) = a.player.runtime.pending_request()
                && let Some(id) = a.player.peer_grab_request(request.state.native_code() as u8, &request.arguments)
                && let Some(i) = self.hits.iter().position(|p|
                    p.attacker == a.identity() && p.target == id && !p.stuck)
            {
                a.outgoing.push(ObjectMessage::Hit(self.hits.remove(i)).message()?);
            }
            // +194、+168 可能在 KEY 创建阶段之前派生下一件物品。同一帧先更新的 APC 也可能刚分配编号。
            if IsMyControlObject(&a.player.runtime) && !a.player.objects.instances.is_empty() {
                a.reserve_object_ids(player);
                a.player.objects.summon_ids.extend(before.iter().filter(|b| b.master == a.master)
                    .flat_map(|b| &b.player.objects.instances).filter_map(|o| o.network_identity().map(|id| id[1])));
            }
            a.advance(target, map, now, !others.is_empty())?;
            // 两端跟随当前坐标。只有控制席维护状态九，释放和地图通行复用普通角色的对象拘束。
            if IsMyControlObject(&a.player.runtime)
                || GetState(&a.player.runtime.action)
                    == crate::character::state::CharacterState::Down
            {
                let wave = std::iter::once(player)
                    .chain(others.iter().copied())
                    .chain(before.iter().chain(after.iter()).map(|a| &a.player))
                    .find_map(|source| source.body_hold(a.identity()));
                let control = self
                    .monsters
                    .iter_mut()
                    .find_map(|m| m.take_act_control(a.identity()))
                    .unwrap_or_default();
                if a.player.runtime.update_body_hold(
                    wave.flatten(),
                    map,
                    wave.is_some() || control.held,
                    false,
                    control.down,
                ) {
                    a.player.apply_state_notification(
                        (!others.is_empty()).then_some(&mut a.outgoing),
                    )?;
                }
                if control.overturn && control.held {
                    crate::character::grab::Grab::overturn(&mut a.player.runtime)?;
                }
                if wave.flatten().is_none() {
                    a.player.runtime.apply_forced_position(control.position,map,&[])?;
                }
            }
            if a.hostile()
                && a.summoned.is_none()
                && IsMyControlObject(&a.player.runtime)
                && !a.reported
                // 4D128A → 4D24C0 → 4D25F9，倒地和状态 5 的计时完成后才提交 42。
                && a.death_finished(now)?
            {
                // 4D25CE 的缺省归属同样为 FFFF。地图机关没有角色来源，不能借用控制席。
                deaths.push((a.info.clone(), a.killer.unwrap_or(u16::MAX)));
                a.reported = true;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path="apc/fighter_ai_test.rs"]
mod fighter_ai_test;

#[cfg(test)]
include!("apc_support_test.rs");
