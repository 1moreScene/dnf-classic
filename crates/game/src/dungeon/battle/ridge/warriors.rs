//! 班图族共用的追摔、同伴死亡通知及无色技能反应。
use super::*;

// 861772 保存位置历史容量。
const ELITE_POSITIONS: usize = 5;

#[derive(Default)]
pub(in crate::dungeon::battle) struct Warrior {
    slam_at: i32,
    pub(super) counter_locked: bool,
    traces: trace::History,
    cube: bool,
    mourned: bool,
    direction: Option<[MovementDirection; 2]>,
}

impl Warrior {
    /// 8658B1 的计时起点为实例时钟零。
    pub(in crate::dungeon::battle) fn new(now: i32) -> Self {
        Self {
            slam_at: now,
            traces: trace::History::new(now),
            ..Default::default()
        }
    }
}

impl Monster {
    /// 861310 先由 5052D0 绘制普通外观，槽三才按历史位置重画当前动作。
    pub fn elite_traces(&self) -> Vec<([i32; 3], u8)> {
        if !matches!(self.state,State::Attack(i) if self.data.skills[i].index==3)
            || self.elite_counter().is_none()
        {
            return vec![];
        }
        // 861381 以伪装开始时间为准，用 255 到零的同一秒淡出，不取己方保底透明度。
        let fade = self.act_effects.hidden.map_or(1., |(at, _)| {
            f32::from(crate::character::equipment_effects::buff::camouflage_alpha(
                at,
                self.last.unwrap_or(at),
                false,
            )) / 255.
        });
        self.warrior
            .as_ref()
            .unwrap()
            .traces
            .layers(ELITE_POSITIONS, fade)
    }

    /// 862E75 和 86224E 分别写入拉比纳、艾穆利的 +3070 和 +3074。其余战士保持 8658B7 的零概率。
    pub(in crate::dungeon::battle) fn warrior_jump(&self) -> Option<(i32, f32)> {
        self.data.attack_motion.bantu.as_ref()?.jump
    }

    /// 86713E 先由 501C80 更新两轴，抽中且 +E8 与 +EC 不同时为四时，才按原方向进入准备。
    pub(in crate::dungeon::battle) fn try_warrior_jump(
        &mut self,
        map: &CNRDMap,
        walk: Walk,
        now: i32,
        draw: impl FnOnce() -> u32,
    ) -> Result<bool> {
        let Some((chance, _)) = self.warrior_jump() else {
            return Ok(false);
        };
        if !matches!(self.state, State::Waiting | State::Moving)
            || self.hp <= 0
            || self.data.jump_motion.is_none()
        {
            return Ok(false);
        }
        self.walk_velocity(map, walk, 0)?;
        if (draw() % 100) as i32 >= chance {
            return Ok(false);
        }
        let axes =
            crate::character::ground_motion::ground_velocity_directions(self.walking_velocity);
        if axes == [MovementDirection::Stopped; 2] {
            return Ok(false);
        }
        self.warrior.as_mut().unwrap().direction = Some(axes);
        self.switch(
            State::Jump(crate::character::state::JumpPhase::Preparing),
            now,
        )?;
        Ok(true)
    }

    /// 8677FC 继续使用起跳前的两个方向，观察席通过 04 接收速度。
    pub(in crate::dungeon::battle) fn warrior_jump_axes(&self) -> Option<[MovementDirection; 2]> {
        self.warrior.as_ref()?.direction
    }

    /// 86762F → 863820 对 3 号攻击只查询 +6BC 的对象资格和范围，不对概率再抽签。
    pub(in crate::dungeon::battle) fn warrior_landing(
        &mut self,
        player: &PlayerCharacter,
        party: &PartyFrame<'_>,
        apcs: &[Apc],
        now: i32,
    ) -> Result<()> {
        if self.avalanche.is_none() {
            return Ok(());
        }
        let Some((id, [tx, ty, _])) = self.live_target(player, party, apcs) else {
            return Ok(());
        };
        let Some(kind) = self.data.attack_kinds.get(3) else {
            return Ok(());
        };
        let size = std::iter::once(player)
            .chain(party.others.iter().copied())
            .chain(apcs.iter().map(|a| &a.player))
            .find(|p| p.runtime.network_identity == Some(id))
            .map(|p| p.runtime.footprint)
            .or_else(|| {
                party
                    .before
                    .iter()
                    .chain(party.after)
                    .find(|m| m.identity() == id)
                    .map(|m| m.data.width)
            });
        let [x, y, _] = self.position();
        if size.is_some_and(|size| {
            vehicle::attack_area(
                kind.ranges,
                [tx - x, ty - y],
                size,
                self.right,
                self.data.keep_distance.unwrap_or(0),
            )
        }) {
            self.start_native_slot(3, now)?;
        }
        Ok(())
    }

    /// 4EA05B、4EA071 → 862AA0。无论二次转职标志，只在第一次加攻击五的首项概率。
    pub(in crate::dungeon::battle) fn emre_cube(&mut self) {
        let Some(bonus) = self.data.attack_motion.bantu.as_ref().and_then(|b| b.cube) else {
            return;
        };
        let Some(s) = &mut self.warrior else { return };
        if !std::mem::replace(&mut s.cube, true) {
            self.add_attack_chance(5, bonus as f32);
            self.request_speech(24, Some(7), false);
        }
    }

    /// 862C09 和 864F4B 设置的是另一只怪物的标志，在对方 +194 才取场合 24。
    fn mourn_companion(&mut self, party: &PartyFrame<'_>) {
        let (other, index) = match self.info.monster_index {
            50088 => (50089, 5),
            50089 => (50088, 6),
            _ => return,
        };
        if !self.warrior.as_ref().unwrap().mourned
            && party
                .before
                .iter()
                .chain(party.after)
                .any(|m| m.info.monster_index == other && m.state == State::Down)
        {
            self.warrior.as_mut().unwrap().mourned = true;
            self.request_speech(24, Some(index), false);
        }
    }

    /// 866080 对受体状态、末帧及两个距离逐一比较。计时达到间隔时即允许抽取。
    pub(in crate::dungeon::battle) fn can_slam(
        &self,
        player: &PlayerCharacter,
        party: &PartyFrame<'_>,
        apcs: &[Apc],
        now: i32,
    ) -> bool {
        let Some(s) = &self.warrior else { return false };
        let d = self.data.attack_motion.bantu.as_ref().unwrap();
        now.wrapping_sub(s.slam_at) >= d.slam_time
            && self.downed_target(player, party, apcs, d.slam_distance)
    }

    /// 867A08 在状态零检查追摔。抽取失败时登记时间，成功则由 8674AF 的砸地时刻登记。
    pub(in crate::dungeon::battle) fn advance_warrior(
        &mut self,
        player: &mut PlayerCharacter,
        party: &PartyFrame<'_>,
        apcs: &[Apc],
        now: i32,
    ) -> Result<()> {
        if self.hp <= 0 || self.acknowledged {
            return Ok(());
        }
        self.mourn_companion(party);
        // 861BE2 即使未进入攻击也采样；861768 和 861772 初始化为 100 毫秒、五个坐标。
        if self.elite_counter().is_some() {
            let pos = self.position();
            self.warrior
                .as_mut()
                .unwrap()
                .traces
                .sample(now, pos, 100, ELITE_POSITIONS);
        }
        if party.controller
            && matches!(self.state, State::Waiting | State::Moving)
            && self.can_slam(player, party, apcs, now)
        {
            let d = self.data.attack_motion.bantu.as_ref().unwrap();
            if ((player.runtime.damage.random_value() % 100) as i32) < d.slam_chance {
                self.start_native_slot(2, now)?;
            } else {
                self.slam_time(now);
            }
        }
        Ok(())
    }

    /// 8674AF 原时钟和 867A9B 失败分支共用 +306C。
    pub(in crate::dungeon::battle) fn slam_time(&mut self, now: i32) {
        self.warrior.as_mut().unwrap().slam_at = now;
    }

    /// 862B51、864EA1 各自在进入指定动作时作一次百分数抽取。
    pub(super) fn enter_warrior(&mut self, previous: State) {
        // 8612B4 的分派表仅在进入 0、3、4 时清 +308C。由反击直接续扼喉不能再抽。
        if matches!(
            self.state,
            State::Waiting | State::Moving | State::Knockback(_) | State::Damage
        ) {
            self.warrior.as_mut().unwrap().counter_locked = false;
        }
        if matches!(self.state,State::Attack(i) if self.data.skills[i].index==0) {
            self.native.sounds.push("R_PUNCH12");
            if self.info.monster_index == 50088 {
                self.request_speech_with_chance(24, Some(4), Some(30));
            }
        } else if self.info.monster_index == 50089
            && matches!(self.state, State::Jump(_))
            && self.state != previous
        {
            self.request_speech_with_chance(24, Some(5), Some(5));
        }
    }
}
