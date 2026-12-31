//! 空战机械的原生炮口与推进器差异。战斗数据始终由施放人当时的技能实例提供。
use crate::global::animation::GetAnimationFrameIndex;
use crate::global::attack::SetCurrentAttackPower;
use super::{MUZZLE, Monster, State, Tempester};
use anyhow::{Context, Result};

/// 7D0E0E、7D0E3C、7D0E7C。风暴的两组偏移分别在 E62EB0、E62ECC。
const TEMPESTER_MUZZLE: [[i32; 3]; 7] = [
    [63, 73, 25],
    [65, 60, 0],
    [60, 45, -25],
    [56, 31, -35],
    [47, 26, -45],
    [40, 14, -55],
    [24, 7, -70],
];

impl Tempester {
    /// 7D0DE7…7D0E93 创建与校验均按原类型选择 X、Z 偏移。俯仰档的顺序与 E62F20 一致。
    pub(super) fn muzzle(&self) -> &'static [[i32; 3]; 7] {
        if self.template == 60041 {
            &MUZZLE
        } else {
            &TEMPESTER_MUZZLE
        }
    }
}

impl Monster {
    /// 7D0B7A、7D088B、7D0AA7、7D1870…7D1996。推进器的前后两层均使用对应 MOB 的 ETC。
    pub(super) fn tempester_boost(&mut self, now: i32) -> Result<()> {
        let female = self.info.monster_index == 60041;
        let (back, front) = match self.state {
            State::Waiting => (9, female.then_some(15)),
            State::Moving => {
                let forward =
                    self.walking_velocity[0] != 0. && (self.walking_velocity[0] > 0.) == self.right;
                self.replace_motion_body((!forward).then_some(0), Some(now))?;
                let base = if forward { 10 } else { 12 };
                (
                    base + usize::from(
                        female || GetAnimationFrameIndex(&self.animation).is_some_and(|f| f > 0),
                    ),
                    female.then_some(base),
                )
            }
            State::Attack(_) => (14, female.then_some(15)),
            _ => return Ok(()),
        };
        for (layer, slot) in [(-1, Some(back)), (2, front)] {
            let Some(slot) = slot else { continue };
            let desired = self
                .data
                .extra_motion(slot)
                .context("missing air boost ANI")?;
            if self
                .attached
                .iter()
                .any(|(a, _)| a.layer == layer && a.path == desired.body)
            {
                continue;
            }
            self.attached.retain(|(a, _)| {
                a.layer != layer
                    || !(9..=15)
                        .any(|i| self.data.extra_motion(i).is_some_and(|m| a.path == m.body))
            });
            self.native_layer(slot, layer, [0; 2], now)?;
        }
        Ok(())
    }
}

/// 7D0292、7D172C、7D1AF9。普通待机到期先预警 500 ms，指向引爆直接进入冲刺。
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Phase {
    #[default]
    Active,
    Warning(i32),
    Dash,
}

/// 7CFD92 暂存 63 L3，7D06AE 冲刺时才配合当前模板的 ETC ATK 0。
pub(super) struct Rush {
    pub(super) phase: Phase,
    attack: std::sync::Arc<super::AttackInfo>,
}

impl Rush {
    /// 将 ATK 复制到召唤物实例，避免不同角色的 63 等级互相覆盖。
    pub(super) fn load(m: &Monster, skill: Tempester) -> Result<Self> {
        let mut attack = m
            .data
            .extra_motion(1)
            .and_then(|body| body.frame_attacks.get(&0))
            .context("missing Tempester dash attack")?
            .as_ref()
            .clone();
        SetCurrentAttackPower(&mut attack, skill.blast as f32);
        Ok(Self {
            phase: Phase::Active,
            attack: std::sync::Arc::new(attack),
        })
    }
}

impl Monster {
    /// 7D078E…7D0860 进入状态 17 时停步，重放待机推进器。此时没有冲刺攻击。
    pub(super) fn tempester_warning(&mut self, now: i32) -> Result<()> {
        self.switch(State::Waiting, now)?;
        self.walking_velocity = [0.; 2];
        self.attached.clear();
        self.native_layer(9, -1, [0; 2], now)?;
        self.native.sounds.push("TEMPESTER_DIE");
        Ok(())
    }

    /// 7D05BF…7D077E 切换主体并安装两张独立附层。两性在冲刺阶段都从 ETC 10 开始。
    pub(super) fn tempester_rush(&mut self, now: i32) -> Result<()> {
        self.set_extra(1, now, &mut vec![])?;
        self.native_layer(2, 1, [0; 2], now)?;
        self.native_layer(10, -1, [0; 2], now)?;
        self.native.sounds.push("TEMPESTER_RUSH");
        self.consumed = false;
        Ok(())
    }

    /// 7D1B3B…7D1B94 机身进入第二帧后更换后层，不重启独立的 ETC 2。
    pub(super) fn tempester_rush_frame(&mut self, now: i32) -> Result<()> {
        if GetAnimationFrameIndex(&self.animation).is_none_or(|f| f == 0) {
            return Ok(());
        }
        let old = self.data.extra_motion(10).context("missing rush boost")?;
        let count = self.attached.len();
        self.attached
            .retain(|(a, _)| a.layer != -1 || a.path != old.body);
        if self.attached.len() != count {
            self.native_layer(11, -1, [0; 2], now)?;
        }
        Ok(())
    }

    /// 7D06A9 的 +1A4 设置本体攻击，能否命中仍取决于当前主体 ANI 的实际攻击框。
    pub(in crate::dungeon::battle) fn tempester_rush_attack(
        &self,
    ) -> Option<&std::sync::Arc<super::AttackInfo>> {
        let machine = self.air_machine.as_ref()?;
        let super::Body::Tempester { rush, .. } = &machine.body else {
            return None;
        };
        (rush.phase == Phase::Dash
            && self.attack_motion.extra == Some(1)
            && machine.child.is_none()
            && self.hp > 0)
            .then_some(&rush.attack)
    }
}

/// 7D0C00 以同一轮导弹为单位累计已分配次数，7D022E 离开武器动作时清空。
#[derive(Default)]
pub(super) struct Salvo {
    assigned: std::collections::BTreeMap<[u16; 2], i32>,
    ready: Option<i32>,
    alerted: bool,
}

impl Salvo {
    /// 7D0C1A…7D0D74 以当前 AI 目标为中心，按受击资格、分配次数、距离、场景顺序确定一枚导弹。
    pub(super) fn select(
        &mut self,
        m: &Monster,
        center: [i32; 3],
        radius: i32,
    ) -> Option<([i32; 3], i32)> {
        let (selected, height) = m
            .objects
            .wave_targets(m.identity(), center, radius, i32::MAX, false)
            .into_iter()
            .min_by_key(|(c, _)| {
                let used = c
                    .network
                    .and_then(|id| self.assigned.get(&id))
                    .copied()
                    .unwrap_or(0);
                (used, crate::global::motion::GetDistanceObject(center, c.position, false))
            })?;
        // 7D129F、7D1CC0 只给选中的受体加一，发射本身不消耗受体的伤害次数。
        *self.assigned.entry(selected.network?).or_default() += 1;
        Some((selected.position, height))
    }

    /// 7D1623…7D16A9 的预警独立于施放人时钟。7D1744 只在待机、时间已到时重新开启武器。
    pub(super) fn update(
        &mut self,
        m: &mut Monster,
        now: i32,
        age: i32,
        lifetime: i32,
        phase: Phase,
    ) {
        if phase != Phase::Active {
            return;
        }
        if !self.alerted && lifetime.wrapping_sub(age) <= 1500 {
            m.native.sounds.push("TEMPESTER_ALERT");
            self.alerted = true;
        }
        if m.state == State::Waiting
            && self
                .ready
                .is_some_and(|deadline| now.wrapping_sub(deadline) >= 0)
            && let Some(slot) = m.data.attack_slot(1)
        {
            m.attack_timers[slot].set_enabled(true);
            self.ready = None;
        }
    }
}

impl Monster {
    /// 7D09BD、7D0A32 在进入各武器槽时重置节拍。7D0A43…7D0A9B 用 63 S5 控制导弹槽。
    pub(in crate::dungeon::battle) fn tempester_switch(
        &mut self,
        state: State,
        now: i32,
    ) -> Result<()> {
        let Some(machine) = self.air_machine.as_deref() else {
            return Ok(());
        };
        if !matches!(machine.body, super::Body::Tempester { .. }) {
            return Ok(());
        }
        let target = if matches!(state, State::Attack(_)) {
            self.control.target.and_then(|key| {
                let pos = self
                    .objects
                    .snapshot()
                    .iter()
                    .find(|c| c.key == key)?
                    .position;
                let h = self
                    .objects
                    .hold_targets
                    .iter()
                    .find(|b| b.key == key)?
                    .height;
                Some((pos, h))
            })
        } else {
            None
        };
        if let Some(([x, _, _], _)) = target
            && x != self.position()[0]
        {
            self.right = x > self.position()[0];
        }
        let angle = super::aim(self.position(), target);
        let Some(super::Body::Tempester {
            skill,
            launcher,
            timer,
            slot: angle_slot,
            shots,
            ..
        }) = self
            .air_machine
            .as_deref_mut()
            .map(|machine| &mut machine.body)
        else {
            return Ok(());
        };
        launcher.salvo.assigned.clear();
        let State::Attack(slot) = state else {
            return Ok(());
        };
        self.native.sounds.push("R_TEMPESTER_ATK");
        match self.data.skills[slot].index {
            0 => {
                timer.reset();
                *shots = 0;
                *angle_slot = angle;
                self.tempester_angle(angle)?;
            }
            1 => {
                launcher.timer.reset();
                launcher.received = 0;
                launcher.salvo.ready = Some(now.wrapping_add(skill.cooldown));
                self.attack_timers[slot].set_enabled(false);
                self.native.sounds.push("TEMPESTER_HATCH_OPEN");
            }
            _ => {}
        }
        Ok(())
    }

    /// 7D0162…7D0197 的七档机身共用原动作时间。第零档才是 MOB 的攻击动作零。
    pub(super) fn tempester_angle(&mut self, angle: usize) -> Result<()> {
        self.replace_motion_body((angle != 0).then_some(angle + 2), None)
    }

    /// 7D1640…7D168B 在寿命的最后 1500 毫秒复用 4A2510，17、18 阶段停止预警。
    pub(in crate::dungeon::battle) fn tempester_tint(&self, now: i32) -> Option<[u8; 4]> {
        let machine = self.air_machine.as_ref()?;
        let super::Body::Tempester { skill, rush, .. } = &machine.body else {
            return None;
        };
        let age = now.wrapping_sub(self.created);
        if rush.phase != Phase::Active || skill.lifetime.wrapping_sub(age) > 1500 {
            return None;
        }
        let phase = crate::animation::triangle_phase(age as u64, 250).ok()?;
        Some([255, 0, 0, (50 + 205 * phase / 250) as u8])
    }
}

impl super::Battle {
    /// E2EC2C+2B0 → 7CF910。1Ah 的技能字段是七档编号，攻击与射击计数均由真实 15h 处理。
    pub fn receive_tempester_angle(
        &mut self,
        sender: u16,
        packet: dnf_protocol::peer::SkillEffectPacket<0>,
    ) -> Result<bool> {
        if sender == self.local_actor() || packet.skill >= 7 {
            return Ok(false);
        }
        let Some(machine) = self.monsters.iter_mut().find(|m| {
            m.identity() == packet.identity
                && m.hp > 0
                && !m.acknowledged
                && m.master() == Some(sender)
                && matches!(m.state,State::Attack(i) if m.data.skills[i].index == 0)
        }) else {
            return Ok(false);
        };
        let Some(air) = machine.air_machine.as_deref_mut() else {
            return Ok(false);
        };
        let super::Body::Tempester {
            slot,
            rush,
            skill,
            shots,
            ..
        } = &mut air.body
        else {
            return Ok(false);
        };
        if air.child.is_some() || rush.phase != Phase::Active || *shots >= skill.gun_timer[1] {
            return Ok(false);
        }
        *slot = usize::from(packet.skill);
        machine.tempester_angle(usize::from(packet.skill))?;
        Ok(true)
    }
}
