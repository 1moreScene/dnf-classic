//! 当前 HP 的公共存储生命周期；最大 HP 始终读取属性所有者，不缓存脚本值。
use anyhow::Result;
use dnf_protocol::peer::HpPacket;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct HpState {
    pub value: i32,
    pub dead: bool,
    /// 4EF58C、4EF5CB → B19F80。仅决斗场按席位维护钳制前的累计 HP 减少量。
    #[serde(skip)]
    pub pvp_decrease: Option<u32>,
    /// 原 +1E78：-1 表示没有等待同步的修改。
    pub synchronization_started_ms: i32,
}
pub trait HpEnvironment {
    /// 原 +244/7A6D60；钳制溢出时原函数再次读取。
    fn maximum_hp(&mut self) -> i32;
    /// 原 4C3A30 在钳制前计算的减少量；此处只通知，不发起第二次 HP 写入。
    fn hp_decreased(&mut self, amount: i32);
    /// 原死亡标记由独立字段维护；正数 HP 写入不会自动复活。
    fn became_dead(&mut self);
    /// 原 23 个装备槽在 HP 改变后读取旧值、新值及其差，按顺序消费。
    fn hp_changed(&mut self, old: i32, new: i32);
}

/// 5D7EA0 和 5D81FC。附着期间首次致死后锁在一点，解附时由目标的控制席重提零值。
#[derive(Clone, Copy, Default)]
pub(crate) struct DeferredDeath {
    pub(crate) pending: bool,
}

impl DeferredDeath {
    /// 已锁定时连恢复请求也保持一点，未到致死值的请求原样通过。
    pub(crate) fn intercept(&mut self, value: i32) -> i32 {
        self.pending |= value <= 0;
        if self.pending { 1 } else { value }
    }
}

/// 4BE099…4BE0D5 在钳制前同时比较负请求值与最大生命的 30%，普通角色与怪物共用。
pub fn fatal_overkill(previous: i32, requested: i32, maximum: i32) -> bool {
    requested < 0
        && f64::from(previous.wrapping_sub(requested) as f32)
            >= f64::from(maximum) * f64::from(0.3_f32)
}

/// 原控制端请求与实际赋值为两个入口；发送仍由对象所在场景的传输消费者完成。
pub trait HpRequestEnvironment: HpEnvironment {
    /// 原 4A8E70 控制权门，先于死亡和当前 HP 查询。
    fn controlling(&mut self) -> bool;
    /// 原 actor+2124 的独立门，不能用死亡标记代替。
    fn overkill_protection_eligible(&mut self) -> bool;
    /// 原 4C4A00(1) 及来源对象事件，由角色/场景所有者消费。
    fn fatal_overkill(&mut self);
    /// 原对象时钟 BC3B90，而不是墙上时间或最后一次命中时钟。
    fn elapsed_ms(&mut self) -> i32;
    /// 原场景分配的 network/object 两段标识。
    fn identity(&mut self) -> [u16; 2];
    /// 原包类型 0x0C 在实际 HP 赋值前提交。
    fn synchronize_hp(&mut self, packet: HpPacket);
}
impl HpState {
    /// A158 7A6D50 只取受体当前值，保留构造时的负一状态。
    #[allow(non_snake_case)]
    pub(crate) fn getHp(&self) -> i32 {
        self.value
    }

    /// A159 7A6D30 恢复数值不会清除死亡位，由复活流程单独解除。
    #[allow(non_snake_case)]
    pub(crate) fn isDead(&self) -> bool {
        self.dead
    }

    /// 原 7A5180 将当前 HP/MP 置为负一；4C0570 的死亡标记零、同步标记负一。
    pub fn new() -> Self {
        Self {
            value: -1,
            dead: false,
            pvp_decrease: None,
            synchronization_started_ms: -1,
        }
    }
    /// 原 4C3A30 的基础角色存储分支；效果修改在上层入口完成后传入，不混入伤害计算。
    pub fn assign(
        &mut self,
        requested: i32,
        reset_synchronization: bool,
        environment: &mut impl HpEnvironment,
    ) {
        let old = self.getHp();
        let decrease = old.wrapping_sub(requested);
        let mut value = requested.max(0);
        if environment.maximum_hp() < value {
            value = environment.maximum_hp();
        }
        self.value = value;
        if value < 1 && !self.isDead() {
            self.dead = true;
            environment.became_dead();
        }
        if reset_synchronization {
            self.synchronization_started_ms = -1;
        }
        if decrease > 0 {
            if let Some(total) = &mut self.pvp_decrease {
                *total = total.wrapping_add(decrease as u32);
            }
            environment.hp_decreased(decrease);
        }
        if old != value {
            environment.hp_changed(old, value);
        }
    }
    /// 原 4BE060：仅控制端、非死亡对象可请求修改；致死立即发送，正值延迟合并。
    pub fn request(
        &mut self,
        requested: i32,
        immediate: bool,
        environment: &mut impl HpRequestEnvironment,
    ) -> bool {
        if !self.submit_request(requested, immediate, environment) {
            return false;
        }
        self.assign(requested, false, environment);
        true
    }

    /// 4BE060…4BE21D 的控制权、过量伤害与同步。0Ch 写原请求，+410 的受体附加尚未改写数值。
    pub(super) fn submit_request(
        &mut self,
        requested: i32,
        immediate: bool,
        environment: &mut impl HpRequestEnvironment,
    ) -> bool {
        if !environment.controlling() || self.isDead() {
            return false;
        }
        let current = self.getHp();
        let decrease = current.wrapping_sub(requested);
        if requested < 0
            && fatal_overkill(current, requested, environment.maximum_hp())
            && environment.overkill_protection_eligible()
        {
            environment.fatal_overkill();
        }
        if !immediate && requested > 0 {
            if current != requested && self.synchronization_started_ms == -1 {
                self.synchronization_started_ms = environment.elapsed_ms();
            }
        } else {
            let identity = environment.identity();
            environment.synchronize_hp(HpPacket {
                identity,
                requested,
                decrease,
            });
            self.synchronization_started_ms = -1;
        }
        true
    }
    /// 原 4CBD70：超过一千毫秒才刷新；等于边界时保持等待，已死亡请求仍受原控制门限制。
    pub fn flush(&mut self, environment: &mut impl HpRequestEnvironment) -> bool {
        if self.synchronization_started_ms != -1
            && self.synchronization_started_ms.wrapping_add(1000) < environment.elapsed_ms()
        {
            return self.request(self.getHp(), true, environment);
        }
        false
    }
    /// 4BFD60 的属性重算末尾仅处理超过上限的 HP；增加上限不会治疗。
    pub fn attributes_changed(&mut self, environment: &mut impl HpEnvironment) {
        if self.getHp() > environment.maximum_hp() {
            self.assign(self.getHp(), true, environment);
        }
    }
    /// 原初始化的明确回满入口；普通正数写入和属性重算都不能代替初始化。
    pub fn initialize(&mut self, environment: &mut impl HpEnvironment) {
        *self = Self::new();
        let maximum = environment.maximum_hp();
        self.assign(maximum, true, environment);
    }
}
impl Default for HpState {
    /// 默认只建立原构造未初始化值，不虚构角色最大 HP。
    fn default() -> Self {
        Self::new()
    }
}

/// 基础属性上下文；通知保留为有序输出，后续效果/装备所有者可实现同一公共接口。
pub struct CharacterHpEnvironment<'a> {
    pub attributes: &'a super::attributes::CharacterAttributes,
    pub outputs: &'a mut Vec<HpOutput>,
}
#[derive(Clone, Debug, Serialize)]
pub enum HpOutput {
    Decreased(i32),
    Dead,
    Changed { old: i32, new: i32 },
    Synchronize(HpPacket),
    FatalOverkill,
}

/// 场景提供实际身份和对象时钟，公共 HP 所有者只负责原请求次序。
pub struct CharacterHpRequestEnvironment<'a> {
    pub base: CharacterHpEnvironment<'a>,
    pub controlling: bool,
    pub identity: [u16; 2],
    pub elapsed_ms: i32,
    pub overkill_protection_eligible: bool,
}
impl HpEnvironment for CharacterHpRequestEnvironment<'_> {
    /// 复用同一个实时最大 HP getter。
    fn maximum_hp(&mut self) -> i32 {
        self.base.maximum_hp()
    }
    /// 复用钳制前减少量的公共通知。
    fn hp_decreased(&mut self, amount: i32) {
        self.base.hp_decreased(amount);
    }
    /// 复用死亡标记通知。
    fn became_dead(&mut self) {
        self.base.became_dead();
    }
    /// 复用装备 HP 变化的有序输出。
    fn hp_changed(&mut self, old: i32, new: i32) {
        self.base.hp_changed(old, new);
    }
}
impl HpRequestEnvironment for CharacterHpRequestEnvironment<'_> {
    /// 场景分配的控制权，远端不能自行请求扣血。
    fn controlling(&mut self) -> bool {
        self.controlling
    }
    /// 原独立 +2124 门。
    fn overkill_protection_eligible(&mut self) -> bool {
        self.overkill_protection_eligible
    }
    /// 后续场景消费者接收来源归属事件。
    fn fatal_overkill(&mut self) {
        self.base.outputs.push(HpOutput::FatalOverkill);
    }
    /// 同一对象时钟供正值同步合并使用。
    fn elapsed_ms(&mut self) -> i32 {
        self.elapsed_ms
    }
    /// 身份只能由场景提供。
    fn identity(&mut self) -> [u16; 2] {
        self.identity
    }
    /// 先输出原通知，再由请求入口调用实际赋值。
    fn synchronize_hp(&mut self, packet: HpPacket) {
        self.base.outputs.push(HpOutput::Synchronize(packet));
    }
}
impl HpEnvironment for CharacterHpEnvironment<'_> {
    /// 初始化确保最大 HP 标签存在，查询不另存最大 HP 副本。
    fn maximum_hp(&mut self) -> i32 {
        self.attributes
            .integer("[hp max]")
            .expect("initialized HP attribute")
    }
    /// 记录原公共减少通知，不据此重复扣血。
    fn hp_decreased(&mut self, amount: i32) {
        self.outputs.push(HpOutput::Decreased(amount));
    }
    /// 只输出已发生的死亡标记变化；死亡动作由其状态机制负责。
    fn became_dead(&mut self) {
        self.outputs.push(HpOutput::Dead);
    }
    /// 保留前后值供真实消费者使用，不把输出当作网络发送。
    fn hp_changed(&mut self, old: i32, new: i32) {
        self.outputs.push(HpOutput::Changed { old, new });
    }
}

/// 基础角色的 HP 初始化共用同一属性 getter。
pub fn initial_hp(attributes: &super::attributes::CharacterAttributes) -> Result<HpState> {
    attributes.get("[hp max]")?;
    let mut hp = HpState::new();
    hp.initialize(&mut CharacterHpEnvironment {
        attributes,
        outputs: &mut Vec::new(),
    });
    Ok(hp)
}
