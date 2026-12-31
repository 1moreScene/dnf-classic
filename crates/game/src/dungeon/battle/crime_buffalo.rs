//! CNCrimeBuffaloNormal、CNCrimeBuffaloGeneral 通过场景登记表和原状态 17…19 协作。
use crate::global::animation::IsEnd;
use super::*;

/// 7DFCDF 按同类的两个模板编号筛选队员。
pub(super) fn normal(id: u16) -> bool {
    matches!(id, 1088 | 55015)
}
/// 7DF660 在登记的怪物中查找队长。
pub(super) fn general(id: u16) -> bool {
    matches!(id, 1087 | 55016)
}

/// 无击杀者的队员必须属于曾经有队长、现已失去全部队长的房间。
pub fn captain_defeated<'a>(
    target: &MapMonster,
    room: &[MapMonster],
    mut live: impl Iterator<Item = &'a MapMonster>,
) -> bool {
    !target.is_apc()
        && normal(target.monster_index)
        && room.iter().any(|m| !m.is_apc() && general(m.monster_index))
        && !live.any(|m| !m.is_apc() && general(m.monster_index))
}

pub(super) struct Instance {
    captain: bool,
    lethal: bool,
    rescue: i32,
    pending_rescue: bool,
    pub(super) fallen_state: Option<dnf_protocol::peer::SetStatePacket>,
    pending_escape_speech: bool,
    escape: Option<i32>,
}
impl Instance {
    /// 7DF290 初次救援与后续救援共用三秒间隔。
    pub(super) fn new(id: u16, now: i32) -> Option<Box<Self>> {
        (normal(id) || general(id)).then(|| {
            Box::new(Self {
                captain: false,
                lethal: false,
                rescue: now,
                pending_rescue: false,
                fallen_state: None,
                pending_escape_speech: false,
                escape: None,
            })
        })
    }
}

/// 首次受击可以早于首轮 AI 更新。
pub(super) fn register(monsters: &mut [Monster]) {
    if monsters
        .iter()
        .any(|m| general(m.info.monster_index) && m.hp > 0)
    {
        for m in monsters.iter_mut().filter(|m| normal(m.info.monster_index)) {
            m.buffalo.as_mut().unwrap().captain = true;
        }
    }
}

impl Battle {
    /// 7E0031、7E0380 由各自控制者请求状态，队长的攻击槽二使假死队员进入状态十八。
    pub(super) fn advance_buffalo(&mut self, now: i32) -> Result<()> {
        if !self.monsters.iter().any(|m| m.buffalo.is_some()) {
            return Ok(());
        }
        let captain = self
            .monsters
            .iter()
            .any(|m| general(m.info.monster_index) && m.hp > 0 && m.active());
        let local = Some(self.roster.local);
        let mut fallen = false;
        for m in self
            .monsters
            .iter_mut()
            .filter(|m| m.data.escape_time.is_some() && m.hp > 0 && m.active())
        {
            let controlled = m.master() == local;
            let lost = std::mem::replace(&mut m.buffalo.as_mut().unwrap().captain, captain);
            if !captain {
                if controlled {
                    if m.state == State::Custom(0)
                        || m.buffalo.as_ref().unwrap().escape.is_some_and(|start| {
                            now.wrapping_sub(start) >= m.data.escape_time.unwrap()
                        })
                    {
                        m.assign_act_hp(0, now)?;
                    } else if lost {
                        m.switch(State::Custom(2), now)?;
                    }
                }
                continue;
            }
            if controlled
                && m.state != State::Custom(0)
                && (m.buffalo.as_ref().unwrap().lethal || m.hp <= m.max_hp() / 10)
            {
                m.switch(State::Custom(0), now)?;
            }
            fallen |= m.state == State::Custom(0);
        }
        let mut rescue = false;
        for m in self
            .monsters
            .iter_mut()
            .filter(|m| general(m.info.monster_index) && m.hp > 0 && m.active())
        {
            if fallen
                && m.master() == local
                && now.wrapping_sub(m.buffalo.as_ref().unwrap().rescue) >= 3000
            {
                let slot = m
                    .data
                    .attack_slot(2)
                    .context("missing CrimeBuffalo rescue")?;
                m.switch(State::Attack(slot), now)?;
            }
            // 05 可能在两帧之间到达，领取一次入场事件，不能要求两端的本地毫秒值相等。
            rescue |= std::mem::take(&mut m.buffalo.as_mut().unwrap().pending_rescue);
        }
        if rescue && fallen {
            for m in self.monsters.iter_mut().filter(|m| {
                m.data.escape_time.is_some()
                    && m.hp > 0
                    && m.state == State::Custom(0)
                    && m.master() == local
            }) {
                // 同一轮刚进入 17 又获救时，接收端必须先取得假死前态。
                if m.state_changed {
                    m.buffalo.as_mut().unwrap().fallen_state = Some(m.state_packet());
                }
                m.switch(State::Custom(1), now)?;
            }
        }
        Ok(())
    }
}

impl Monster {
    /// 634994 的类型二与复活保护共用受击入口，假死动作不再接收抓取。
    pub(super) fn damage_protected(&self) -> bool {
        self.state==State::Spirit(22) || self.cold_protected() || self.dragon_hidden() || self.lord_copy() || self.resurrection_protected
            || self.vilmark_protected()
            || self.victim_protected
            || self.nen_guard
            || (self.data.escape_time.is_some() && self.state == State::Custom(0))
    }
    /// 7DF861 记录 +3140，受击后到下次行动前即使生命恢复也须假死。
    pub(super) fn intercept_buffalo_death(&mut self) -> bool {
        let Some(b) = self.buffalo.as_mut().filter(|b| b.captain) else {
            return false;
        };
        b.lethal = true;
        true
    }

    /// 本机及 05 回放共用换动作入口。7DF541 只解除原前十八个异常槽。
    pub(super) fn enter_buffalo(&mut self, previous: State, now: i32) -> Result<()> {
        if general(self.info.monster_index) {
            if matches!(self.state,State::Attack(i) if self.data.skills[i].index==2) {
                let b = self.buffalo.as_mut().unwrap();
                b.rescue = now;
                b.pending_rescue = true;
            }
            return Ok(());
        }
        match self.state {
            State::Custom(0) => {
                self.buffalo.as_mut().unwrap().lethal = false;
                self.walking_velocity = [0.; 2];
                self.act_vertical = None;
                self.position[2] = 0.;
                if let Some(states) = &mut self.statuses {
                    for kind in crate::character::active_status::ActiveStatus::ALL
                        .into_iter()
                        .take(18)
                    {
                        states.set_monster(kind, &Default::default(), Default::default(), now)?;
                    }
                }
            }
            State::Custom(1) if previous == State::Custom(0) && self.position()[2] == 0 => {
                self.hp = self.max_hp();
                self.native_layer(4, 100, [0; 2], now)?;
            }
            State::Custom(2) => {
                if self.buffalo.as_ref().unwrap().escape.is_none() {
                    self.buffalo.as_mut().unwrap().escape = Some(now);
                    self.buffalo.as_mut().unwrap().pending_escape_speech = true;
                    self.native.sounds.push("R_ROBBER_RUN");
                }
                self.change_native_ai_mode(29, now)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// 7E00B6 等 ETC 4 的附件结束，随后才切到 ETC 0。两端共用动画时钟。
    pub(super) fn advance_buffalo_layers(
        &mut self,
        player: &mut PlayerCharacter,
        now: i32,
        entered: &mut Vec<usize>,
    ) -> Result<()> {
        if std::mem::take(&mut self.buffalo.as_mut().unwrap().pending_escape_speech)
            && player.runtime.damage.random_value() & 1 == 0
        {
            self.request_speech(24, Some(2), false);
        }
        if self.state == State::Custom(1) && self.attack_motion.extra.is_none() {
            let effect = &self.data.attack_motion.extra[&4].clip;
            if !self
                .attached
                .iter()
                .any(|(a, _)| Arc::ptr_eq(&a.clock.clip, effect))
            {
                self.set_extra(0, now, entered)?;
            }
        }
        Ok(())
    }

    /// 假死不沿普通 ETC 结束转待机。逃跑保留命中和受击，使用公共方向时钟与地图通行。
    pub(super) fn buffalo_action(
        &mut self,
        player: &mut PlayerCharacter,
        map: &CNRDMap,
        dt: i32,
        now: i32,
    ) -> Result<bool> {
        if self.state == State::Custom(1) {
            if self.attack_motion.extra.is_none() || !IsEnd(&self.animation) {
                return Ok(true);
            }
            if player.runtime.damage.random_value() & 1 != 0 {
                self.request_speech(24, Some(1), false);
            }
        }
        if self.state == State::Custom(0) {
            return Ok(true);
        }
        if self.buffalo.as_ref().unwrap().escape.is_none() {
            return Ok(false);
        }
        if self.state != State::Custom(2) {
            self.switch(State::Custom(2), now)?;
        }
        let walk =
            self.native_mode_walk(map, None, now, || player.runtime.damage.random_value())?;
        self.walk_velocity(map, walk, dt)?;
        Ok(true)
    }
}
