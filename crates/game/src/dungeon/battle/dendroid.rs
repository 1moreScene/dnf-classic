//! CNDendroidBasic。+3008 为扎根种类，+3064 在树魔读条完成后才接管防御。
use dnf_pvf::equipment::change_status as stat;
use crate::global::animation::{GetAnimationFrameIndex, GetFrameStartTime, IsEnd};
use crate::global::object::IsBoss;
use super::*;
use crate::combat::defense_response::DefenseResponse;
use dnf_protocol::peer::{
    ObjectDirection, ParticleMovement, PassiveObjectPacket, StationaryObjectPacket, WarningData,
};

/// 7BB590、7BB630、7BB6D0 共用 7BB4B0。
pub(super) fn family(id: u16) -> bool {
    matches!(id, 500..=502)
}

pub(super) struct Parameters {
    seed: Projectile,
    charges: i32,
    cast: i32,
    needle: u16,
    end_of_casting: Option<crate::passive_object::EffectClip>,
}

impl Parameters {
    /// 81B11F、8191C0、8191E0、819330。前两列并不决定 81B125 写入的抓取次数。
    pub(super) fn load(pvf: &Archive, id: u16, mob: &Doc) -> Result<Option<Box<Self>>> {
        let (charges, cast, needle) = match id {
            500 => (3, 0, 30038),
            501 => {
                let row = mob.field("[int data]")?;
                (row.integer(4)?, row.integer(3)?, 30039)
            }
            502 => (9999, 0, 30040),
            _ => return Ok(None),
        };
        Ok(Some(Box::new(Self {
            seed: Projectile::load(
                pvf,
                mob.field("[int data]")?.integer(2)?.try_into()?,
                "monster/dendroid/particle/seed.ptl",
            )?,
            charges,
            cast,
            needle,
            end_of_casting: (cast > 0)
                .then(|| {
                    crate::passive_object::EffectClip::load(
                        pvf,
                        crate::character::casting::END_OF_CASTING,
                    )
                })
                .transpose()?,
        })))
    }
}

#[derive(Default)]
pub(super) struct Instance {
    root: i32,
    charges: i32,
    cast_done: bool,
    gauge_start: Option<i32>,
    healing: bool,
    fire: bool,
    fires: u32,
    flowers: bool,
    pub(super) splash: Option<([i32; 3], bool)>,
    counter: counter::ObjectCounter,
    remote_counter: Option<i32>,
    aim: Option<[i32; 2]>,
    next: usize,
    received: u8,
    sound: bool,
    walking: bool,
    seeds: u8,
    bursts: u32,
    received_gravity: Option<i32>,
}
impl Instance {
    /// 模板只保存初值，扎根可用次数不因换动作而恢复。
    pub(super) fn new(p: &Parameters) -> Box<Self> {
        Box::new(Self {
            charges: p.charges,
            ..Self::default()
        })
    }
}

/// 7B4270 的旧计数与待发事件分别保存，同一帧内可能连续受到多次攻击。
#[derive(Default)]
pub(super) struct Gardener {
    count: u32,
    pending: u32,
    plants: u8,
    created: u8,
}
impl Gardener {
    /// 93F9D0 使用房间随机数，达到上限后仍有命令反馈。
    fn hit(&mut self, seed: u32, controller: bool) {
        if crate::random::room_random(seed, 0x54a8a9f, 100) >= 10 {
            return;
        }
        if self.count < 3 && controller && self.created + self.plants < 3 {
            self.plants += 1;
        }
        self.count = self.count.saturating_add(1);
        self.pending = self.pending.saturating_add(1);
    }
    /// 空队列不构造物件。
    pub(super) fn pending(&self) -> bool {
        self.pending != 0
    }
}

/// 81B540、81B750 中树精的扎根和拔根使用怪物自定义动作槽。
pub(super) const ROOT_SLOT: usize = 2;
const UPROOT_SLOT: usize = 3;
pub(super) const ROOT: u8 = super::FIRST_CUSTOM_STATE + ROOT_SLOT as u8;
pub(super) const UPROOT: u8 = super::FIRST_CUSTOM_STATE + UPROOT_SLOT as u8;
const FREE: i32 = 0;
const ATTACK_ROOT: i32 = 1;
const HEAL_ROOT: i32 = 2;

impl Monster {
    /// 818BB0、818C00。原地扎根时不重选移动方向或主动转身。
    pub(super) fn rooted(&self) -> bool {
        self.root_kind() != FREE
    }
    /// 81B7FD 取 05 的首个参数。
    pub(super) fn root_kind(&self) -> i32 {
        self.tree.as_ref().map_or(FREE, |t| t.root)
    }

    /// 81A167…81A195 覆盖两个受击主体和待机主体。退出时原模板无需反向修改。
    pub(super) fn tree_body(&self, state: State) -> Option<usize> {
        let t = self.tree.as_ref()?;
        match state {
            State::Custom(ROOT_SLOT) => Some(0),
            State::Custom(UPROOT_SLOT) => Some(1),
            State::Waiting if t.cast_done => Some(7),
            State::Knockback(i) if t.cast_done => Some(2 + i),
            _ => None,
        }
    }

    /// 81A19B、81A3D0。只改原表的启用位，保留已开始的冷却。
    fn tree_slots(&mut self, rooted: bool) {
        // +228 / +22C 操作 [fixture]。受击、牵引、风场和抓取都查同一个实例类别。
        let position = self.position();
        self.data.display.change_category(
            &mut self.dynamic_display,
            &mut self.fixed_origin,
            position,
            24,
            rooted,
        );
        // 81A338、81A919 与 81A568 在 7A6880(3)+40 上加减 1.0，保留其它倍率。
        let current = self.native_multipliers.get(&stat::VITALITY).copied().unwrap_or(1.);
        self.set_native_attribute_multiplier(stat::VITALITY, current + if rooted { 1. } else { -1. });
        if rooted {
            self.walking_velocity = [0.; 2];
        }
        let attack = self.root_kind() == ATTACK_ROOT;
        for (i, s) in self.data.skills.iter().enumerate() {
            self.attack_timers[i].set_enabled(if rooted {
                s.index >= 3 && attack
            } else {
                s.index < 3
            });
        }
    }

    /// 81B540、81B750 与 81AC00。树魔直到读条结束才消耗次数并修改防御。
    pub(super) fn receive_root(&mut self, state: u8, args: &[i32], now: i32) -> Result<bool> {
        if self.hp <= 0 || self.acknowledged || self.tree.is_none() {
            return Ok(false);
        }
        let kind = if self.info.monster_index == 501 { HEAL_ROOT } else { ATTACK_ROOT };
        match (state, args) {
            (ROOT, [v])
                if *v == kind
                    && !self.rooted()
                    && matches!(self.state, State::Waiting | State::Moving)
                    && self.tree.as_ref().unwrap().charges > 0 =>
            {
                let t = self.tree.as_mut().unwrap();
                t.gauge_start = (kind == HEAL_ROOT).then_some(now);
                t.root = kind;
                t.cast_done = kind == ATTACK_ROOT;
                if t.cast_done {
                    t.charges -= 1;
                    self.tree_slots(true);
                }
                self.switch(State::Custom(ROOT_SLOT), now)?;
            }
            (UPROOT, []) if self.rooted() => self.switch(State::Custom(UPROOT_SLOT), now)?,
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// 81B750 初始化派生状态；树魔新动作和死亡都要解除读条与治疗附层。
    pub(super) fn enter_tree(&mut self, previous: State, _now: i32) -> Result<()> {
        let state = self.state;
        let t = self.tree.as_mut().unwrap();
        if previous == State::Custom(ROOT_SLOT) && state != previous {
            t.gauge_start = None;
        }
        t.sound = false;
        t.next = 0;
        t.aim = None;
        t.received = 0;
        t.seeds = 0;
        t.received_gravity = None;
        if t.walking != (state == State::Moving) {
            t.walking = state == State::Moving;
            self.native
                .sound_groups
                .push((16, t.walking.then_some("DENDROID_01_LOOP")));
        }
        if state == State::Down {
            self.native.sounds.push("DENDROID_DIE");
        }
        if t.fire
            && (state == State::Down || state == State::Waiting && self.info.monster_index == 501)
        {
            t.fires += 1;
        }
        if let State::Attack(i) = state
            && matches!(self.data.skills[i].index, 0 | 4)
        {
            self.native.sounds.push("DENDROID_ATK");
        }
        if t.root != FREE
            && (matches!(state, State::Custom(UPROOT_SLOT) | State::Down)
                || t.root == HEAL_ROOT
                    && matches!(previous, State::Waiting | State::Moving)
                    && state != State::Custom(ROOT_SLOT)
                    && !matches!(state, State::Waiting | State::Moving))
        {
            let installed = t.cast_done;
            t.root = FREE;
            t.cast_done = false;
            t.gauge_start = None;
            t.healing = false;
            if installed {
                self.tree_slots(false);
            }
        }
        Ok(())
    }

    /// 81B000 先执行 50B180，81A010 只在未扎根时按横距切换两种抓取。
    pub(super) fn tree_mode(
        &mut self,
        target: Option<[i32; 3]>,
        now: i32,
        mut roll: impl FnMut() -> u32,
    ) -> Result<bool> {
        if !self.native_ai_mode_due(now) {
            return Ok(false);
        }
        self.advance_native_ai_mode_base(target.is_some(), now)?;
        match (self.native_ai_mode.mode, target.is_some()) {
            (0, _) => self.change_native_ai_mode(
                if IsBoss(self.info.monster_type) {
                    15
                } else {
                    13
                },
                now,
            )?,
            (4, false) => self.change_native_ai_mode(13, now)?,
            (13..=15, true) => self.change_native_ai_mode(4, now)?,
            (12, _) if self.root_kind() == ATTACK_ROOT => return self.receive_root(UPROOT, &[], now),
            _ => {}
        }
        let Some(pos) = target else { return Ok(false) };
        if self.rooted() {
            if self.tree_should_release(
                pos[0],
                if self.info.monster_index == 502 {
                    100
                } else {
                    50
                },
                roll,
            ) {
                return self.receive_root(UPROOT, &[], now);
            }
            return Ok(false);
        }
        let far = (self.position()[0] - pos[0]).abs() > 280;
        for (i, s) in self.data.skills.iter().enumerate() {
            if matches!(s.index, 1 | 2) {
                self.attack_timers[i].set_enabled(far);
            }
        }
        if self.native_ai_mode.mode == 12 || !matches!(self.state, State::Waiting | State::Moving) {
            return Ok(false);
        }
        let (kind, chance) = match self.info.monster_index {
            500 => (ATTACK_ROOT, 30),
            501 if self.hp * 2 < self.max_hp() => (HEAL_ROOT, 300),
            502 => (ATTACK_ROOT, 300),
            _ => return Ok(false),
        };
        if roll() % 300 < chance && crate::global::motion::GetDistanceObject(self.position(), pos, false) < 200 {
            return self.receive_root(ROOT, &[kind], now);
        }
        Ok(false)
    }

    /// 818EA2…818F08 的左右分支不对称。朝左时目标在右直接拔根，朝右时目标在左或同 X 才抽取。
    fn tree_should_release(&self, x: i32, threshold: u32, mut draw: impl FnMut() -> u32) -> bool {
        if self.root_kind() != ATTACK_ROOT || self.state != State::Waiting {
            return false;
        }
        if !self.right {
            return self.position()[0] < x;
        }
        self.position()[0] >= x && draw() % 300 < threshold
    }

    /// 819A80、819AD5、81A75E 控制专用状态结束。树魔治疗期间仍保持 19。
    pub(super) fn tree_busy(&mut self, now: i32) -> Result<bool> {
        if self.tree.is_none() || !matches!(self.state, State::Custom(ROOT_SLOT | UPROOT_SLOT)) {
            return Ok(false);
        }
        // 81A75E 由控制端在本轮结束时申请 20。下一轮再归零，保留 05 的拔根通知。
        if self.root_kind() == HEAL_ROOT
            && self.state == State::Custom(ROOT_SLOT)
            && self.tree.as_ref().is_some_and(|t| t.healing)
            && !self.attached.iter().any(|(a, _)| {
                Arc::ptr_eq(&a.clock.clip, &self.data.attack_motion.extra[&8].clip)
                    && GetAnimationFrameIndex(&a.clock) == Some(0)
            })
        {
            self.receive_root(UPROOT, &[], now)?;
            return Ok(true);
        }
        if IsEnd(&self.animation)
            || self.info.monster_index == 501 && self.state == State::Custom(UPROOT_SLOT)
        {
            if self.root_kind() != HEAL_ROOT {
                self.switch(State::Waiting, now)?;
            }
        }
        Ok(true)
    }

    /// 819265 以 +3060 原毫秒传入 +57C，4BAD20 和角色共用 0…50 宽度。
    pub(super) fn tree_gauge(&self) -> Option<i32> {
        let start = self.tree.as_ref()?.gauge_start?;
        let elapsed = self.last.unwrap_or(start).wrapping_sub(start);
        let duration = self.data.dendroid.as_ref()?.cast;
        (elapsed >= 0 && elapsed < duration)
            .then(|| crate::character::casting::gauge_width(elapsed, duration))
    }

    /// 81AD80 先停读条，即使命中为 STUCK 仍执行。19 的完成条件不依赖读条。
    pub(super) fn stop_tree_gauge(&mut self) {
        if let Some(t) = &mut self.tree {
            t.gauge_start = None;
        }
    }

    /// 818AA0、81AB40 只折减非直接攻击，树魔施法完成后免疫不带火属性的攻击。
    pub(super) fn tree_defense(
        &self,
        attack: &AttackInfo,
        indirect: bool,
        response: &mut DefenseResponse,
    ) {
        if response.kind == 3 {
            return;
        }
        if indirect {
            response.kind = 0;
            response.damage_percent = (response.damage_percent as f32 * 0.75) as i32;
        }
        if self
            .tree
            .as_ref()
            .is_some_and(|t| t.root == HEAL_ROOT && t.cast_done)
            && !attack.elemental_properties.contains(&0)
        {
            *response = DefenseResponse {
                kind: 2,
                damage_percent: 0,
            };
        }
    }

    /// 7B42B7 在控制权判定之前更新本地计数。7B42F1 的反馈也由每个受击回调自行触发。
    pub(super) fn gardener_hit(&mut self, seed: u32, controller: bool) {
        if self.info.monster_index == 50000 && self.position()[2] == 0 && self.hp > 0 {
            self.garden.hit(seed, controller);
        }
    }

    /// 819EE0 先读火再读水，水属性按 438B60 取值。81AE40 在本次更新之前另抽地火。
    pub(super) fn jungle_hit(
        &mut self,
        attack: &AttackInfo,
        now: i32,
        direction: MovementDirection,
        target_x: Option<i32>,
        projectile_owner: Option<[i32; 3]>,
        mut draw: impl FnMut() -> u32,
    ) -> Result<()> {
        if self.tree.is_none() || self.hp <= 0 {
            return Ok(());
        }
        let fire = attack.elemental_properties.contains(&0);
        let water = attack.elemental_properties.contains(&1);
        if self.info.monster_index == 502
            && self.condition.is_none_or(|c| c[0] != 2)
            && draw() % 100 >= 95
        {
            self.tree.as_mut().unwrap().fires += 1;
        }
        if HitDirectionContext::back_attack(attack, direction, facing(self.right))
            && target_x.is_some_and(|x| self.tree_should_release(x, 50, &mut draw))
        {
            self.receive_root(UPROOT, &[], now)?;
        }
        let t = self.tree.as_mut().unwrap();
        if self.info.monster_index == 502
            && let Some([x, y, _]) = projectile_owner
            && t.counter
                .trigger(now.wrapping_sub(self.created), 10, 2000, draw())
        {
            // 8194C0 取实际 +2B8 的脚底坐标，不取投射物的命中点。
            self.native.lotus.push(WarningData {
                index: self.data.dendroid.as_ref().unwrap().needle,
                level: 0,
                position: [x as i16, y as i16, 0],
                direction: self.right.into(),
                speed: 100,
            });
        }
        t.fire = fire;
        if !fire && water {
            let data = self.data.clone();
            self.start_healing(
                data.heal.as_ref().unwrap(),
                ((attack.damage * 0.01) as i32).max(1),
                100,
                now,
            )?;
        }
        Ok(())
    }

    /// 81A7B3 跳过树魔起手的长首帧；81AA78 以当时 HP 补至上限的四分之三。
    fn advance_root(&mut self, now: i32, controller: bool) -> Result<()> {
        let data = self.data.clone();
        let position = self.position();
        let height = self.hit_height();
        let t = self.tree.as_mut().unwrap();
        if let Some(start) = t.gauge_start
            && let Some(p) = &data.dendroid
            && now.wrapping_sub(start) >= p.cast
            && let Some(clip) = &p.end_of_casting
        {
            self.objects.effects.push(clip.AddDrawOnlyAniFromParent(
                now,
                position,
                crate::character::casting::completion_offset(height),
                true,
            )?);
            t.gauge_start = None;
        }
        if !t.cast_done && self.animation.frame_elapsed_ms() >= data.dendroid.as_ref().unwrap().cast
        {
            self.animation
                .sample_elapsed(GetFrameStartTime(&self.animation, 1), now)?;
            t.cast_done = true;
            t.gauge_start = None;
            t.charges -= 1;
            t.flowers = controller;
            self.tree_slots(true);
        }
        let t = self.tree.as_mut().unwrap();
        if !IsEnd(&self.animation) {
            return Ok(());
        }
        if !t.healing {
            t.healing = true;
            let motion = &data.attack_motion.extra[&8];
            let duration = motion.clip.frames[0].delay_ms;
            Self::attach_layer(&mut self.attached, motion, 100, [0; 2], now)?;
            let amount = (self.max_hp() as f32 * 0.75 - self.hp as f32) as i32;
            if controller {
                self.start_healing(data.heal.as_ref().unwrap(), amount, duration, now)?;
            }
        }
        Ok(())
    }

    /// 819840 按实际帧触发，普通树精与罗丁共用 4FAA40，罗丁只在第一枚时锁定地面坐标。
    pub(super) fn advance_tree(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        apcs: &[Apc],
        now: i32,
    ) -> Result<()> {
        if self.hp <= 0 || self.acknowledged || self.bite_packet().is_some() {
            return Ok(());
        }
        if self.root_kind() == HEAL_ROOT && self.state == State::Custom(ROOT_SLOT) {
            self.advance_root(now, party.controller)?;
        }
        let Some(frame) = GetAnimationFrameIndex(&self.animation) else {
            return Ok(());
        };
        let t = self.tree.as_mut().unwrap();
        if !t.sound && matches!(self.state, State::Custom(ROOT_SLOT)) && frame >= 3 {
            self.native.sounds.push("DENDROID_DRIVE_01");
            t.sound = true;
        }
        let State::Attack(i) = self.state else {
            return Ok(());
        };
        let slot = self.data.skills[i].index;
        let cue = match slot {
            0 if frame >= 3 => Some("DENDROID_SWISH_01"),
            1 | 2 if frame >= 2 => Some("DENDROID_SWISH_02"),
            3 if frame >= 4 => Some("DENDROID_SPIT"),
            _ => None,
        };
        if !t.sound
            && let Some(tag) = cue
        {
            t.sound = true;
            self.native.sounds.push(tag);
        }
        if !party.controller {
            return Ok(());
        }
        let data = self.data.clone();
        let p = data.dendroid.as_ref().unwrap();
        if slot == 3 && frame >= 6 && t.next == 0 {
            t.next = 1;
            let [x, y, z] = self.position();
            let mut doc = p.seed.parameters().clone();
            let count = 4 + player.runtime.damage.random_value() % 5;
            for _ in 0..count {
                let shot = overgrowth::scatter_seed(&p.seed, &mut doc, || {
                    player.runtime.damage.random_value()
                });
                self.native_moving(
                    player,
                    party,
                    now,
                    &shot,
                    [x + if self.right { 50 } else { -50 }, y + 1, z + 112],
                    self.right,
                    0,
                )?;
            }
        } else if slot == 4 {
            let boss = self.info.monster_index == 502;
            if boss && [2, 4, 6, 8].get(t.next) != Some(&frame)
                || !boss && (frame < 3 || t.next != 0)
            {
                return Ok(());
            }
            let Some((_, [x, y, _])) = self.live_target(player, party, apcs) else {
                if boss {
                    self.switch(State::Waiting, now)?;
                }
                return Ok(());
            };
            let t = self.tree.as_mut().unwrap();
            let [x, y] = *t.aim.get_or_insert([x, y]);
            let (dx, speed) = if boss {
                self.native.sounds.push("BEFORE_THUNDER");
                (
                    (t.next as i32 - 1) * if self.right { 50 } else { -50 },
                    (t.next as i16 + 1) * 100,
                )
            } else {
                (0, 150)
            };
            t.next += 1;
            self.native.lotus.push(WarningData {
                index: p.needle,
                level: 0,
                position: [(x + dx) as i16, y as i16, 0],
                direction: self.right.into(),
                speed,
            });
        }
        Ok(())
    }

    /// 48012 的发送席与对象身份由公共入口检查。速度、原槽与四次落点另由本类核验。
    pub(super) fn accept_tree_warning(&mut self, d: WarningData, now: i32) -> bool {
        let Some(p) = &self.data.dendroid else {
            return false;
        };
        if d.index != p.needle || d.direction > 1 || d.level != 0 || d.position[2] != 0 {
            return false;
        }
        let t = self.tree.as_mut().unwrap();
        if !matches!(self.state,State::Attack(i) if self.data.skills[i].index==4) {
            if self.info.monster_index != 502
                || d.speed != 100
                || t.remote_counter
                    .is_some_and(|v| now.wrapping_sub(v) <= 2000)
            {
                return false;
            }
            t.remote_counter = Some(now);
            return true;
        }
        if self.info.monster_index == 502 {
            if !matches!(d.speed, 100 | 200 | 300 | 400) {
                return false;
            }
            let n = d.speed / 100 - 1;
            let center = [
                i32::from(d.position[0])
                    - i32::from(n - 1) * if d.direction == 1 { 50 } else { -50 },
                i32::from(d.position[1]),
            ];
            if t.received & (1 << n) != 0 || t.aim.is_some_and(|a| a != center) {
                return false;
            }
            t.aim = Some(center);
            t.received |= 1 << n;
            self.native.sounds.push("BEFORE_THUNDER");
        } else {
            if d.speed != 150 || t.received != 0 {
                return false;
            }
            t.received = 1;
        }
        true
    }
}

impl Monster {
    /// 819100 与 81A960 使用同一个通行检查。每个物件至多重试一百次。
    fn scatter_ground(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        map: &CNRDMap,
        now: i32,
        flowers: bool,
    ) -> Result<()> {
        let [x, y, _] = self.position();
        let mut foot = self.footprint();
        let count = 3 + player.runtime.damage.random_value() % 3;
        for _ in 0..count {
            for _ in 0..100 {
                let a = x + (player.runtime.damage.random_value() % 200) as i32 - 100;
                let b = y + (player.runtime.damage.random_value() % 70) as i32 - 35;
                foot.position = [a, b, 0];
                if !map.can_place_instance(&foot, self.data.floating_height, &[], &self.passage) {
                    continue;
                }
                let index = if flowers { 1007 } else { 30052 }
                    - (player.runtime.damage.random_value() & 1) as u16;
                self.native_stationary(
                    player,
                    party,
                    now,
                    self.identity(),
                    self.data.attack_motion.stationary[&index].clone(),
                    foot.position,
                    ObjectDirection::Neutral,
                    if flowers { 1 } else { 5 },
                    false,
                )?;
                break;
            }
        }
        Ok(())
    }

    /// +274 可以发生在动作推进以外。将记录的事件交给同一控制席的 15 和怪物命令图形。
    pub(super) fn flush_jungle(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        map: &CNRDMap,
        now: i32,
        feedback: &crate::object_feedback::CommandFeedback,
    ) -> Result<()> {
        let pos = self.position();
        let owner = self.identity();
        let height = self.hit_height();
        for _ in 0..std::mem::take(&mut self.garden.pending) {
            feedback.play(
                false,
                &mut self.objects,
                owner,
                pos,
                height,
                self.data.floating_height,
                [0; 2],
                now,
            )?;
            self.native.sounds.push("GDRAL_01");
        }
        let plants = std::mem::take(&mut self.garden.plants);
        if !party.controller {
            // 非控制席只消费表现，控制权变更后不能补发上一席的派生对象。
            if let Some(t) = &mut self.tree {
                t.fires = 0;
                t.flowers = false;
                t.splash = None;
            }
            return Ok(());
        }
        for _ in 0..plants.min(3 - self.garden.created) {
            self.native_stationary(
                player,
                party,
                now,
                owner,
                self.data.attack_motion.stationary[&261].clone(),
                pos,
                ObjectDirection::Neutral,
                0,
                false,
            )?;
            self.garden.created += 1;
        }
        let Some(t) = self.tree.as_mut() else {
            return Ok(());
        };
        let fires = std::mem::take(&mut t.fires);
        let flowers = std::mem::take(&mut t.flowers);
        let splash = t.splash.take();
        for _ in 0..fires {
            self.scatter_ground(player, party, map, now, false)?;
        }
        if flowers {
            self.scatter_ground(player, party, map, now, true)?;
        }
        if let Some((p, right)) = splash {
            self.native_stationary(
                player,
                party,
                now,
                owner,
                self.data.attack_motion.stationary[&30032].clone(),
                p,
                right.into(),
                0,
                false,
            )?;
        }
        Ok(())
    }
}
impl Battle {
    /// 4FA8F0 的完整粒子运动块按原模板验收，接收席不消耗本机随机数。
    pub fn receive_tree_seed(
        &mut self,
        sender: u16,
        p: &PassiveObjectPacket<ParticleMovement>,
        now: i32,
    ) -> Result<Option<bool>> {
        if !matches!(p.index, 30030 | 30031) {
            return Ok(None);
        }
        let Some(seat) = self.roster.members.iter().position(|s| *s == Some(sender)) else {
            return Ok(Some(false));
        };
        if sender == self.local_actor()
            || p.identity[0] != dnf_protocol::peer::passive_network(seat as u8)
            || p.identity[1] == u16::MAX
            || self.has_object(p.identity)
            || self.summons.retired.contains(&p.identity)
            || !p.data.is_empty()
            || p.secondary != [u16::MAX, 0]
            || p.parameter != 0
        {
            return Ok(Some(false));
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            m.identity() == p.owner
                && m.master() == Some(sender)
                && !m.acknowledged
                && matches!(m.state,State::Attack(i) if m.data.skills[i].index==3)
                && m.tree.is_some()
        }) else {
            return Ok(Some(false));
        };
        let seed = &m.data.dendroid.as_ref().unwrap().seed;
        let t = m.tree.as_mut().unwrap();
        let mut doc = seed.parameters().clone();
        let gravity = i32::from(p.motion.gravity);
        if seed.definition.index != u32::from(p.index)
            || t.seeds >= 8
            || !(-26..=23).contains(&(gravity - t.received_gravity.unwrap_or(doc.gravity)))
            || p.motion.rotation.iter().any(|v| !(-46..=43).contains(v))
        {
            return Ok(Some(false));
        }
        doc.gravity = gravity;
        doc.rotation = p.motion.rotation.map(i32::from);
        let shot = seed.with_parameters(doc);
        if shot.movement(p.motion.position, p.motion.right, shot.initial_yaw()?)? != p.motion {
            return Ok(Some(false));
        }
        let remote = std::mem::replace(&mut m.objects.remote, true);
        let result = shot
            .fire_at_level(
                &mut m.objects,
                now,
                p.motion.position,
                p.motion.right,
                shot.lifetime().unwrap_or(-1),
                [
                    i32::from(p.motion.rotation[0]),
                    i32::from(p.motion.rotation[1]),
                ],
                0,
            )
            .map(|o| o.id);
        m.objects.remote = remote;
        let id = result?;
        if p.index == 30031 {
            t.bursts = t.bursts.saturating_add(1);
        }
        t.seeds += 1;
        t.received_gravity = Some(gravity);
        let attack = m.attack_values();
        let o = m
            .objects
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing seed")?;
        o.receive_projectile(p.identity);
        o.inherit_monster(&attack);
        o.set_monster_creator(p.owner);
        Ok(Some(true))
    }

    /// 15h 仅从实际来源的预加载表取 OBJ。种子注销后可晚到 30033，仍需验证来源。
    pub fn receive_jungle_object(
        &mut self,
        sender: u16,
        p: &StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<Option<bool>> {
        if !matches!(p.index, 261 | 1006 | 1007 | 30032 | 30033 | 30051 | 30052) {
            return Ok(None);
        }
        let Some(owner) = p.owner else {
            return Ok(None);
        };
        if !self.accepts_stationary(sender, p) {
            return Ok(Some(false));
        }
        let Some(m) = self
            .monsters
            .iter_mut()
            .find(|m| m.identity() == owner && m.master() == Some(sender))
        else {
            return Ok(None);
        };
        let Some(def) = m.data.attack_motion.stationary.get(&p.index).cloned() else {
            return Ok(None);
        };
        let [x, y, z] = p.position.map(i32::from);
        let [a, b, _] = m.position();
        let valid = match p.index {
            261 => {
                p.parameter == 0
                    && z == 0
                    && p.direction == ObjectDirection::Neutral
                    && m.garden.created < 3
            }
            30032 => p.parameter == 0 && z == 0 && p.direction.horizontal(),
            30033 => {
                p.parameter == 0
                    && z >= 0
                    && p.direction == ObjectDirection::Neutral
                    && m.tree.as_ref().is_some_and(|t| t.bursts > 0)
            }
            _ => {
                p.parameter == if p.index < 30000 { 1 } else { 5 }
                    && z == 0
                    && p.direction == ObjectDirection::Neutral
                    && (-100..100).contains(&(x - a))
                    && (-35..35).contains(&(y - b))
            }
        };
        if !valid {
            return Ok(Some(false));
        }
        m.install_stationary(p, def, now)?;
        if p.index == 261 {
            m.garden.created += 1;
        }
        if p.index == 30033 {
            m.tree.as_mut().unwrap().bursts -= 1;
        }
        Ok(Some(true))
    }
}
