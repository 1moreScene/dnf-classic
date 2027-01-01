//! 4BA9B0 → 4BF9E0 → 4C4000 → CNRDActiveStatus。每个活动对象持有独立的十八个槽。
use crate::global::object::IsMyControlObject;
use crate::global::status::{IsValidActiveStatus, ReleaseActiveStatus, sendSetActiveStatusPacket};
mod action;
mod damage;
mod effects;
pub use effects::StatusLayer;
#[cfg(test)]
#[path = "active_status/active_status_test.rs"]
mod tests;
pub use damage::StatusAttack;
mod update;
pub(super) use update::StatusModifiers;
mod rules;
use super::{runtime::CharacterRuntime, state::CharacterState};
use crate::{attack::AttackActiveStatus, numeric::truncate_i32};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::ActiveStatusPacket;
use dnf_pvf::active_status::ActiveStatusTable;
pub use rules::{ActiveStatus, ActiveStatusSource, StatusControl, StatusRequestControl};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct StatusInstance {
    pub level: i32,
    pub duration: i32,
    pub started: i32,
    pub source: ActiveStatusSource,
    pub parameters: Vec<i32>,
    pub elapsed: i32,
    pub hits: i32,
    accounted: i32,
    next_bleed: i32,
    next_burn: i32,
    shake: i32,
    // 525EA8 先累计请求量，能否实际缩短计时在其后判断。52947A 用请求量选择碎冰表现。
    shake_requested: i32,
}
impl StatusInstance {
    /// 角色和怪物按相同的源、等级、持续时间及独立伤害时钟创建记录。
    fn new(
        kind: ActiveStatus,
        level: i32,
        duration: i32,
        source: ActiveStatusSource,
        now: i32,
        parameters: &[i32],
    ) -> Self {
        let mut parameters = parameters.to_vec();
        source.adjust_power(kind, &mut parameters);
        Self {
            level,
            duration,
            source,
            started: now,
            elapsed: 0,
            next_burn: parameters.get(3).copied().unwrap_or_default(),
            parameters,
            hits: 0,
            accounted: 0,
            next_bleed: 500,
            shake: 0,
            shake_requested: 0,
        }
    }
    /// 原 +54 保存初始持续时间，计时器的经过值单独读取。
    pub fn remaining(&self) -> i32 {
        self.duration.saturating_sub(self.elapsed).max(0)
    }
    /// 529E01..529FEB 按专有整数之和乘初始毫秒数做无符号比较。
    fn weight(&self, n: usize) -> u32 {
        self.parameters
            .iter()
            .take(n)
            .copied()
            .fold(0i32, i32::wrapping_add)
            .wrapping_mul(self.duration) as u32
    }
}

#[derive(Default, Debug, Serialize)]
pub struct CNRDActiveStatus {
    /// 只有练习场创建的首条状态循环生效。技能叠加的同类记录仍独立到期。
    #[serde(skip)]
    persistent: bool,
    #[serde(skip)]
    next_number: i32,
    #[serde(skip)]
    pending_number: i32,
    pub instances: Vec<StatusInstance>,
    paused_at: Option<i32>,
    // 528AD0、52988C 的动作等待只停实例计时器，不暂停 ANI。
    waiting_at: Option<i32>,
}
impl CNRDActiveStatus {
    /// 原 +08 检查槽中仍有正等级的记录。
    pub fn is_active(&self) -> bool {
        self.instances.iter().any(|v| v.level > 0)
    }
    /// 524400 返回首个匹配归属的位置。原循环查不到时返回实例数。
    pub fn index_of(&self, parent: Option<[u16; 2]>) -> usize {
        self.instances
            .iter()
            .position(|s| s.source.parent.or(crate::global::status::GetAppendageAttacker(s)) == parent)
            .unwrap_or(self.instances.len())
    }
    /// 4C6A20 的槽暂停查询。
    pub fn is_paused(&self) -> bool {
        self.paused_at.is_some()
    }
    /// 原 +18，索引为空时遍历取最高等级。
    pub fn level(&self, index: Option<usize>) -> i32 {
        index.map_or_else(
            || {
                self.instances
                    .iter()
                    .map(|v| v.level)
                    .max()
                    .unwrap_or_default()
            },
            |i| self.instances.get(i).map_or(0, |v| v.level),
        )
    }
    /// 原 +14，索引为空时返回该槽最长经过时间。
    pub fn elapsed(&self, index: Option<usize>) -> i32 {
        index.map_or_else(
            || {
                self.instances
                    .iter()
                    .map(|v| v.elapsed)
                    .max()
                    .unwrap_or_default()
            },
            |i| self.instances.get(i).map_or(0, |v| v.elapsed),
        )
    }
    /// 原 +20，更新指定记录时重新开始该记录的独立计时。
    pub fn set_duration(&mut self, index: usize, duration: i32, now: i32) -> bool {
        if let Some(v) = self.instances.get_mut(index) {
            if self.waiting_at.is_some() {
                self.waiting_at = Some(now);
            }
            v.started = now;
            v.elapsed = 0;
            v.duration = duration.max(0);
            v.accounted = 0;
            v.shake = 0;
            v.shake_requested = 0;
            v.next_bleed = 500;
            v.next_burn = v.parameters.get(3).copied().unwrap_or_default();
            true
        } else {
            false
        }
    }
    /// 524100 原暂停标记挂在槽上，恢复时逐条排除暂停经过时间。
    fn pause(&mut self, paused: bool, now: i32) {
        if paused {
            self.paused_at.get_or_insert(now);
        } else if let Some(start) = self.paused_at.take() {
            // 等待受击动作的计时器已排除这段暂停，不能再重复顺延。
            if self.waiting_at.is_some() {
                return;
            }
            self.next_number = self.next_number.wrapping_add(now.wrapping_sub(start));
            for v in &mut self.instances {
                v.started = v.started.wrapping_add(now.wrapping_sub(start));
            }
        }
    }
    /// 原 529D1A、529DF3 的重复附加分派，保留首条的来源和等级。
    fn start(&mut self, kind: ActiveStatus, mut entry: StatusInstance) -> bool {
        use ActiveStatus::*;
        if let Some(at) = self.paused_at {
            entry.started = at;
        }
        if self.instances.is_empty() {
            self.next_number = entry.started.wrapping_add(500);
            self.pending_number = 0;
            // 52988C 的首次等待从附加时算起，怪物和角色都可能先进入受击动作。
            if kind == Stun {
                self.waiting_at = Some(entry.started);
            }
        }
        match kind {
            Slow | Haste | Curse | Bless | Blind | WeaponBreak | ArmorBreak
                if !self.instances.is_empty() =>
            {
                let n = kind.parameter_count();
                let current = &mut self.instances[0];
                if current.weight(n) >= entry.weight(n) {
                    return false;
                }
                current.parameters = entry.parameters;
                self.set_duration(0, entry.duration, entry.started)
            }
            Freeze | Stun | Stone | Sleep | Element | Confuse | Hold if self.is_active() => false,
            _ => {
                self.instances.push(entry);
                true
            }
        }
    }
}

/// 对应 1B48 起的对象数组，首次附加才为槽分配记录。
pub struct ActiveStatuses {
    pub numbers: Vec<(i32, Vec<(Option<[u16; 2]>, i32)>)>,
    pub table: ActiveStatusTable,
    slots: [CNRDActiveStatus; ActiveStatus::ALL.len()],
    /// 刚由空槽进入的异常。在现有战斗更新内消费，避免为装备另开全图查询。
    entered: u32,
    pub(crate) mode: i32,
    pub outgoing: Vec<ActiveStatusPacket>,
    pub attacks: Vec<StatusAttack>,
    pub(crate) direct_requests: Vec<crate::combat::direct::DirectRequest>,
    pub(crate) emp: Vec<crate::passive_object::at_spitfire_lightning::Attachment>,
    visuals: effects::Visuals,
    shake_inputs: u8,
    object_shake: bool,
    /// 派生 +42C 可以拒绝本地安装，但 +428 的 0E 发送仍独立进行。
    pub(crate) reject_install: bool,
    pub(crate) shake_sequence: u32,
    pub outgoing_shakes: Vec<dnf_protocol::peer::InputShakePacket>,
    shake_right: bool,
    feedback: Vec<ActiveStatus>,
    damage_constants: [f32; 19],
    pub durability_requests: Vec<u8>,
    pub room_seed: u32,
    pub(crate) wear: super::equipment::wear::Wear,
}
impl ActiveStatusSource {
    /// 4BFB20 的控制端和攻击端请求共用 0E 正文，短整数只在封包时截取。
    pub(crate) fn packet(self, target:[u16;2], slot:&AttackActiveStatus)->ActiveStatusPacket {
        self.packet_for(target, slot.status as u8, slot)
    }

    /// 4BFAE7..4BFB12 在时长为零时先清等级。解除请求可只有显式槽号，不能读取空 ATK 的编号 18。
    fn packet_for(self, target: [u16; 2], status: u8, slot: &AttackActiveStatus) -> ActiveStatusPacket {
        ActiveStatusPacket {
            target,
            status,
            level: if slot.duration == 0 { 0 } else { slot.level as u16 },
            duration: slot.duration as u16,
            source: self.identity,
            parent: self.parent,
            parameters: slot.parameters.iter().map(|&v|v as i16).collect(),
        }
    }
}

impl ActiveStatuses {
    /// 6D8DC0 只累计 523C10 能映射到异常抗性的活动槽。同槽的多个来源只贡献一次。
    pub(crate) fn abnormal_count(&self) -> i32 {
        self.active().filter(|(kind, _)| kind.resistance_tag().is_some()).count() as i32
    }

    /// 只读当前归档的参数，计时、渲染和待发通知各自独立。
    pub fn load(pvf: &dnf_pvf::Archive) -> Result<Self> {
        let parameters =
            dnf_pvf::parameter::EtcParameterDocument::parse(&pvf.read("etc/etcparameter.etc")?)?;
        Ok(Self::empty(
            ActiveStatusTable::load(pvf)?,
            parameters.damage_formula_constants()?,
            super::equipment::wear::Wear::load(&parameters)?,
        ))
    }
    /// 同场对象仅复用表值，不能复制施加者已有的计时、通知或动作。
    pub(crate) fn empty_like(&self) -> Self {
        Self::empty(self.table.clone(), self.damage_constants, self.wear.without_owner())
    }
    /// 为新对象初始化独立槽。
    fn empty(table: ActiveStatusTable, damage_constants: [f32; 19], wear: super::equipment::wear::Wear) -> Self {
        Self {
            wear,
            room_seed: 0,
            mode: 0,
            durability_requests: vec![],
            table,
            slots: Default::default(),
            entered: 0,
            outgoing: Vec::new(),
            attacks: Vec::new(),
            direct_requests: Vec::new(),
            emp: Vec::new(),
            visuals: Default::default(),
            shake_inputs: 0,
            object_shake: false,
            reject_install: false,
            shake_sequence: 0,
            outgoing_shakes: vec![],
            shake_right: false,
            feedback: Vec::new(),
            numbers: Vec::new(),
            damage_constants,
        }
    }
    /// 在本地新对象的空槽中固定首条异常，保留原始时长供出血、中毒、灼伤和感电计算。
    pub(crate) fn install_persistent_status(&mut self, kind:ActiveStatus, slot:&AttackActiveStatus,
        source:ActiveStatusSource, now:i32)->Result<()> {
        ensure!(!self.has(kind) && slot.duration>0,"invalid persistent status {kind:?}");
        let blocked=std::mem::take(&mut self.reject_install);
        let changed=self.set_monster(kind,slot,source,now);
        self.reject_install=blocked;
        ensure!(changed?, "unable to initialize status {kind:?}");
        self.slots[kind as usize].persistent=true;
        Ok(())
    }
    /// 只在状态实际建立时登记，取施加者或其直接归属。0E 的接收者也走同一处。
    pub fn take_inflicted_by(&mut self, owner:[u16;2])->Vec<ActiveStatus> {
        let mut mask=std::mem::take(&mut self.entered);
        let mut kinds=Vec::new();
        while mask!=0 {
            let slot=&self.slots[mask.trailing_zeros() as usize];
            if slot.instances.first().is_some_and(|entry|entry.source.parent.or(crate::global::status::GetAppendageAttacker(entry))==Some(owner)) {
                if let Ok(kind)=ActiveStatus::from_id(mask.trailing_zeros() as i32) {kinds.push(kind);}
            }
            mask&=mask-1;
        }
        kinds
    }

    /// 4C4000 的活动槽更新，怪物不持有角色的动作队列或穿戴耐久。
    pub(crate) fn set_monster(
        &mut self,
        kind: ActiveStatus,
        slot: &AttackActiveStatus,
        source: ActiveStatusSource,
        now: i32,
    ) -> Result<bool> {
        use ActiveStatus::*;
        if self.reject_install {return Ok(false);}
        let first = !self.has(kind);
        if slot.level <= 0 || slot.duration <= 0 {
            if first || self.get(kind).persistent {
                return Ok(false);
            }
            let old = std::mem::take(&mut self.slots[kind as usize]);
            self.visuals.end(kind, now, old.instances.first());
            return Ok(true);
        }
        ensure!(
            slot.parameters.len() == kind.parameter_count(),
            "invalid monster status parameters"
        );
        if (kind == Stun && self.has(Sleep)) || (kind == Sleep && self.has(Stun)) {
            return Ok(false);
        }
        let entry = StatusInstance::new(kind, slot.level, slot.duration, source, now, &slot.parameters);
        let changed = self.slots[kind as usize].start(kind, entry);
        if changed {
            if first {self.entered|=1<<(kind as u8);}
            self.visuals.start(kind, now, first);
        }
        Ok(changed)
    }
    /// 58EB4E、58EB6B 先查同槽，再以基础概率 100 检查抗性。58EBEA 直接调 +42C。
    pub(crate) fn registered_status(
        &self,
        kind: ActiveStatus,
        level: i32,
        duration: Option<i32>,
        flags: u32,
        resistance: i32,
        mut draw: impl FnMut() -> u32,
    ) -> Option<AttackActiveStatus> {
        if self.has(kind)
            || ActiveStatus::after_resistance(100., resistance) * 100. <= f64::from(draw() % 10000)
        {
            return None;
        }
        let mut slot = kind.parameters(&self.table, level, flags);
        if let Some(ms) = duration {
            slot.duration = ms;
        }
        Some(slot)
    }

    /// 4BF9E0 的控制端每次请求均生成 0E；槽已为空也通知解除，接收端只执行 set_monster。
    pub(crate) fn request_monster_status(
        &mut self,
        target: [u16; 2],
        kind: ActiveStatus,
        slot: &AttackActiveStatus,
        source: ActiveStatusSource,
        now: i32,
    ) -> Result<bool> {
        let changed=self.set_monster(kind, slot, source, now)?;
        self.outgoing.push(source.packet_for(target, kind as u8, slot));
        Ok(changed)
    }

    /// 原 441A70 以 4 为起点查询 441AB0 的六个选择值。
    pub(crate) fn uses_human_rate(&self) -> bool {
        matches!(self.mode, 4 | 6 | 7 | 9)
    }
    /// 523F70 和 52447F 在指定模式以施加者为等级差基准，双方的 50 抵消。
    pub(crate) fn level_delta(
        &self,
        level: i32,
        source: ActiveStatusSource,
        target: impl Into<i32>,
    ) -> i32 {
        let reference = if self.uses_human_rate() || self.mode == 10 {
            source.level
        } else {
            target.into()
        };
        level.saturating_sub(reference)
    }
    /// 524090 只重设指定实例，暂停中的槽以冻结时刻为新起点。
    pub fn set_duration(
        &mut self,
        kind: ActiveStatus,
        index: usize,
        duration: i32,
        now: i32,
    ) -> bool {
        let slot = &mut self.slots[kind as usize];
        slot.set_duration(index, duration, slot.paused_at.unwrap_or(now))
    }
    /// 4BAA60 的存在与活动检查共用一个入口。
    pub fn has(&self, kind: ActiveStatus) -> bool {
        self.get(kind).is_active()
    }
    /// 查询原对象对应的一个槽，不执行刷新。
    pub fn get(&self, kind: ActiveStatus) -> &CNRDActiveStatus {
        &self.slots[kind as usize]
    }
    /// 有效状态按 FECD90 顺序迭代，不以到达顺序改变属性合并顺序。
    pub fn active(&self) -> impl Iterator<Item = (ActiveStatus, &CNRDActiveStatus)> {
        ActiveStatus::ALL
            .into_iter()
            .zip(&self.slots)
            .filter(|(_, s)| s.is_active())
    }
    /// 524100 同步计时器和当前槽的独立动画，保留其他槽的进度。
    pub fn pause(&mut self, kind: ActiveStatus, paused: bool, now: i32) -> Result<()> {
        let slot = &mut self.slots[kind as usize];
        if slot.is_active() && paused != slot.paused_at.is_some() {
            self.visuals.pause(kind, paused, now)?;
            slot.pause(paused, now);
        }
        Ok(())
    }
    /// 54EE10 和 54EF25 取全部失明记录的最小第一参数。
    pub fn blind_power(&self) -> Option<i32> {
        self.get(ActiveStatus::Blind)
            .instances
            .iter()
            .filter_map(|s| s.parameters.first().copied())
            .min()
            .map(|v| v.min(100))
    }
    /// 4C8B50 为持有 +494 标志的拘束单独打开输入，不改变冰冻、眩晕等异常状态。
    pub(crate) fn set_object_shake(&mut self, enabled: bool) {
        if enabled && !self.object_shake {
            self.shake_inputs = 0;
        }
        self.object_shake = enabled;
    }
    /// 4C8AD5 统一检查异常和被动对象的挣脱资格。
    pub(crate) fn accepts_shake(&self) -> bool {
        self.object_shake || self.immobilized()
    }
    /// 102A100 标出的冰冻、眩晕、石化参与输入挣脱。
    pub fn immobilized(&self) -> bool {
        use ActiveStatus::*;
        self.has(Freeze) || self.has(Stone) || self.has(Stun)
    }
    /// 4BE65B 和 4BC32B 以相同的两项状态禁止常规受击反应和抓取。
    pub fn frozen(&self) -> bool {
        self.has(ActiveStatus::Freeze) || self.has(ActiveStatus::Stone)
    }
    /// 4C8B50、525E40 的输入响应只作用于已登记的状态；不在无输入时自动挣脱。
    pub fn shake(&mut self) {
        self.shake_sequence = self.shake_sequence.wrapping_add(1);
        for k in [
            ActiveStatus::Freeze,
            ActiveStatus::Stun,
            ActiveStatus::Stone,
        ] {
            let mut applied = false;
            for v in &mut self.slots[k as usize].instances {
                let next = v.shake_requested.saturating_add(500);
                v.shake_requested = next;
                if f64::from(next) <= f64::from(v.duration) * f64::from(0.8_f32)
                    && v.remaining() > 500
                {
                    v.shake = next;
                    v.elapsed += 500;
                    applied = true;
                }
            }
            if applied {
                self.feedback.push(k);
            }
        }
    }
    /// 销毁来源时解除引用，不保留指向已离房对象的身份。
    pub fn forget(&mut self, identity: [u16; 2]) {
        self.retain_sources(|id| id != identity);
    }

    /// 换房只保留随行角色来源，APC 改号时一并迁移状态归属，不让地图行继承旧身份。
    pub fn transfer_sources(&mut self, members: &[Option<u16>], apcs: &std::collections::BTreeMap<u16, u16>) {
        self.map_sources(|[net, uid]| {
            if net != dnf_protocol::peer::APC_NETWORK { return None; }
            if members.contains(&Some(uid)) { return Some([net, uid]); }
            apcs.get(&uid).map(|&new| [net, new])
        });
        self.attacks.clear();
    }

    /// 5243C0 的来源与归属分别失效，单次遍历保留所有状态实例和原计时。
    pub fn retain_sources(&mut self, keep: impl Fn([u16; 2]) -> bool) {
        self.map_sources(|id| keep(id).then_some(id));
    }

    /// 状态施加者与父对象共用同一身份映射，保留实例和计时器。
    fn map_sources(&mut self, map: impl Fn([u16; 2]) -> Option<[u16; 2]>) {
        for v in self.slots.iter_mut().flat_map(|s| &mut s.instances) {
            v.source.identity = v.source.identity.and_then(&map);
            v.source.parent = v.source.parent.and_then(&map);
        }
    }
}

impl CharacterRuntime {
    /// 529320 收回本状态持有的声组，碎冰和石化破碎各有独立结束音。
    fn end_status(&mut self, kind: ActiveStatus) {
        self.end_status_action(kind);
        if let Some((_, group)) = kind.sound_group() {
            self.resources
                .outputs
                .push(super::runtime_resources::ActionOutput::StopSoundGroup(
                    group,
                ));
        }
        self.resources.play("CONDITION_REMOVE");
        match kind {
            ActiveStatus::Freeze => self.resources.play("FROZEN_DIE"),
            ActiveStatus::Stone => self.resources.play("STONE_DIE"),
            _ => {}
        }
    }
    /// 公共状态查询，避免调用者直接依赖容器布局。
    pub fn has_active_status(&self, kind: ActiveStatus) -> bool {
        self.resources.statuses.has(kind)
    }

    /// 58EBAC 取参数后直接安装。控制端只同步成功建立的装备异常，接收端沿用 0E。
    pub fn apply_registered_status(
        &mut self,
        kind: ActiveStatus,
        level: i32,
        duration: Option<i32>,
        source: ActiveStatusSource,
    ) -> Result<bool> {
        if !IsMyControlObject(self) || self.hp.dead {
            return Ok(false);
        }
        let Some(slot) = self.resources.statuses.registered_status(
            kind, level, duration, self.queue.object_flags, kind.resistance(&self.attributes)?,
            || self.damage.random_value(),
        ) else {
            return Ok(false);
        };
        let target = self.network_identity.context("missing equipment status target")?;
        if !self.set_active_status(kind, slot.level, slot.duration, &slot.parameters, source)? {
            return Ok(false);
        }
        self.resources.statuses.outgoing.push(source.packet(target, &slot));
        Ok(true)
    }

    /// +424 命中尝试，只有控制端计算概率和等级差。
    pub fn try_active_status(
        &mut self,
        slot: &AttackActiveStatus,
        source: ActiveStatusSource,
    ) -> Result<bool> {
        if !IsMyControlObject(self) || self.hp.dead || slot.is_empty() || slot.level <= 0 {
            return Ok(false);
        }
        let kind = ActiveStatus::from_id(slot.status)?;
        let delta = self
            .resources
            .statuses
            .level_delta(slot.level, source, self.level);
        let t = &self.resources.statuses.table;
        let chance = kind.probability(t, slot.probability, delta, &self.attributes)?;
        if chance * 100. <= (self.damage.random_value() % 10000) as f64 {
            return Ok(false);
        }
        sendSetActiveStatusPacket(self, slot, source)
    }
    /// +428 先应用控制端对象，再输出 0E。脚本整数保留全宽，短整数只在报文边界截取。
    pub fn request_active_status(
        &mut self,
        slot: &AttackActiveStatus,
        source: ActiveStatusSource,
    ) -> Result<bool> {
        // 6C12F0 的等级零解除在死亡离场仍走4BF9E0；+42C拒绝新异常不应截走原0E解除通知。
        if !IsMyControlObject(self) || self.hp.dead && slot.level > 0 && slot.duration > 0 {
            return Ok(false);
        }
        let target = self
            .network_identity
            .context("active status target missing")?;
        let kind = ActiveStatus::from_id(slot.status)?;
        // 4BFADF 在直接请求和概率成功后共用。远端拿到的是换算后的字段。
        let mut slot = slot.clone();
        source.adjust_request(kind, &mut slot);
        if slot.level > 0 && slot.duration > 0 {
            kind.adjust(
                &self.resources.statuses.table,
                self.resources
                    .statuses
                    .level_delta(slot.level, source, self.level),
                &mut slot,
            );
        }
        ensure!(
            slot.parameters.len() <= usize::from(u8::MAX),
            "too many active status parameters"
        );
        let level = if slot.duration <= 0 {
            0
        } else {
            slot.level.max(0)
        };
        let changed =
            self.set_active_status(kind, level, slot.duration, &slot.parameters, source)?;
        // 4BF9E0 在 +42C 返回后无条件写 0E；已解除或未改变的槽仍是一份正式请求。
        slot.level = level;
        self.resources.statuses.outgoing.push(source.packet(target, &slot));
        Ok(changed)
    }
    /// 943F99 不重复概率判定、抗性、等级修正或发送。校验时不改动角色。
    pub fn receive_active_status(
        &mut self,
        p: &ActiveStatusPacket,
        source: ActiveStatusSource,
    ) -> Result<bool> {
        ensure!(
            !self.controlling && self.network_identity == Some(p.target),
            "active status ownership mismatch"
        );
        self.install_status_packet(p,source)
    }
    /// 943F99 在调用者完成发送权检查后只安装已结算的参数，不再抽签或发包。
    pub(crate) fn install_status_packet(&mut self, p:&ActiveStatusPacket, source:ActiveStatusSource)->Result<bool> {
        ensure!(self.network_identity == Some(p.target), "active status target mismatch");
        ensure!(
            p.source == source.identity
                && p.parent.or(p.source) == source.parent.or(source.identity),
            "active status source mismatch"
        );
        self.set_active_status(
            ActiveStatus::from_id(p.status.into())?,
            p.level.into(),
            p.duration.into(),
            &p.parameters
                .iter()
                .copied()
                .map(i32::from)
                .collect::<Vec<_>>(),
            source,
        )
    }
    /// 4C4000 → 5250C0，等级非正解除整个槽，进入前检查原专有参数最低数量。
    pub fn set_active_status(
        &mut self,
        kind: ActiveStatus,
        level: i32,
        duration: i32,
        parameters: &[i32],
        source: ActiveStatusSource,
    ) -> Result<bool> {
        use ActiveStatus::*;
        if self.hp.dead && level > 0 {
            return Ok(false);
        }
        let now = self.resources.now_ms;
        if level > 0 && duration > 0 && !self.supports_status_action(kind) {
            return Ok(false);
        }
        let states = &mut self.resources.statuses;
        // 4C4118 专门结束旧的破甲记录，再交给原来的槽。
        if kind == ArmorBreak
            && level > 0
            && duration > 0
            && states.has(kind)
            && !parameters.is_empty()
        {
            let slot = std::mem::take(&mut states.slots[kind as usize]);
            states.visuals.end(kind, now, slot.instances.first());
            self.end_status(kind);
        }
        let states = &mut self.resources.statuses;
        let changed = if level <= 0 || duration <= 0 {
            if !states.has(kind) {
                return Ok(false);
            }
            let slot = std::mem::take(&mut states.slots[kind as usize]);
            states.visuals.end(kind, now, slot.instances.first());
            self.end_status(kind);
            true
        } else {
            ensure!(
                parameters.len() >= kind.parameter_count(),
                "missing {kind:?} parameters"
            );
            if (kind == Stun && states.has(Sleep)) || (kind == Sleep && states.has(Stun)) {
                return Ok(false);
            }
            // D40B84 +17C → 5A7B40。0E 保留原时长，在本机和副本入槽时各自折算一次。
            let duration = if self.resources.worn_ids[17] == 22053 && matches!(kind, Stun | Sleep | Confuse) {
                truncate_i32(f64::from(duration)*f64::from(0.85_f32))
            } else if self.resources.worn_ids[17] == 22076 && kind == Poison {
                duration / 2
            } else { duration };
            let entry = StatusInstance::new(kind, level, duration, source, now, parameters);
            let first = !states.has(kind);
            let added = states.slots[kind as usize].start(kind, entry);
            if added {
                if first {states.entered|=1<<(kind as u8);}
                states.visuals.start(kind, now, first);
            }
            if first && added {
                if matches!(kind, Freeze | Stone | Stun) {
                    states.shake_inputs = 0;
                }
                if kind == Sleep {
                    states.slots[kind as usize].waiting_at = Some(now);
                }
                if let Some(tag) = kind.sound() {
                    self.resources.play(tag);
                }
                if let Some((tag, group)) = kind.sound_group() {
                    self.resources.outputs.push(
                        super::runtime_resources::ActionOutput::StatusLoop(tag.into(), group),
                    );
                }
            }
            added
        };
        if changed {
            if level > 0
                && duration > 0
                && matches!(kind, WeaponBreak | ArmorBreak)
                && IsMyControlObject(self)
                && self.queue.object_flags & 0x111 == 0x111
            {
                self.request_status_wear(kind, parameters[0]);
            }
            self.refresh_active_statuses()?;
        }
        Ok(changed)
    }
    /// 4BAA90 对所有仍生效的状态逐槽执行结束，控制端需要同步时走原请求。
    pub fn clear_active_statuses(&mut self, notify: bool) -> Result<()> {
        for kind in ActiveStatus::ALL {
            if IsValidActiveStatus(self, kind) {
                ReleaseActiveStatus(self, kind, notify)?;
            }
        }
        Ok(())
    }
    /// 4EC6E0 → 4BAA90 逐槽结束，再撤销旧场景的碎片、挣脱和未投递的攻击。
    pub(crate) fn end_floor_statuses(&mut self) -> Result<()> {
        self.clear_active_statuses(false)?;
        let states = &mut self.resources.statuses;
        states.entered = 0;
        states.visuals = Default::default();
        states.attacks.clear();
        states.direct_requests.clear();
        states.outgoing.clear();
        states.outgoing_shakes.clear();
        states.feedback.clear();
        states.numbers.clear();
        states.shake_inputs = 0;
        states.set_object_shake(false);
        Ok(())
    }
    /// 单槽解除与原等级零的请求完全共用结束入口。
    pub fn remove_active_status(&mut self, kind: ActiveStatus, notify: bool) -> Result<bool> {
        if notify {
            sendSetActiveStatusPacket(
                self,
                &AttackActiveStatus {
                    status: kind as i32,
                    ..Default::default()
                },
                Default::default(),
            )
        } else {
            self.set_active_status(kind, 0, 0, &[], Default::default())
        }
    }
    /// 原 525F40 改写属性后经 +36C 统一刷新，动作由 +2A0 请求和接收入口负责。
    fn refresh_active_statuses(&mut self) -> Result<()> {
        self.refresh_base_attributes()?;
        self.movement.direction_request_blocked = IsValidActiveStatus(self, ActiveStatus::Hold);
        Ok(())
    }
}
