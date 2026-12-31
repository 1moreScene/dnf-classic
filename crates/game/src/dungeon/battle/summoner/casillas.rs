//! CNCasillas 的入场、追加操作及 MoveSlash。动画阶段由怪物控制席发 05h。

use crate::jobs::mage::summoner::casillas_phase;

// 7D20C0 同一网络阶段可包含多个本地自定义动作。
const ENTER: usize = 0;
const START: usize = 1;
const START_BACK: usize = 2;
const AIM: usize = 3;
const AIM_BACK: usize = 4;
const READY: usize = 5;
const DASH: usize = 6;
const SLASH: usize = 7;
const HIDE: usize = 8;
const HIDE_BACK: usize = 9;
const RETURN: usize = 10;
const RETURN_BACK: usize = 11;
const MOVE_SLASH_STATE: u8 = FIRST_CUSTOM_STATE + START as u8;

use crate::global::animation::{GetFrameStartTime, IsEnd};
use super::super::*;
use dnf_protocol::peer::{SetStatePacket, StationaryObjectPacket};

pub(in crate::dungeon::battle) struct Casillas {
    distance: i32,
    strikes: i32,
    attacks: [AttackInfo; 3],
}

/// 7D1D20 初始化的 +3027 与 +3028 分开，进入移动阶段才扣除本次追加操作。
#[derive(Default)]
pub(in crate::dungeon::battle) struct Slash {
    used: bool,
    rain: bool,
    origin: [i32; 3],
    target: [i32; 3],
    fired: i32,
}

impl Casillas {
    /// 7D20C0 以 +3B0 取八个 ETC 主体。附层来自 +104 的独立引用，切换主体时一同撤下。
    pub(in crate::dungeon::battle) fn load(
        pvf: &Archive,
        id: u16,
        mob: &Doc,
        path: &str,
        level: i32,
        motion: impl Fn(&str, usize) -> Result<Option<Motion>>,
        custom: &mut BTreeMap<usize, Motion>,
    ) -> Result<Option<Box<Self>>> {
        if id != 60024 {
            return Ok(None);
        }
        for i in ENTER..=SLASH {
            let mut body = motion("[etc motion]", i)?.context("missing Casillas motion")?;
            match i {
                READY => attach(
                    pvf,
                    path,
                    &mut body,
                    "animation/moveslash/ready.ani",
                    1,
                    [0; 2],
                )?,
                SLASH => attach(
                    pvf,
                    path,
                    &mut body,
                    "animation/moveslash/bladein.ani",
                    2,
                    [-9, -62],
                )?,
                _ => {}
            }
            custom.insert(i, body);
        }
        let attack = |slot| -> Result<AttackInfo> {
            let file = mob
                .resource(path, "[etc attack info]", slot)?
                .context("missing Casillas attack")?;
            AttackInfo::from_monster_script(&pvf.read(&file)?, level)
        };
        let ints = mob.field("[int data]")?;
        let distance = ints.integer(0)?;
        let strikes = ints.integer(1)?;
        ensure!(distance > 0 && strikes > 0, "invalid MoveSlash parameters");
        Ok(Some(Box::new(Self {
            distance,
            strikes,
            attacks: [attack(0)?, attack(1)?, attack(2)?],
        })))
    }

    /// 7D2ADD、7D2414、7D2715 只给入场、穿越和连斩装入 ATK。
    pub(in crate::dungeon::battle) fn attack(&self, i: usize) -> Option<&AttackInfo> {
        match i {
            ENTER => Some(&self.attacks[0]),
            DASH => Some(&self.attacks[1]),
            SLASH => Some(&self.attacks[2]),
            _ => None,
        }
    }
}

/// 同一主体上的刀光按加载顺序独立计时，不装入第二个攻击体。
fn attach(
    pvf: &Archive,
    owner: &str,
    body: &mut Motion,
    name: &str,
    layer: i32,
    offset: [i32; 2],
) -> Result<()> {
    let sub = crate::action::SubAnimation {
        path: name.into(),
        layer,
        frame: 0,
        offset,
    };
    if let Some(clip) = crate::passive_object::AttachedClip::for_motion(pvf, owner, &sub)? {
        body.attached.push(motion_scale::Layer::action(clip, offset));
    }
    Ok(())
}

/// 7D2C43、7D2D59、7D2EE1 分别是普通三个攻击原槽的首个刀光路径。
pub(in crate::dungeon::battle) fn attack_layers(
    pvf: &Archive,
    path: &str,
    slot: usize,
    body: &mut Motion,
) -> Result<()> {
    let count = [2, 3, 2][slot];
    for n in 1..=count {
        attach(
            pvf,
            path,
            body,
            &format!("animation/slash/slash{}-{n}.ani", slot + 1),
            n,
            [0; 2],
        )?;
    }
    Ok(())
}

/// 7D20C0 的 05 参数，准备和收刀两次本地换 ANI 不另发状态。
fn phase(state: State) -> i32 {
    match state {
        State::Custom(START | START_BACK) => casillas_phase::START,
        State::Custom(AIM..=READY) => casillas_phase::AIM,
        State::Custom(DASH) => casillas_phase::DASH,
        State::Custom(SLASH | HIDE | HIDE_BACK) => casillas_phase::SLASH,
        State::Custom(RETURN | RETURN_BACK) => casillas_phase::RETURN,
        _ => casillas_phase::IDLE,
    }
}

impl Battle {
    /// 7D2B94 离场与死亡共用 +3025，两种状态相继到达也只允许一个 30567。
    pub(in crate::dungeon::battle) fn receive_sword_rain(
        &mut self,
        sender: u16,
        p: &StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<bool> {
        if !self.accepts_stationary(sender, p) || p.parameter != 0 || !p.direction.horizontal() {
            return Ok(false);
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            Some(m.identity()) == p.owner
                && m.master() == Some(sender)
                && m.state == State::Down
                && m.casillas.as_ref().is_some_and(|s| !s.rain)
        }) else {
            return Ok(false);
        };
        if p.position.map(i32::from) != m.position() || p.direction != m.right.into() {
            return Ok(false);
        }
        m.install_stationary(p, m.data.attack_motion.stationary[&30567].clone(), now)?;
        let s = m.casillas.as_mut().unwrap();
        s.used = true;
        s.rain = true;
        Ok(true)
    }

    /// 7313B0 只找本人所召且仍存活的实例，不以当前控制席推导主人。
    pub fn casillas_stage(&self, owner: [u16; 2]) -> Option<(bool, i32)> {
        self.monsters.iter().find_map(|m| {
            let slash = m.casillas.as_ref()?;
            let stage = phase(m.state);
            (m.source() == Some(owner) && m.hp > 0 && !m.acknowledged)
                .then_some((!slash.used && stage < casillas_phase::START, stage))
        })
    }

    /// 74969C→749759 仅由怪物控制席提交。05h 的原四个参数会在本帧的状态收集器送出。
    pub fn command_casillas(&mut self, owner: [u16; 2], args: [i32; 4], now: i32) -> Result<()> {
        let local = self.local_actor();
        if let Some(m) = self.monsters.iter_mut().find(|m| {
            m.casillas.is_some()
                && m.hp > 0
                && !m.acknowledged
                && m.source() == Some(owner)
                && m.master() == Some(local)
        }) {
            m.slash_state(&args, now)?;
        }
        Ok(())
    }
}

impl Monster {
    /// 7D2BBF 通过 +2CC 以原地、方向四、工厂参数零提交。4FA927 将四展开为自身朝向。
    pub(in crate::dungeon::battle) fn sword_rain(
        &mut self,
        player: &mut PlayerCharacter,
        summons: &mut summon::Registry,
        seat: u8,
        networked: bool,
        now: i32,
    ) -> Result<()> {
        if self.state == State::Down && self.casillas.as_ref().is_some_and(|s| !s.rain) {
            let def = self.data.attack_motion.stationary[&30567].clone();
            self.publish_stationary(
                player,
                summons,
                seat,
                networked,
                now,
                self.identity(),
                def,
                self.position(),
                self.right.into(),
                0,
                false,
            )?;
            let s = self.casillas.as_mut().unwrap();
            s.used = true;
            s.rain = true;
        }
        Ok(())
    }

    /// 7D2FD5 只进入一次状态 17，不因移动、换控制席或换房重新播放。
    pub(in crate::dungeon::battle) fn enter_casillas(&mut self, now: i32) -> Result<()> {
        self.casillas = Some(Box::default());
        self.switch(State::Custom(ENTER), now)
    }

    /// 408680 为严格背面，408620 为严格正面，目标和自身重叠时两者均为假。
    fn back(&self, x: i32) -> bool {
        if self.right {
            x < self.position()[0]
        } else {
            x > self.position()[0]
        }
    }

    /// 7D228A 保存原位置和目标。后续四段只接受紧邻的阶段号，不能跳过起手伪造命中。
    fn slash_state(&mut self, args: &[i32], now: i32) -> Result<bool> {
        if self.hp <= 0 || self.acknowledged {
            return Ok(false);
        }
        let stage = phase(self.state);
        let Some(s) = self.casillas.as_ref() else {
            return Ok(false);
        };
        let slot = match *args {
            [casillas_phase::START, x, y, d] if matches!(d, 0 | 1) && !s.used && stage < casillas_phase::START => {
                let origin = self.position();
                let s = self.casillas.as_mut().unwrap();
                s.origin = origin;
                s.target = [x, y, d];
                if self.back(x) {
                    self.right = d != 0;
                }
                START + usize::from(self.back(x))
            }
            [casillas_phase::AIM] if stage == casillas_phase::START => {
                let [x, y, d] = s.target;
                let origin = s.origin[0];
                self.set_attack_position([x, y, 0]);
                self.right = d != 0;
                AIM + usize::from(if self.right { origin > x } else { origin < x })
            }
            [casillas_phase::DASH] if stage == casillas_phase::AIM => {
                self.casillas.as_mut().unwrap().used = true;
                DASH
            }
            [casillas_phase::SLASH] if stage == casillas_phase::DASH => {
                let [x, y, _] = s.target;
                let distance = self.data.casillas.as_ref().unwrap().distance;
                self.set_attack_position([x + if self.right { distance } else { -distance }, y, 0]);
                SLASH
            }
            [casillas_phase::RETURN] if stage == casillas_phase::SLASH => {
                let origin = s.origin;
                let x = self.position()[0];
                self.set_attack_position(origin);
                RETURN + usize::from(if self.right {
                    x > origin[0]
                } else {
                    x < origin[0]
                })
            }
            _ => return Ok(false),
        };
        self.switch(State::Custom(slot), now)?;
        Ok(true)
    }

    /// 05h 状态 18 仅首段携带坐标和朝向，其余均为单元素向量。
    pub(in crate::dungeon::battle) fn casillas_packet(&self) -> Option<SetStatePacket> {
        let s = self.casillas.as_ref()?;
        let stage = phase(self.state);
        if stage < casillas_phase::START {
            return None;
        }
        let [network_id, object_id] = self.identity();
        let mut arguments = vec![stage];
        if stage == casillas_phase::START {
            arguments.extend(s.target)
        }
        Some(SetStatePacket {
            network_id,
            object_id,
            state: MOVE_SLASH_STATE,
            arguments,
        })
    }

    /// 验收控制席已经由 peer 核对。重复基准只确认当前段，不重开攻击或定时器。
    pub(in crate::dungeon::battle) fn receive_casillas(
        &mut self,
        map: &CNRDMap,
        p: &SetStatePacket,
        now: i32,
    ) -> Result<bool> {
        if p.state == FIRST_CUSTOM_STATE {
            return Ok(p.arguments.is_empty() && self.state == State::Custom(ENTER));
        }
        if p.state != MOVE_SLASH_STATE {
            return Ok(false);
        }
        if let [casillas_phase::START, x, y, _] = p.arguments[..]
            && (!(0..map.columns() as i32 * 16).contains(&x)
                || !(0..map.rows() as i32 * 12).contains(&y))
        {
            return Ok(false);
        }
        if self
            .casillas_packet()
            .is_some_and(|packet| packet.arguments == p.arguments)
        {
            return Ok(std::mem::take(&mut self.sync.resuming));
        }
        self.slash_state(&p.arguments, now)
    }

    /// 7D322C→7D32AA 用前三帧总时间计算位移，7D3348 沿首帧按 [int data] 的次数重置命中。
    pub(in crate::dungeon::battle) fn advance_slash(&mut self, now: i32) -> Result<()> {
        let State::Custom(slot) = self.state else {
            return Ok(());
        };
        let Some(s) = self.casillas.as_mut() else {
            return Ok(());
        };
        let data = self.data.casillas.as_ref().unwrap();
        let elapsed = self.animation.frame_start_ms + self.animation.frame_elapsed_ms();
        match slot {
            DASH => {
                let duration = GetFrameStartTime(&self.animation, 3).max(1);
                let length = data.distance * elapsed.clamp(0, duration) / duration;
                let [x, y, _] = s.target;
                self.set_attack_position([x + if self.right { length } else { -length }, y, 0]);
            }
            SLASH => {
                let interval = (GetFrameStartTime(&self.animation, 1) / data.strikes).max(1);
                let due = (elapsed / interval).min(data.strikes - 1);
                if s.fired < due {
                    s.fired = due;
                    self.consumed = false;
                    self.champion_contacts.clear();
                    self.grass_history.reset_for_attack();
                }
            }
            _ => {}
        }
        // 7D315A、7D340C 不请求新的状态，收发两端在自己的 ANI 完成时切到准备或消失。
        if IsEnd(&self.animation) && matches!(slot, AIM | AIM_BACK | SLASH) {
            let dest = if slot == SLASH {
                HIDE + usize::from(self.back(self.casillas.as_ref().unwrap().origin[0]))
            } else {
                READY
            };
            let changed = self.state_changed;
            self.switch(State::Custom(dest), now)?;
            self.state_changed = changed;
        }
        Ok(())
    }

    /// 7D30C1、7D31B0、7D32B0、7D3458 及 7D34D0 每段仅允许控制端发起下一次请求。
    pub(in crate::dungeon::battle) fn next_slash(&mut self, now: i32) -> Result<bool> {
        if self.casillas.is_none() || !matches!(self.state, State::Custom(_)) {
            return Ok(false);
        }
        if IsEnd(&self.animation) {
            let stage = phase(self.state);
            if matches!(stage, casillas_phase::IDLE | casillas_phase::RETURN) {
                self.switch(State::Waiting, now)?;
            } else {
                self.slash_state(&[stage + 1], now)?;
            }
        }
        Ok(true)
    }
}
