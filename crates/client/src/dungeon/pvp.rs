//! 通知 45 到 47 所有的决斗地图、控制角色及比赛时钟。
use dnf_game::jobs::constants::job;
use dnf_game::global::animation::{CreateAnimation, GetAnimationFrameIndex, IsEnd, ProcAnimation};
use super::*;
mod protection;
mod practice;
#[cfg(test)]
mod practice_test;
pub(super) use practice::Practice;
#[cfg(test)]
#[path = "pvp/team_render_test.rs"]
pub(super) mod team_render;
use dnf_game::animation::CNRDAnimation;
use dnf_game::character::movement::MovementDirection;
use dnf_protocol::{
    player::PlayerData,
    pvp::{Command, EMPTY, PvpRoomInfo},
};
use std::collections::BTreeMap;

/// 90cn 决斗场保护条与血槽上的保护指示共用这份精简图集。
pub(crate) const REVISION: &str = "interface2/pvp02/revision/revision.img";

/// A414C0 将个人生存战面板收至横坐标 614，原图第 3 帧仅在顶部露出可点的 Info 页签。
pub(crate) const SURVIVAL_TAB: [i32; 2] = [crate::town::VIEW_WIDTH - 614, 34];

/// 只收集当前可见且存活的参战角色，头顶坐标已包括跳跃和摄像机位移。
pub(super) struct Overhead<'a> {
    pub head: [i32; 2],
    pub view: &'a ActorView,
    pub actor_id: u16,
    pub runtime: &'a dnf_game::character::runtime::CharacterRuntime,
    pub label: crate::appearance::PlayerLabel,
    pub progress: [f64; 3],
}

/// 项目扩展。按投影从下向上排，重叠时连同姓名整体上移，保持两端相同的角色排序。
pub(super) fn draw_protection(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut crate::font::Font,
    rows: &mut [Overhead<'_>],
) -> Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let active = |row: &Overhead<'_>| row.progress.iter().any(|&used| used > 0.);
    let revision = rows.iter().any(active)
        .then(|| assets.sprite(REVISION, 3))
        .transpose()?;
    let width = |row: &Overhead<'_>| {
        if let Some(base) = &revision && active(row) {
            protection::width(base)
        } else {
            // 未进入保护时仍使用原来姓名组的避让宽度。
            71
        }
    };
    rows.sort_unstable_by_key(|r| (std::cmp::Reverse(r.head[1]), r.actor_id));
    for i in 0..rows.len() {
        let (placed, pending) = rows.split_at_mut(i);
        let row = &mut pending[0];
        // 已放好的姓名上方继续排，只有实际显示的条才占用空间。
        for other in placed {
            if (row.head[0] - other.head[0]).abs() < (width(row) + width(other)) / 2 {
                row.head[1] = row.head[1].min(other.head[1] - 16);
            }
        }
        let id = row.actor_id;
        if let Some(base) = &revision && active(row) {
            let markers = row.runtime.pvp_protection_markers(row.progress);
            scene.pvp_protection.insert(id, markers.map(|point| {
                point.map(|(current, maximum)| crate::game_ui::GaugeValue { current, maximum })
            }));
            protection::draw_revision(scene, assets, base, row)?;
        }
        let anchor = row.head;
        crate::appearance::draw_player_name(
            scene, assets, font, &format!("actor-{id}"), anchor,
            id, &row.view.character, row.label, true,
        )?;
        row.view.balloon.draw(scene, assets, font, id, anchor)?;
    }
    Ok(())
}

/// A4C94E 和 A477A0 使用 HUD 自己的 ANI 实例，原点固定在画面中心。
pub(crate) const COUNT_PATH: &str = "common/etc/animation/pvpstartcount.ani";
const START_MS: i32 = 0x1220;
const ENTER_MS: i32 = 1700;
const TURN_MS: i32 = 2700;

/// 42FC3C、A9F090、A9F0C0。阶段 1 到 12 共用从通知 47 起算的时刻。
pub(crate) mod result_time {
    pub const BANNER: i32 = 2000;
    pub const DIM: i32 = BANNER + 750 + 500 + 300;
    pub const SCORE: i32 = DIM + 500;
    pub const HOLD: i32 = SCORE + 800 + 400;
    pub const FADE: i32 = HOLD + 4000;
    pub const REWARD: i32 = FADE + 500;
    pub const END: i32 = REWARD + 500 + 4000 + 500;
    pub const OBSERVER_END: i32 = HOLD + 10000;
}

pub(super) struct Opening {
    clock: CNRDAnimation,
    age: i32,
    delay: i32,
    cues: usize,
}
impl Opening {
    /// B1CC51、B1CFD1 进入场景和擂台轮换的结束点分别为 1700 和 2700 毫秒。
    fn new(clock: CNRDAnimation, delay: i32) -> Self {
        Self {
            clock,
            age: -delay,
            delay,
            cues: 0,
        }
    }
    /// A47838、A47860、A47888、A478B0 按实际帧号依次触发一次，跨帧不漏播。
    fn advance(&mut self, age: i32, audio: &mut crate::audio::SceneAudio) -> Result<()> {
        self.age = age;
        if age < 0 || IsEnd(&self.clock) {
            return Ok(());
        }
        ProcAnimation(&mut self.clock, age)?;
        if !IsEnd(&self.clock)
            && let Some(index) = GetAnimationFrameIndex(&self.clock)
        {
            const CUES: [(usize, &str); 4] = [
                (3, "HK1_COUNT_3"),
                (7, "HK1_COUNT_2"),
                (11, "HK1_COUNT_1"),
                (15, "HK1_FIGHT"),
            ];
            while let Some(&(threshold, tag)) = CUES.get(self.cues) {
                if index < threshold {
                    break;
                }
                audio.play(tag);
                self.cues += 1;
            }
        }
        Ok(())
    }
}

pub(super) struct Battle {
    pub info: PvpRoomInfo,
    pub(super) practice: Option<Practice>,
    pub start: i32,
    opening: Opening,
    revive_start: Option<i32>,
    revive_digit: i32,
    pub finished: bool,
    end_sent: bool,
    result_start: i32,
    result_age: i32,
    pub last_attacker: u16,
    /// 受击端在 13 记录的本体接触，供随后到达的抓取确认按双方身份消费一次。
    pub(super) contacts: std::collections::BTreeSet<(u16, u16)>,
    pub(super) field: [dnf_game::passive_object::breakable::FieldContact; 8],
    dead: [bool; 8],
    turn: [u8; 2],
    candidate: [bool; 8],
    request_pending: bool,
    /// 5497DE 的镜头目标，供场景跟随和 A53148 的头像高亮共用。
    focus: Option<u8>,
    lives: [u8; 8],
    life_limit: u8,
    kills: [u32; 8],
    info_open: bool,
    info_key: bool,
    info_at: i32,
    protected_until: [Option<i32>; 8],
    heartbeat: i32,
    duration: u32,
    timeout_sent: bool,
}
impl Battle {
    /// 个人战以角色区分，组队战使用房间阵营。角色、装备光环和 OBJ 共用同一编号。
    pub(super) fn team(&self, id: u16) -> Result<u16> {
        self.info.group(id).map(u16::from).context("invalid PVP group")
    }

    /// A2EFD0 判断观察席。B1DD5C 等待窗口关闭，再经 B1DE98 发送一次结束命令。
    pub(super) fn update_result(&mut self, now: i32, seat: Option<u8>) -> bool {
        self.result_age = now.wrapping_sub(self.result_start).max(0);
        if !self.end_sent && self.result_age >= self.result_end(seat) + 1000 {
            self.end_sent = true;
            return true;
        }
        false
    }
    /// 观察席延长成绩表停留，不进入自身胜点与经验值显示。
    fn result_end(&self, seat: Option<u8>) -> i32 {
        if seat.is_some_and(|i| self.info.seats.changes[usize::from(i)].team > 2) {
            result_time::OBSERVER_END
        } else {
            result_time::END
        }
    }
    /// 观察席与参战席共享地址表，观察者没有可被命中的战斗实体。
    pub fn observes(&self, id: u16) -> bool {
        self.info.seat(id).is_none_or(|s| {
            self.info.seats.changes[s].team > 2
                || (self.info.state.mode == 2 && !self.turn.contains(&(s as u8)))
        })
    }
    /// 频道确认死亡后停止命中与输入，保留对象到结果界面结束。
    pub fn can_control(&self, id: u16) -> bool {
        self.started()
            && !self.observes(id)
            && self.info.seat(id).is_some_and(|s| !self.dead[s])
    }
    /// B1D501 练习直接进入阶段 8，不经过正式比赛的倒数和开场冷却。
    fn started(&self) -> bool {
        self.opening.age >= if self.practice.is_some() { 0 } else { START_MS }
    }
    /// 47 之后保留动作输入，不再接受新的命中或计分。
    pub fn live(&self, id: u16) -> bool {
        !self.finished && self.can_control(id)
    }
    /// 46 是按席位确认的死亡。擂台换人和比赛结算后仍可收到死者在途的状态与生命包。
    pub(super) fn confirmed_dead(&self, id: u16) -> bool {
        self.info.seat(id).is_some_and(|i| self.dead[i])
    }
    /// 132 重建角色后的保护期内，旧生命的致死消息不能把新角色再打死。
    pub(super) fn reviving(&self, id: u16, now: i32) -> bool {
        self.info.seat(id).is_some_and(|i| {
            self.protected_until[i].is_some_and(|until| now.wrapping_sub(until) < 0)
        })
    }
    /// B1DBC7 比赛从开场倒数结束后才开始扣时间，溢出的帧时差保留。
    pub(super) fn update_clock(
        &mut self,
        now: i32,
        finale: &finale::Finale,
        audio: &mut crate::audio::SceneAudio,
        local: &mut dnf_game::jobs::player::PlayerCharacter,
    ) -> Result<i32> {
        let elapsed = now.wrapping_sub(self.start);
        if self.practice.is_some() {
            self.opening.age = elapsed;
            return Ok(elapsed.max(0));
        }
        let counting = self.opening.age < START_MS;
        self.opening
            .advance(elapsed.saturating_add(START_MS), audio)?;
        if counting && elapsed >= 0 {
            local.pvp_start_cool_times(finale.at(self.start).0)?;
        }
        let digit = self.revive_start.map_or(0, |start| {
            (3999 - now.wrapping_sub(start).clamp(0, 3999)) / 1000
        });
        if digit > 0 && self.revive_digit != digit {
            audio.play("MAP_COUNTDOWN");
        }
        self.revive_digit = digit;
        Ok(elapsed.max(0))
    }
    /// 434EC6、434ED6 的 2500 毫秒保护在双方命中入口都生效。
    pub fn hittable(&self, id: u16, now: i32) -> bool {
        self.participation(id, now) == dnf_game::character::runtime::PvpParticipation::Active
    }

    /// 复活角色先回到场上，再由保护时钟单独限制命中。
    fn participation(&self, id: u16, now: i32) -> dnf_game::character::runtime::PvpParticipation {
        use dnf_game::character::runtime::PvpParticipation;
        if !self.live(id) {
            PvpParticipation::OffField
        } else if self.reviving(id, now) {
            PvpParticipation::Protected
        } else {
            PvpParticipation::Active
        }
    }

    /// 56BF10、4DF210 分别登记阵营和场上身份，观察和保护均不改变阵营。
    pub(super) fn install_participation(&self, actor: &mut ActiveCharacter, now: i32) -> Result<()> {
        let runtime = &mut actor.player.runtime;
        runtime.pvp_group = Some(self.team(actor.actor_id)?);
        runtime.pvp_participation = self.participation(actor.actor_id, now);
        Ok(())
    }
    /// 团队生存战按队扣次数，个人生存战按席位扣次数。
    fn pool(&self, i: usize) -> usize {
        if self.info.state.mode == 4 {
            usize::from(self.info.seats.changes[i].team.saturating_sub(1))
        } else {
            i
        }
    }
    /// MAP 的三组区域分别交给个人、红队、蓝队，位置由共用足迹检查修正。
    fn area(info: &PvpRoomInfo, map: &dnf_pvf::town::Map, id: u16) -> Result<[i32; 4]> {
        let index = info.seat(id).context("missing PVP player")?;
        let team = info.seats.changes[index].team;
        let areas = map.pvp_start_area.context("missing PVP start area")?;
        let offset = if team <= 2 { usize::from(team) * 4 } else { 0 };
        Ok(areas[offset..offset + 4].try_into()?)
    }
    /// 远端和本机都按真实座位、角色编号与当前地图初始化。
    pub fn prepare(
        &self,
        assets: &Assets,
        actor: &mut ActiveCharacter,
        room: &Room,
        map: &dnf_pvf::town::Map,
        now: i32,
    ) -> Result<()> {
        actor.player.enter_pvp(&assets.pvf)?;
        actor.player.runtime.set_pvp_standing_protection(true);
        let area = Self::area(&self.info, map, actor.actor_id)?;
        let point = room.spawn_at(actor.actor_id, actor.player.runtime.footprint, area)?;
        actor.enter_equipment(room.start.map_random_seed, now)?;
        party::place(room, actor, now, point)?;
        self.face(actor);
        Ok(())
    }
    /// 两队从各自出生侧面向场内。
    fn face(&self, actor: &mut ActiveCharacter) {
        if let Some(i) = self.info.seat(actor.actor_id) {
            actor.player.runtime.resources.facing = if self.info.seats.changes[i].team == 2 {
                MovementDirection::Left
            } else {
                MovementDirection::Right
            };
        }
    }
}
impl DungeonScene {
    /// 由地图登记表加载场景并安装同房的角色，无需伪造地下城选图通知。
    pub(crate) fn load_pvp(
        assets: &mut Assets,
        catalog: &MapCatalog,
        active: &mut ActiveCharacter,
        characters: &BTreeMap<u16, Character>,
        data: &PlayerData,
        info: PvpRoomInfo,
        map_id: u16,
        duration: u32,
        now: i32,
    ) -> Result<Self> {
        for bundle in SHARED_MAP_RESOURCES.iter().copied().chain([
            "dungeon-pvp-objects-resources.json",
            "pvp-ui-resources.json",
            "pvp-match-resources.json",
            "pvp-bar-resources.json",
            "pvp-90cn-resources.json",
        ]) {
            assets.mount(bundle)?;
        }
        // 直接进入决斗场也要能解析战斗法师的 IMG。复用已打包的炫纹、流星闪影击和公共特效。
        if characters.values().any(|c| i32::from(c.job) == job::MAGE && c.grow_type()==3) {
            for bundle in [
                "battle-mage-resources.json", "mage-resources.json", "skill-quickslot-resources.json",
                "dungeon-noirpera-apc-resources.json", "equipment-effect-resources.json",
                "hundredsword-resources.json", "illusion-resources.json",
            ] {
                assets.mount(bundle)?;
            }
        }
        // 直接进场也会出现使魔、粉末、变异召唤及觉醒工厂。挂载 IMG 原来所在的清单，不在魔道包重复存放。
        if characters.values().any(|c| i32::from(c.job) == job::MAGE && c.grow_type()==4) {
            for bundle in [
                "witch-resources.json", "mage-resources.json", "elementalist-resources.json",
                "common-skill-resources.json", "dungeon-noirpera-apc-resources.json",
                "dungeon-monster-actions-resources.json", "dungeon-monster-equipment-resources.json",
                "dungeon-monsters-resources.json",
            ] {
                assets.mount(bundle)?;
            }
        }
        let local = active.actor_id;
        let index = info.seat(local).context("not seated")?;
        let identity = characters
            .get(&local)
            .context("missing local identity")?;
        let details = data.local_details().context("missing PVP details")?;
        let character = crate::characters::equipped_character(identity, details)?;
        let registered = catalog.maps.get(&map_id).context("unknown PVP map")?;
        let map = &registered.map;
        let area = Battle::area(&info, map, local)?;
        let mut context = dnf_game::passive_object::visibility::ObjectScene::default();
        context.receive_rooms(local, std::slice::from_ref(&info));
        let mut world = MapScene::load_in_scene(
            assets,
            registered.path.clone(),
            map.clone(),
            vec![],
            None,
            context,
        )?;
        // 通知 45 直接装入对战 MAP，绕过地下城的装图入口。只展开视野，不预留等待室面板。
        if crate::town::mobile::active() {
            world.enable_mobile_view(assets)?;
            world.prepare_trimmed_backdrop(assets)?;
        }
        let entry = DungeonEntry::pvp(
            map_id, world.collision_map().clone(), area, info.state.room, world.shadow_type,
        );
        let remote = info
            .seats
            .changes
            .iter()
            .copied()
            .filter(|s| s.actor != EMPTY && s.actor != local)
            .collect::<Vec<_>>();
        let lives = dnf_protocol::pvp::survival_lives(info.state.mode, remote.len() + 1)
            .unwrap_or_default();
        let clip = assets.game_animation(COUNT_PATH)?;
        ensure!(
            clip.duration_ms() == START_MS,
            "PVP countdown does not match native interval"
        );
        let battle = Battle {
            practice: None,
            lives: [lives; 8],
            life_limit: lives,
            kills: [0; 8],
            info_open: false,
            info_key: false,
            info_at: -120,
            turn: [dnf_protocol::pvp::OPEN; 2],
            candidate: [false; 8],
            request_pending: false,
            focus: None,
            protected_until: [None; 8],
            heartbeat: now,
            info,
            start: now.wrapping_add(ENTER_MS + START_MS),
            opening: Opening::new(CreateAnimation(clip, 0)?, ENTER_MS),
            revive_start: None,
            revive_digit: 0,
            finished: false,
            end_sent: false,
            result_start: 0,
            result_age: 0,
            field: Default::default(),
            dead: [false; 8],
            last_attacker: EMPTY,
            contacts: Default::default(),
            duration,
            timeout_sent: false,
        };
        active.install_pvp(&assets.pvf, &character, details, data.stats_outdated)?;
        active.player.enter_pvp(&assets.pvf)?;
        active.player.runtime.set_pvp_standing_protection(true);
        let mut scene = Self::load_battle(
            assets,
            entry,
            catalog,
            active,
            character,
            now,
            0,
            Some((Some(battle), world)),
        )?;
        scene.local_seat = Some(index.try_into()?);
        scene.pvp.as_ref().unwrap().face(active);
        for seat in remote {
            scene.install_remote(assets, seat.actor, seat.seat, characters, data, now)?;
        }
        for actor in std::iter::once(active).chain(scene.others.iter_mut().map(|m| &mut m.active)) {
            actor.player.runtime.hp.pvp_decrease = Some(0);
        }
        scene.update_pvp_focus();
        Ok(scene)
    }
    /// B022E0 按实际分配到的角色对象安装 B2、B3，未入座角色与普通地下城不参与突袭。
    pub(crate) fn sync_assault_power_up(
        &mut self, mut sync: impl FnMut(&mut ActiveCharacter) -> Result<bool>,
    ) -> Result<bool> {
        let Some(pvp) = self.pvp.as_ref() else { return Ok(false) };
        let mut changed = false;
        for member in &mut self.others {
            if !pvp.observes(member.active.actor_id) {
                changed |= sync(&mut member.active)?;
            }
        }
        Ok(changed)
    }
    /// 普通死亡由受击者自己上报，只有房主在超时后提交按网络席位排列的数值。
    pub(super) fn pvp_reports(&mut self, active: &ActiveCharacter, now: i32) -> Result<()> {
        let p = self.pvp.as_mut().unwrap();
        if p.finished || p.practice.is_some() {
            return Ok(());
        }
        // B1DF0E 发送空心跳，B1DF21 重装十秒计时器。
        if now.wrapping_sub(p.heartbeat) >= 10_000 {
            self.commands.push(Command::HeartBeat.body()?);
            p.heartbeat = now;
        }
        if !self.death_sent && p.live(active.actor_id) && active.player.runtime.death_report_due() {
            self.commands.push(Command::Die(p.last_attacker).body()?);
            self.death_sent = true;
        }
        if !p.timeout_sent
            && self.local_seat == Some(p.info.state.host)
            && now.wrapping_sub(p.start).max(0) as u32 >= p.duration
        {
            let mut values = [0; 8];
            for actor in std::iter::once(active).chain(self.others.iter().map(|m| &m.active)) {
                if let Some(i) = p.info.seat(actor.actor_id)
                    && !p.observes(actor.actor_id)
                {
                    values[i] = actor
                        .player
                        .runtime
                        .hp
                        .pvp_decrease
                        .context("missing PVP HP total")?;
                }
            }
            self.commands.push(Command::TimeOut(values).body()?);
            p.timeout_sent = true;
        }
        Ok(())
    }
    /// 46 只计一次。频道早于 0C、14 时先同步零生命，倒地和死亡动作仍按控制端 05 顺序执行。
    pub(crate) fn pvp_death(&mut self, local: &mut ActiveCharacter, seat: u8, killer: u8, now: i32) -> Result<()> {
        let p = self.pvp.as_mut().context("PVP death outside battle")?;
        let index = usize::from(seat);
        let row = p.info.seats.changes.get(index).context("invalid dead seat")?;
        let id = row.actor;
        if id == EMPTY || row.team > 2 || p.dead[index] || p.finished {
            return Ok(());
        }
        if self.local_seat != Some(seat)
            && let Some(member) = self.others.iter_mut().find(|m| m.active.actor_id == id)
        {
            let actor = &mut member.active.player.runtime;
            if !actor.hp.dead {
                actor.assign_hp(0, true);
            }
        }
        p.dead[index] = true;
        // 生存战和多人战中，已经死亡的攻击者不能继续作为下一份 58 的来源。
        if p.last_attacker == id {
            p.last_attacker = EMPTY;
            // 两端同时上报时，若先收到对方的 46，原来源已失效。仅在本席尚未确认时
            // 允许以无来源重报一次，已确认的本席仍由 live 门阻止重复计分。
            if self.local_seat.is_some_and(|s| !p.dead[usize::from(s)]) {
                self.death_sent = false;
            }
        }
        p.contacts.retain(|&(a, b)| a != id && b != id);
        if let Some(kills) = p.kills.get_mut(usize::from(killer)) {
            *kills = kills.saturating_add(1);
        }
        p.field[index] = Default::default();
        let pool = p.pool(seat as usize);
        p.lives[pool] = p.lives[pool].saturating_sub(1);
        if self.local_seat == Some(seat) && p.lives[pool] > 0 {
            p.revive_start = Some(now);
            p.revive_digit = 0;
        }
        // 频道 46 先于 0C 时已补写 HP。必须在 124 替换场上席、47 封存名册之前消费。
        self.collect_pvp_strike(local);
        self.update_pvp_focus();
        Ok(())
    }
    /// 132 第二个字节交给 B1A140 → 48F820，不由各端另行抽取出生位置。
    pub(crate) fn pvp_revive(
        &mut self,
        local: &mut ActiveCharacter,
        seat: u8,
        seed: u8,
        now: i32,
    ) -> Result<()> {
        let now = self.combat.finale.at(now).0;
        let p = self.pvp.as_mut().context("revive without PVP")?;
        let i = seat as usize;
        let Some(s) = p.info.seats.changes.get(i) else {
            return Ok(());
        };
        if !matches!(p.info.state.mode, 3 | 4) || p.finished || !p.dead[i] || s.team > 2 {
            return Ok(());
        }
        let actor = if s.actor == local.actor_id {
            local.player.pvp_start_cool_times(now)?;
            p.revive_start = None;
            p.revive_digit = 0;
            self.death_sent = false;
            p.last_attacker = EMPTY;
            local
        } else {
            let m = self
                .others
                .iter_mut()
                .find(|m| m.active.actor_id == s.actor)
                .context("missing revival actor")?;
            m.last_hit = None;
            m.motion = None;
            &mut m.active
        };
        let room = self.entry.room().context("no map for revival")?;
        let area = Battle::area(&p.info, &self.world.map, s.actor)?;
        let point = room.spawn_seeded(seed.into(), actor.player.runtime.footprint, area)?;
        actor.effects.fairy_changes.clear();
        actor.player.revive(1)?;
        // 46、132 早于远端死亡动作时也恢复 4EF887 关闭的受击框。
        actor.player.runtime.hit_enabled = true;
        party::place(room, actor, now, point)?;
        p.face(actor);
        p.dead[i] = false;
        p.protected_until[i] = Some(now.wrapping_add(2500));
        self.update_pvp_focus();
        self.refresh_peer_state();
        Ok(())
    }
    /// 124 轮次只更新当前在场的两名角色，替补保留技能与剩余生命。
    pub(crate) fn pvp_turn(&mut self, body: &[u8], now: i32) -> Result<()> {
        let p = self.pvp.as_mut().context("turn outside PVP")?;
        let turn = dnf_protocol::pvp::PvpTurn::parse(body, &p.info)?;
        p.contacts.clear();
        p.turn = turn.active;
        // 435013 → B1CF00 在新轮次清空 +108 的八个标志，包括未被选中的报名者。
        p.candidate.fill(false);
        p.request_pending = false;
        p.opening = Opening::new(CreateAnimation(p.opening.clock.clip.clone(), 0)?, TURN_MS);
        p.start = now.wrapping_add(TURN_MS + START_MS);
        p.last_attacker = EMPTY;
        p.timeout_sent = false;
        self.update_pvp_focus();
        self.refresh_peer_state();
        Ok(())
    }
    /// 125 与 B1A780 一致，申请和取消均翻转本席标记。
    pub(crate) fn pvp_candidate(&mut self, seat: u8) -> Result<()> {
        let p = self.pvp.as_mut().context("not in PVP")?;
        let flag = p
            .candidate
            .get_mut(seat as usize)
            .context("invalid PVP candidate")?;
        *flag = !*flag;
        if self.local_seat == Some(seat) {
            p.request_pending = false;
        }
        Ok(())
    }
    /// 122 为翻转命令，收到本席 125 之前不能因长按或第二根手指重复提交。
    pub(crate) fn request_fight(&mut self) -> Result<bool> {
        if !self.pvp_waiting() {
            return Ok(false);
        }
        let p = self.pvp.as_mut().context("missing PVP battle")?;
        if !p.request_pending {
            self.commands.push(Command::RequestFight.body()?);
            p.request_pending = true;
        }
        Ok(true)
    }

    /// 取消后五秒内重报只收到失败应答，没有席位广播可解除等待。
    pub(crate) fn request_fight_failed(&mut self) {
        if let Some(p) = &mut self.pvp {
            p.request_pending = false;
        }
    }

    /// 只有擂台待战且存活的队员可以报名，当前参战者继续用原来的技能键。
    pub(crate) fn pvp_waiting(&self) -> bool {
        self.pvp.as_ref().is_some_and(|p| {
            p.info.state.mode == 2
                && !p.finished
                && self.local_seat.is_some_and(|s| {
                    !p.turn.contains(&s)
                        && !p.dead[s as usize]
                        && p.info.seats.changes[s as usize].team <= 2
                })
        })
    }
    /// A529B0 从当前战场取得席位，结算阶段保留该局名册。
    pub(crate) fn pvp_room(&self) -> Option<&PvpRoomInfo> {
        self.pvp.as_ref().map(|p| &p.info)
    }

    /// A52E68 与 A533DF 读取 +2E48。B1D2AE 在替补待战时置位，46 置位，132 复位。
    pub(crate) fn pvp_bar_observer(&self, actor: u16) -> bool {
        self.pvp
            .as_ref()
            .is_some_and(|p| p.observes(actor) || p.confirmed_dead(actor))
    }

    /// 进入观察、死亡、复活和换人时更新目标。B1A53C 仅在原目标退出时重新选择。
    fn update_pvp_focus(&mut self) {
        let (Some(p), Some(seat)) = (&mut self.pvp, self.local_seat) else {
            return;
        };
        let local = p.info.seats.changes[usize::from(seat)];
        let dead = p.dead[usize::from(seat)];
        if !dead && !p.observes(local.actor) {
            p.focus = None;
            return;
        }
        let previous = p.focus;
        p.focus = self
            .others
            .iter()
            .filter(|m| {
                !p.observes(m.active.actor_id)
                    && !p.dead[usize::from(m.seat)]
                    && !m.active.player.runtime.hp.dead
            })
            .min_by_key(|m| {
                let later = if dead || previous.is_some() {
                    // B1A3F0、B1A549 → 54A250 先查本组，再按席号查其他在场者。
                    p.info.group(m.active.actor_id) != local.group()
                } else {
                    // B1BB59 → 4DF790(0) 首次观察从本人的下一席向前循环查找。
                    m.seat <= seat
                };
                (previous != Some(m.seat), later, m.seat)
            })
            .map(|m| m.seat);
    }

    /// A53148 比较当前镜头目标，其他席位复活不改变本席正在观察的角色。
    pub(crate) fn pvp_camera_target(&self) -> Option<&ActiveCharacter> {
        let seat = self.pvp.as_ref()?.focus?;
        self.others
            .iter()
            .find(|m| m.seat == seat)
            .map(|m| &m.active)
    }

    /// B1A5E0 按通知 124 登记的两个出战席判断。
    pub(crate) fn pvp_turn_mark(&self, seat: u8) -> bool {
        self.pvp
            .as_ref()
            .is_some_and(|p| p.info.state.mode == 2 && p.turn.contains(&seat))
    }

    /// 擂台 HUD 与空格操作共用通知 125 确认过的报名状态。
    pub(crate) fn pvp_registered(&self, seat: u8) -> bool {
        self.pvp
            .as_ref()
            .is_some_and(|p| p.candidate[seat as usize])
    }
    /// A49D89、A416F0 仅在个人生存战响应 End 按下沿，滑动期间不反转。
    pub(crate) fn survival_key(&mut self, down: bool) -> bool {
        let Some(p) = self
            .pvp
            .as_mut()
            .filter(|p| p.info.state.mode == 3 && !p.finished)
        else {
            return false;
        };
        if down
            && !p.info_key
            && p.opening.age >= START_MS
            && p.opening.age.saturating_sub(p.info_at) >= 120
        {
            p.info_open = !p.info_open;
            p.info_at = p.opening.age;
        }
        p.info_key = down;
        true
    }
    /// A414C0 在 120 毫秒内将信息窗在 614 和 444 两个端点之间移动。
    pub(crate) fn survival_panel(&self) -> Option<(i32, u8)> {
        let p = self
            .pvp
            .as_ref()
            .filter(|p| p.info.state.mode == 3 && self.pvp_started())?;
        let step = p.opening.age.saturating_sub(p.info_at).clamp(0, 120);
        let travel = 170 * step / 120;
        Some((
            if p.info_open {
                614 - travel
            } else {
                444 + travel
            },
            p.life_limit,
        ))
    }
    /// A41644 以击败次数和初始次数减去剩余次数绘制两个统计。
    pub(crate) fn survival_record(&self, seat: u8) -> Option<(u32, u8)> {
        let p = self.pvp.as_ref()?;
        let i = usize::from(seat);
        Some((
            *p.kills.get(i)?,
            p.life_limit.saturating_sub(*p.lives.get(i)?),
        ))
    }
    /// 生存战的剩余次数按参战席或队伍取值。
    pub(crate) fn pvp_indicator(&self, seat: u8) -> Option<u8> {
        let p = self.pvp.as_ref()?;
        let i = seat as usize;
        match p.info.state.mode {
            3 | 4 => Some(p.lives[p.pool(i)]),
            _ => None,
        }
    }
    /// 通知 47 封存胜负和比分，角色时钟保持连续。
    pub(crate) fn pvp_finish(&mut self, now: i32) {
        if let Some(p) = &mut self.pvp {
            if !p.finished {
                p.result_start = now;
                p.finished = true;
            }
        }
    }
    /// B1DE98 后的 +E4。只有发过命令 60 并收到等待状态，才能切回待机地图。
    pub(crate) fn pvp_end_sent(&self) -> bool {
        self.pvp.as_ref().is_some_and(|p| p.end_sent)
    }
    /// 结算使用开战时的席位和队别，不能被提前收到的新房间名册覆盖。
    pub(crate) fn pvp_result_room(&self) -> Option<&PvpRoomInfo> {
        self.pvp.as_ref().filter(|p| p.finished).map(|p| &p.info)
    }
    /// A9F107 以结果通知为起点，独立于冻结的比赛时钟。
    pub(crate) fn pvp_result_age(&self) -> i32 {
        self.pvp.as_ref().map_or(0, |p| p.result_age)
    }
    /// B1CC12、B1CEB0、B1CF82 的换场遮罩，交给公共 MonoLayer 绘制。
    pub(super) fn pvp_fade(&self) -> Option<u8> {
        let p = self.pvp.as_ref()?;
        if p.finished {
            let age = p.result_age - p.result_end(self.local_seat);
            return Some(if age < 1000 {
                age.max(0) * 255 / 1000
            } else {
                (1700 - age).max(0) * 255 / 700
            } as u8);
        }
        let delay = p.opening.delay;
        let elapsed = p.opening.age.saturating_add(delay);
        let fade = if elapsed >= delay || (delay == TURN_MS && elapsed < 1000) {
            0
        } else if elapsed < delay - 700 {
            elapsed.max(0) * 255 / (delay - 700)
        } else {
            (delay - elapsed) * 255 / 700
        };
        Some(fade as u8)
    }
    /// A439B0 只在实际交战期间画生存战次数。
    pub(crate) fn pvp_started(&self) -> bool {
        self.pvp
            .as_ref()
            .is_some_and(|p| !p.finished && p.started())
    }
    /// 粗血条每轮开场先列角色名。沿用 A0D1C0 的两秒切换间隔，两侧共用本轮比赛时钟。
    pub(crate) fn pvp_show_job_title(&self) -> bool {
        self.pvp.as_ref().is_some_and(|p| {
            let age = p.opening.age.saturating_sub(if p.practice.is_some() { 0 } else { START_MS }).max(0);
            age / 2_000 % 2 == 1
        })
    }
    /// A48C60 的计时器以毫秒为输入，普通模式显示至百分之一秒。
    pub(crate) fn pvp_remaining(&self) -> Option<u32> {
        let p = self.pvp.as_ref()?;
        if p.practice.is_some() { return None; }
        Some(
            p.duration.saturating_sub(
                if p.finished {
                    p.result_start.wrapping_sub(p.start).max(0) as u32
                } else {
                    p.opening.age.saturating_sub(START_MS).max(0) as u32
                }
            ),
        )
    }
    /// A48EB1 和 A48F1A 始终只画当轮正在播放的开场动作。
    pub(crate) fn pvp_count(&self) -> Option<&CNRDAnimation> {
        let p = self.pvp.as_ref()?;
        if p.practice.is_some() { return None; }
        let opening = &p.opening;
        (opening.age >= 0
            && opening.age < START_MS
            && GetAnimationFrameIndex(&opening.clock).is_some()
            && !IsEnd(&opening.clock))
            .then_some(&opening.clock)
    }
    /// A48E59 只显示本机等待复活的三、二、一。
    pub(crate) fn pvp_revive_digit(&self) -> Option<i32> {
        self.pvp.as_ref().map(|p| p.revive_digit).filter(|n| *n > 0)
    }
    /// 回放读取实际比赛时钟和角色动作门，不能通过此接口改变比赛。
    pub(super) fn inspect_pvp(&self, active: &ActiveCharacter) -> Option<serde_json::Value> {
        let p = self.pvp.as_ref()?;
        let r = &active.player.runtime;
        let initial = r.skills.skills.values()
            .filter(|s| s.level > 0 && s.start_cool_time_ms(-1) > 0)
            .map(|s| (s.index, [s.start_cool_time_ms(-1), s.cool_time_end_ms.wrapping_sub(r.resources.now_ms).max(0)]))
            .collect::<std::collections::BTreeMap<_, _>>();
        Some(
            serde_json::json!({"mode":p.info.state.mode,"opening_ms":p.opening.age,
            "practice":self.inspect_practice(active),
            "initial_cool_times":initial,
            // 离屏核对天平结算后实际用于 4CA6DA 和 4CA87A 的重量与重力，同时保留两端动作副本。
            "launch": std::iter::once((active, self.previous.map(|(motion, _)| motion)))
                .chain(self.others.iter().map(|m| (&m.active, m.motion)))
                .filter(|(a, _)| !p.observes(a.actor_id))
                .map(|(a, motion)| {
                    let actor = &a.player.runtime;
                    let attributes = &actor.resources.attributes;
                    (a.actor_id, serde_json::json!({
                        "weight": attributes.weight,
                        "lift": actor.resources.motions.attack.lift_up,
                        "z": actor.physics.axes[2],
                        // 04h 本端最后发出的运动记录、远端最后验收通过的记录。两端取样可能相差一帧。
                        "motion_z": motion.map(|m| (m.position[2], m.velocity[2], m.acceleration[2])),
                        "z_rank": actor.skills.skills.get(&a.player.z_skill()).map(|s| s.level),
                    }))
                }).collect::<BTreeMap<_, _>>(),
            "protection": std::iter::once(active).chain(self.others.iter().map(|m| &m.active))
                .filter(|a| !p.observes(a.actor_id))
                .map(|a| (a.actor_id, a.player.runtime.pvp_protection_progress().ok()))
                .collect::<BTreeMap<_, _>>(),
            "standing_protection": std::iter::once(active).chain(self.others.iter().map(|m| &m.active))
                .filter(|a| !p.observes(a.actor_id))
                .map(|a| (a.actor_id, a.player.runtime.pvp_standing_protection_progress().ok()))
                .collect::<BTreeMap<_, _>>(),
            "fields":std::iter::once(active).chain(self.others.iter().map(|m|&m.active))
                .flat_map(|m|&m.player.objects.instances)
                .filter(|o|!o.dead && (o.fairy().is_some() || matches!(o.definition.index,48012|48045)))
                .map(|o|(o.local_identity(),o.definition.index,o.position())).collect::<Vec<_>>(),
            "fairy_changes":active.effects.fairy_changes,
            "movement":r.attributes.integer("[move speed]").ok(),
            "jump":r.attributes.integer("[jump power]").ok(),
            "frame":self.pvp_count().and_then(|c|c.frame),"voices":p.opening.cues,
            "remaining_ms":self.pvp_remaining(),
            "battle_ms":r.resources.now_ms,"hit_layers":self.impacts.impacts.inspect(),
            "revival":p.revive_digit,"playing":p.live(active.actor_id),"finished":p.finished,"result_ms":p.result_age,"panel":self.survival_panel(),"kills":p.kills,"fade":self.pvp_fade()}),
        )
    }
}
