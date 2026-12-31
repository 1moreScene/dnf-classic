//! 830510 的旋转、墨汁和同族强化。复用 82DF70 的出生、状态附加与场景发射器。
use dnf_pvf::equipment::change_status as stat;
use crate::global::motion::{GetVelocity, SetVelocity};
use crate::global::object::IsMyControlObject;
use crate::global::status::{IsSetActiveStatus, sendSetActiveStatusPacket};
use super::*;
use crate::character::active_status::{ActiveStatusSource, ActiveStatuses};

pub(in crate::dungeon::battle) struct KingData {
    values: [i32; 11],
    ink: Arc<crate::particle_scene::GraphicSource>,
}

impl KingData {
    /// 82F99B、82FC3A、8307BC 分别从同一段 [int data] 取参数。
    pub(in crate::dungeon::battle) fn load(pvf: &Archive, mob: &Doc) -> Result<Box<Self>> {
        Ok(Box::new(Self {
            values: mob.field("[int data]")?.numbers()?,
            ink: crate::global::particle::CreateParticleCreater(
                pvf,
                "monster/starfish/particle/tentacle.ptl",
            )?,
        }))
    }
}

pub(super) struct King {
    stage: usize,
    channel: bool,
    counter: bool,
    next_ink: i32,
    emitter: Option<crate::particle::Emitter>,
    origin: [i32; 3],
    rolling: bool,
    turn: i32,
    remaining: i32,
    knockback: Option<u32>,
    spawns: usize,
    death: bool,
}

impl King {
    /// 82D2E0 在出生时选定首档，8304A0 给受击状态自己的八次额度。
    pub(super) fn new(now: i32) -> Self {
        Self {
            stage: 2,
            channel: false,
            counter: false,
            next_ink: now,
            emitter: None,
            origin: [0; 3],
            rolling: false,
            turn: now,
            remaining: 8,
            knockback: None,
            spawns: 0,
            death: false,
        }
    }
}

impl Monster {
    /// 830E30 先撤旧状态。在攻击被打断时也会结束发射器或执行同族强化。
    pub(super) fn enter_king(&mut self, previous: State, now: i32) -> Result<()> {
        let origin = self.position();
        let king = self.starfish.king.as_mut().unwrap();
        if matches!(previous,State::Attack(i) if self.data.skills[i].index==8) {
            king.channel = true;
        }
        king.emitter = None;
        if king.rolling {
            self.native.sound_groups.push((0x10, None));
            king.rolling = false;
        }
        match self.state {
            State::Attack(i) => match self.data.skills[i].index {
                5 => self.native_layer(4, 100, [0; 2], now)?,
                7 => {
                    king.counter = false;
                    // 831064 只在创建时用 +28 设置发射原点。
                    king.origin = origin;
                }
                8 => king.stage += 1,
                _ => {}
            },
            State::Knockback(_) if king.remaining > 0 => {
                king.knockback = match self.condition {
                    Some([2, _]) => Some(1),
                    Some([0, _]) => Some(5),
                    _ => None,
                };
            }
            State::Down if !matches!(self.info.monster_type, 3 | 8) => king.death = true,
            _ => {}
        }
        Ok(())
    }

    /// 8310BB 无控制权时仍走 831103。观察席收到状态零后不能把本地抽中的标志带到下次接管。
    pub(in crate::dungeon::battle) fn observe_king_idle(&mut self) {
        if let Some(king) = self.starfish.king.as_mut() {
            king.counter = false;
        }
    }

    /// 8310A9 在回到待机时先处理反击。8307A8 是有符号整数除法，不能先乘一百。
    pub(in crate::dungeon::battle) fn king_next_attack(&mut self, now: i32) -> Result<bool> {
        let Some(king) = self.starfish.king.as_ref() else {
            return Ok(false);
        };
        if !matches!(self.state, State::Waiting | State::Moving) || self.hp <= 0 {
            return Ok(false);
        }
        let slot = if king.counter {
            7
        } else if (2..=4).contains(&king.stage)
            && self.hp / self.max_hp() * 100
                < self.data.attack_motion.king.as_ref().unwrap().values[king.stage]
        {
            8
        } else {
            return Ok(false);
        };
        let i = self
            .data
            .attack_slot(slot)
            .context("missing StarFishKing attack")?;
        self.switch(State::Attack(i), now)?;
        Ok(true)
    }

    /// 82E4C0 仅非 STUCK 可置墨汁标志，82E37D 的物理召唤独立于该标志。
    pub(in crate::dungeon::battle) fn king_contact(
        &mut self,
        stuck: bool,
        controller: bool,
        attack_type: i32,
        mut draw: impl FnMut() -> u32,
    ) {
        let Some(king) = self.starfish.king.as_mut() else {
            return;
        };
        if !stuck && draw() % 100 < 7 {
            king.counter = true;
        }
        if controller && attack_type == 0 && draw() % 100 < 15 {
            king.spawns += 1;
        }
    }

    /// 82F230 的召唤在攻击者控制席抽一次，与被咬者的异常判定相互独立。
    pub(in crate::dungeon::battle) fn king_first_bite(&mut self, mut draw: impl FnMut() -> u32) {
        if let Some(king) = self.starfish.king.as_mut()
            && draw() % 100 < 20
        {
            king.spawns += 1;
        }
    }

    /// 82F2DB 仅首轮撕咬送出混乱，状态表参数按十五级，判定等级再加施放者等级。
    pub(in crate::dungeon::battle) fn king_bite_status(
        &self,
        player: &mut PlayerCharacter,
    ) -> Result<()> {
        if self.starfish.king.is_some() && self.attack_motion.bite_hits == 1 {
            let source = self.status_source();
            let r = &mut player.runtime;
            let mut slot = ActiveStatus::Confuse.parameters(
                &r.resources.statuses.table,
                15,
                r.queue.object_flags,
            );
            slot.probability = 30.;
            slot.level = source.level + 15;
            IsSetActiveStatus(r, &slot, source)?;
        }
        Ok(())
    }

    /// 82E3C0、82F298、830EFB、830F7D 均通过同一个召唤入口。
    pub(in crate::dungeon::battle) fn take_king_spawns(
        &mut self,
        map: &CNRDMap,
        basis: i32,
        player: &mut PlayerCharacter,
        controller: bool,
        out: &mut Vec<SummonPacket>,
    ) -> Result<()> {
        let king = self.starfish.king.as_mut().unwrap();
        let knockback = king.knockback.take();
        let death = std::mem::take(&mut king.death);
        let mut count = std::mem::take(&mut king.spawns);
        if !controller || self.acknowledged {
            return Ok(());
        }
        let mut draw = |n| (player.runtime.damage.random_value() % n) as i32;
        if let Some(chance) = knockback
            && draw(100) < chance as i32
            && king.remaining > 0
        {
            king.remaining -= 1;
            count += 1;
        }
        for _ in 0..count {
            draw(1);
            out.push(self.launch_starfish(map, basis, None, &mut draw)?);
        }
        if death {
            for _ in 0..draw(2) + 2 {
                out.push(self.launch_starfish(map, basis, None, &mut draw)?);
            }
        }
        Ok(())
    }

    /// 82DF70 只允许三种普通子代，不走 252 的复制 HP 分支。
    pub(in crate::dungeon::battle) fn permits_king_spawn(
        &self,
        p: &SummonPacket,
        basis: i32,
    ) -> bool {
        let [m] = p.monsters.as_slice() else {
            return false;
        };
        !self.acknowledged
            && (self.hp > 0 || !matches!(self.info.monster_type, 3 | 8))
            && matches!(m.index, 250 | 252 | 253)
            && self.valid_starfish_child(p, m, basis)
    }

    /// 82D010 的短冲与 8305E0 的持续滚动都以平面物理轴发出 04。
    pub(in crate::dungeon::battle) fn land_rolling(&self) -> bool {
        self.starfish.king.is_some() && self.starfish_slot(5)
            || self.starfish.devourer.is_some() && self.starfish_slot(3)
    }

    /// 82E180 独立抽取两个方向，纵向速度按原单精度常量截断。
    fn turn_roll(&mut self, random: &mut crate::random::SeededRandom) -> Result<()> {
        let speed = self.movement_rate();
        let mut physical = self.attack_physics();
        for (axis, v) in [speed, (f64::from(speed) * f64::from(0.35_f32)) as i32]
            .into_iter()
            .enumerate()
        {
            let velocity = if random.next_value() % 2 == 0 { v } else { -v };
            SetVelocity(&mut physical, axis, velocity as f32)?;
        }
        // 82E299、82E2A6 同时写水平移动方向和主体朝向。
        self.right = GetVelocity(&physical, 0) > 0.;
        self.attack_motion.axes = Some(physical.axes);
        Ok(())
    }

    /// 830641 先蓄力两秒再重启计时器。碰墙和定时转向都走 82E180，只有 83074C 清命中记录。
    pub(in crate::dungeon::battle) fn advance_land_roll(
        &mut self,
        map: &CNRDMap,
        now: i32,
        dt: i32,
        entered: &mut Vec<usize>,
        controller: bool,
        random: &mut crate::random::SeededRandom,
    ) -> Result<bool> {
        let elapsed = now.wrapping_sub(self.attack_motion.started);
        let short = self.starfish_slot(3);
        if !short && self.attack_motion.extra != Some(5) {
            if elapsed >= 2000 {
                self.set_extra(5, now, entered)?;
                self.attack_motion.started = now;
                let king = self.starfish.king.as_mut().unwrap();
                king.rolling = true;
                king.turn = now;
                self.native
                    .sound_groups
                    .push((0x10, Some("MOVING_ATTACK_LOOP")));
                if controller {
                    self.turn_roll(random)?;
                }
            }
            return Ok(false);
        }
        if controller {
            let previous = self.attack_motion.axes;
            self.fly(map, dt.min(elapsed))?;
            if (short && elapsed > 1000) || (!short && elapsed >= 10000) {
                self.switch(State::Waiting, now)?;
                return Ok(true);
            }
            if !short
                && let (Some(a), Some(b)) = (previous, self.attack_motion.axes)
                && (0..2).any(|i| a[i].velocity != 0. && b[i].velocity == 0.)
            {
                self.turn_roll(random)?;
            }
        }
        if let Some(king) = &mut self.starfish.king
            && now.wrapping_sub(king.turn) >= 1428
        {
            king.turn = now;
            if controller {
                self.turn_roll(random)?;
            }
            self.consumed = false;
            self.champion_contacts.clear();
            self.grass_history.reset_for_attack();
        }
        Ok(false)
    }
}

/// 82F919 循环四次，所有槽已占用时仍使用本轮最后检查的槽。
fn ink_status(states: &ActiveStatuses, start: usize) -> ActiveStatus {
    let choices = [
        ActiveStatus::Blind,
        ActiveStatus::Bleeding,
        ActiveStatus::Poison,
        ActiveStatus::Confuse,
    ];
    for n in 0..3 {
        let kind = choices[(start + n) % 4];
        if !states.has(kind) {
            return kind;
        }
    }
    choices[(start + 3) % 4]
}

/// 角色与 APC 共用 +428 和 0E 请求，各受体只在自身控制席结算一次。
fn ink_character(p: &mut PlayerCharacter, source: ActiveStatusSource, v: &[i32; 11]) -> Result<()> {
    let r = &mut p.runtime;
    if IsMyControlObject(r) && !r.hp.dead {
        let kind = ink_status(&r.resources.statuses, r.damage.random_value() as usize);
        let mut slot = kind.parameters(&r.resources.statuses.table, v[8], MONSTER);
        slot.duration = v[10];
        sendSetActiveStatusPacket(r, &slot, source)?;
    }
    Ok(())
}

impl Battle {
    /// 82FB40 在退出第八槽时给所有非王同族一次双属性附加。82F810 的施加时钟跨多次墨汁保留。
    pub(super) fn resolve_king(
        &mut self,
        i: usize,
        player: &mut PlayerCharacter,
        now: i32,
        controller: bool,
    ) -> Result<()> {
        let local = self.local_actor();
        let m = &mut self.monsters[i];
        let ink = m.starfish_slot(7);
        let king = m.starfish.king.as_mut().unwrap();
        if !ink && !king.channel {
            return Ok(());
        }
        let data = Arc::clone(&m.data);
        let data = data.attack_motion.king.as_ref().unwrap();
        let v = &data.values;
        let channel = std::mem::take(&mut king.channel);
        if channel {
            for target in &mut self.monsters {
                if target.starfish_actor()
                    && target.starfish.king.is_none()
                    && target.active()
                    && !target.acknowledged
                {
                    let changes = [stat::ATTACK_SPEED, stat::MOVE_SPEED].map(|kind| crate::global::status::CreateChangeStatus(
                        kind,
                        true,
                        v[6] as f32,
                    ));
                    target.attach_stat_group(changes.into(), v[5], now, true, Some((10, 1)));
                }
            }
        }
        if !ink {
            return Ok(());
        }
        let m = &mut self.monsters[i];
        let position = m.position();
        let source = m.status_source();
        let king = m.starfish.king.as_mut().unwrap();
        let scene = &mut player.particles;
        let clock = king
            .emitter
            .get_or_insert_with(|| scene.emitter(m.attack_motion.started));
        scene.emit_following(&data.ink, clock, king.origin, now, None)?;
        // 82F82E 先检查王，82F9EB 将 +428 第四参置零，4BFA08 还要检查受体。
        if !controller || now.wrapping_sub(king.next_ink) <= 0 {
            return Ok(());
        }
        king.next_ink = now.wrapping_add(v[9]);
        let reaches = |team, p: [i32; 3]| {
            team != 100 && p[2] <= position[2] && crate::global::motion::GetDistanceObject(position, p, false) <= 200
        };
        if reaches(
            player.runtime.combat_team() as u16,
            player.runtime.position(),
        ) {
            ink_character(player, source, v)?;
        }
        for a in &mut self.apcs {
            if !a.acknowledged && !a.unsummoning() && reaches(a.team, a.player.runtime.position()) {
                ink_character(&mut a.player, source, v)?;
            }
        }
        for m in &mut self.monsters {
            if m.active()
                && !m.acknowledged
                && m.hp > 0
                && m.master() == Some(local)
                && reaches(m.team(), m.position())
            {
                let id = m.identity();
                let states = m.monster_statuses(&player.runtime.resources.statuses);
                let kind = ink_status(states, player.runtime.damage.random_value() as usize);
                let mut slot = kind.parameters(&states.table, v[8], MONSTER);
                slot.duration = v[10];
                states.request_monster_status(id, kind, &slot, source, now)?;
            }
        }
        Ok(())
    }
}
