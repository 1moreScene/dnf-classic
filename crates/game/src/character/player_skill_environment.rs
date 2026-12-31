//! 本地玩家技能所有者；技能消耗、冷却与输入继续调用公共消费者，输出由传输和界面接入。
use crate::global::object::getJob;
use super::{
    input::CharacterInputBindings,
    movement::MovementDirection,
    skill_use::{
        SkillItemStack, SkillUseEnvironment, SkillUseFailure, SkillUseNotification, SkillUseState,
    },
};
use crate::{
    combat::mp::MpEnvironment,
    input::KeyBinding,
    skill::{
        CNRDSkill, SkillModifierChain, SkillOwner,
        input::{SkillInputEnvironment, SkillShortcutBank},
    },
};
use anyhow::{Context, Result};
use dnf_protocol::{
    inventory::{Item, Material},
    peer::MpPacket,
};

/// 486370 以主背包槽号升序定位第一堆。只在本机控制端构建，事务成功前不改库存通知快照。
#[derive(Default)]
pub struct SkillInventory {
    slots: Vec<Material>,
    blocked: bool,
    request: Option<Vec<Material>>,
}

impl SkillInventory {
    /// 入城和背包通知时同步主背包，保留地下城在途标记和已经提交的请求。
    pub fn sync_items(&mut self, bag: &dnf_protocol::inventory::CNRDInventory) {
        self.slots.clear();
        for item in bag.spaces.get(&0).into_iter().flat_map(|main| main.values()) {
            self.observe(item);
        }
    }

    /// 与装备材料检查共用本次遍历，在途期间仍能区分缺料与提交失败。
    pub fn refresh(&mut self, blocked: bool) {
        self.slots.clear();
        self.blocked = blocked;
    }

    /// 只留查询需要的三项。向量复用上帧容量，不复制物品附加资料。
    pub fn observe(&mut self, item: &Item) {
        self.slots.push(Material {
            slot: item.slot,
            id: item.id,
            amount: item.additional,
        });
    }

    /// 4ED602 和 6E2DF6 均执行 486370。每次只按当前主背包和物品编号选最小槽，忽略起手选择的槽。
    pub(crate) fn throw_slot(&self, id: u32) -> Option<(dnf_protocol::avatar::Cell, u32)> {
        self.slots.iter().filter(|s| s.id == id && s.amount > 0)
            .min_by_key(|s| s.slot).map(|s| (dnf_protocol::avatar::Cell { slot: s.slot, id }, s.amount))
    }

    /// 有材料需求时，快捷栏预览和实际提交都要等待上一笔背包事务结束。
    pub(crate) fn can_submit(&self) -> bool {
        !self.blocked && self.request.is_none()
    }

    /// 487D50 在提交前再次校验整批槽位，重号行不能构造频道拒绝的重复槽。
    fn consume(&mut self, stacks: &[(i32, u32)]) -> bool {
        if !self.can_submit() || stacks.is_empty() {
            return false;
        }
        let mut rows = Vec::with_capacity(stacks.len());
        for &(slot, amount) in stacks {
            let Some(item) = self.slots.iter().find(|item| i32::from(item.slot) == slot) else {
                return false;
            };
            if amount == 0
                || amount > item.amount
                || rows.iter().any(|r: &Material| i32::from(r.slot) == slot)
            {
                return false;
            }
            rows.push(Material {
                slot: item.slot,
                id: item.id,
                amount,
            });
        }
        self.request = Some(rows);
        true
    }

    /// 控制端取走一次请求，由已有 DELETE_ITEM 工作者处理。
    pub fn take_request(&mut self) -> Option<Vec<Material>> {
        self.request.take()
    }
}

/// 4DB130、4E2470 的角色绘制偏移。独立于受击位移、镜头和对象坐标。
#[derive(Default)]
pub struct SkillFailureMotion {
    timer: crate::timer::CNTimer,
    pub x: i32,
}

impl SkillFailureMotion {
    /// 4DB15F 的 12Ch 为失败反馈期限。AI 在调用方跳过，重复失败不重启。
    fn start(&mut self, now: i32) {
        const DURATION_MS: i32 = 300;
        if !self.timer.IsEnable() {
            self.timer.SetEnable(true);
            self.timer.Reset();
            self.timer.Start(DURATION_MS, 0, now);
        }
    }

    /// 计时中再次失败不会重启。4A2510 在峰值恰为二时不写入新偏移。
    pub fn update(&mut self, now: i32) -> Result<()> {
        if !self.timer.IsEnable() {
            return Ok(());
        }
        if self.timer.IsTime(now) {
            self.x = 0;
            self.timer.SetEnable(false);
            return Ok(());
        }
        let elapsed = self.timer.Get(now);
        let half = 0x25; // 4E24A8 的独立参数。
        let phase = crate::animation::triangle_phase(elapsed as u32 as u64, half)?;
        match 2 * phase / half {
            0 => self.x = -2,
            1 => self.x = 2,
            _ => {}
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub enum PlayerSkillOutput {
    Mp(MpPacket),
    Used(SkillUseNotification),
    Failed(SkillUseFailure),
    Alert,
    CoolTimeFailure,
    ResourceFailure,
    MpGuide,
    OutOfRange([u16; 2]),
    SummonNotice(i32),
    Channel(dnf_protocol::skill::UseSkill),
}
pub struct PlayerSkillEnvironment {
    pub now_ms: i32,
    pub actor_elapsed_ms: i32,
    pub limit_control_start: Option<i32>,
    /// 4BF220 的 +21A0 与沉默计时无关，只用于 MP 请求和实际写入。
    pub(crate) mp_protection_start: Option<i32>,
    /// 场景注册的两段原对象标识，未注册时不能发送 MP 通知。
    pub network_identity: Option<[u16; 2]>,
    pub maximum_mp: i32,
    pub job: i32,
    pub controlling: bool,
    pub dead: bool,
    pub input_direction: MovementDirection,
    pub facing: MovementDirection,
    pub bindings: CharacterInputBindings,
    pub modifier: SkillModifierChain,
    pub weapon_multipliers: [f32; 4],
    /// 761B00 当前取消窗口的目标表与 MP 减少百分比。仅当次求值，保留原有技能倍率。
    pub(crate) cancel_mp: Option<(&'static [(i32, i32)], i32)>,
    pub skill_mp_multiplier: f32,
    pub cool_time_multiplier: f32,
    pub skill_maximum_levels: std::collections::BTreeMap<i32, i32>,
    /// 7350B0 按直接来源和模板计数，包含已登记但尚未交付怪物的召唤阵。
    pub summon_counts: std::collections::BTreeMap<i32, i32>,
    pub(crate) summoner: crate::jobs::mage::summoner::Conditions,
    pub consumed_mp: i32,
    pub inventory: SkillInventory,
    pub failure_motion: SkillFailureMotion,
    /// B081A0 模式十的场景资料 +27C，普通副本没有此替换。
    pub tower_cube: bool,
    pub tower_consumables_only:Option<bool>,
    pub channel_seed: u32,
    pub outputs: Vec<PlayerSkillOutput>,
}
impl PlayerSkillEnvironment {
    /// 建立已求值的所有者参数引用，技能本身不能假定当前武器倍率。
    pub fn owner(&mut self) -> SkillOwner<'_> {
        SkillOwner {
            skill_mp_multiplier: self.skill_mp_multiplier,
            weapon_multipliers: self.weapon_multipliers,
            cool_time_multiplier: self.cool_time_multiplier,
            modifier: &mut self.modifier,
        }
    }
    /// 接收路径与界面消费者取得实际通知；发送成功不在此提前替代状态应用。
    pub fn drain_outputs(&mut self) -> Vec<PlayerSkillOutput> {
        std::mem::take(&mut self.outputs)
    }
}
impl crate::skill::SkillValueModifier for PlayerSkillEnvironment {
    /// 技能参数查询复用同一个所有者的完整修正链，不另建中性参数副本。
    fn modify(
        &mut self,
        value: i32,
        index: i32,
        source: crate::skill::SkillDataSource,
        skill: i32,
    ) -> i32 {
        self.modifier.modify(value, index, source, skill)
    }
}
impl MpEnvironment for PlayerSkillEnvironment {
    /// 保留当前角色控制权。
    fn is_controlled(&mut self) -> bool {
        self.controlling
    }
    /// 死亡门由实际角色状态提供。
    fn is_dead(&mut self) -> bool {
        self.dead
    }
    /// 最大 MP 来自角色属性。
    fn getMpMax(&mut self) -> i32 {
        self.maximum_mp
    }
    /// BC3B60 检查受体的 MP 减少保护是否已启动。
    fn decrease_timer_active(&mut self) -> bool {
        self.mp_protection_start.is_some()
    }
    /// BC3B90 读取角色时钟经过量，4BF320 再与 +21C8 比较。
    fn decrease_timer_elapsed_ms(&mut self) -> i32 {
        self.mp_protection_start.map_or(0, |start| self.now_ms.wrapping_sub(start))
    }
    /// 保存真实对象毫秒时钟。
    fn actor_elapsed_ms(&mut self) -> i32 {
        self.actor_elapsed_ms
    }
    /// 网络/本地接收层消费同一实际 MP 通知。
    fn send_mp(&mut self, value: i32) -> Result<()> {
        let identity = self
            .network_identity
            .context("MP request actor is not registered in scene")?;
        self.outputs
            .push(PlayerSkillOutput::Mp(MpPacket { identity, value }));
        Ok(())
    }
}
impl SkillUseEnvironment for PlayerSkillEnvironment {
    /// 基础动作验证采用普通 PvE 所有者，不开启联赛声明限制。
    fn league_restrictions_apply(&mut self) -> bool {
        false
    }
    /// 562450 的 AI 修正表在 APC 实例上存在，空表也代表角色由 AI 控制。
    fn is_ai(&mut self) -> bool {
        crate::global::object::IsAiCharacter(self)
    }
    /// 模式来自同一公共技能修正上下文。
    fn game_mode(&mut self) -> i32 {
        crate::global::stage::GetCurrentModuleType(&self.modifier)
    }
    /// 当前环境没有模式四子场景。
    fn mode_four_submode(&mut self) -> i32 {
        0
    }
    /// 控制端持有的 APC 不属于玩家背包。
    fn is_local_player(&mut self) -> bool {
        self.modifier.ai.is_none()
    }
    /// 职业编号由构造者读取所属 CHR 后提供。
    fn job(&mut self) -> i32 {
        getJob(self)
    }
    /// 查询真正技能实例的冷却截止时刻。
    fn is_in_cool_time(&mut self, skill: &CNRDSkill) -> bool {
        skill.isInCoolTime(self.now_ms)
    }
    /// MP 检查和实际扣除分别进入同一数值消费者。
    fn mp_cost(&mut self, skill: &CNRDSkill) -> Result<i32> {
        let reduction = self.cancel_mp.and_then(|(targets, percent)| {
            targets.iter().any(|&(id, _)| id == skill.index).then_some(percent)
        });
        skill.getSpendMp(-1, Some(&mut self.owner()), reduction)
    }
    /// 4EEC60 查询 4DD390 启动的 +30A0，不能把它合并进 MP 保护。
    fn item_timer_started(&mut self) -> bool {
        self.limit_control_start.is_some()
    }
    /// 未开启计时器时不把绝对时钟冒充已用时间。
    fn item_timer_elapsed_ms(&mut self) -> i32 {
        self.limit_control_start
            .map_or(0, |start| self.now_ms.wrapping_sub(start))
    }
    /// 从真实 SKL 参数求值物品需求，上挑原声明为空。
    fn item_requirements(&mut self, skill: &CNRDSkill) -> Result<Vec<(i32, i32)>> {
        let maximum = *self
            .skill_maximum_levels
            .get(&skill.index)
            .context("skill maximum level missing")?;
        skill.consume_items(skill.level, maximum, Some(&mut self.modifier))
    }
    /// B081A0 仅在模式十且场景字段为一时替换无色小晶块。
    fn resolve_item(&mut self, item: i32) -> Result<i32> {
        Ok(
            if self.game_mode() == 10 && self.tower_cube && item == 0xbdd {
                0x1973
            } else {
                item
            },
        )
    }
    /// 486370 按已解析的编号取得首个匹配槽。
    fn find_item(&mut self, item: i32) -> Option<SkillItemStack> {
        self.inventory
            .slots
            .iter()
            .filter(|v| v.id == item as u32 && (item != 0 || v.slot == 0))
            .min_by_key(|v| v.slot)
            .map(|v| SkillItemStack {
                slot: v.slot.into(),
                quantity: v.amount,
            })
    }
    /// 487D50(...,2) 仅提交一次；在途或槽位校验失败按原提示退出。
    fn consume_item_stacks(&mut self, stacks: &[(i32, u32)]) -> Result<bool> {
        Ok(self.inventory.consume(stacks))
    }
    /// 失败类型交 UI 输出，不在执行器里补造本地化文本。
    fn show_failure_message(&mut self, failure: SkillUseFailure) {
        self.outputs.push(PlayerSkillOutput::Failed(failure));
    }
    /// 统一警告音请求。
    fn play_alert(&mut self) {
        self.outputs.push(PlayerSkillOutput::Alert);
    }
    /// 保留冷却失败反馈。
    fn signal_cool_time_failure(&mut self) {
        self.outputs.push(PlayerSkillOutput::CoolTimeFailure);
    }
    /// 保留 MP 或物品失败反馈。
    fn signal_mp_or_item_failure(&mut self) {
        self.outputs.push(PlayerSkillOutput::ResourceFailure);
    }
    /// 本环境没有低 MP 引导对象，沿用原不显示分支。
    fn low_mp_guide_stage(&mut self) -> i32 {
        -1
    }
    /// 保留显式引导通知接口。
    fn show_low_mp_guide(&mut self) {
        self.outputs.push(PlayerSkillOutput::MpGuide);
    }
    /// 4DB130 在角色更新之后启动，下一次 4EE742 才写入绘制偏移。
    fn startCantUseSkillWarning(&mut self) {
        if !self.is_ai() {
            self.failure_motion.start(self.now_ms);
        }
    }
    /// 非 AI 的 MP 消耗统计保存真实扣除值。
    fn record_mp_consumption(&mut self, cost: i32) {
        self.consumed_mp = self.consumed_mp.wrapping_add(cost);
    }
    /// 当前无技能使用观察者，后续装备及附加效果在自身容器注册。
    fn skill_use_event(
        &mut self,
        _slot: usize,
        _skill: i32,
        _level: i32,
        _state: &mut SkillUseState,
    ) {
    }
    /// 保留真实公共使用入口发出的最终等级、MP 和标志。
    fn send_skill_use(&mut self, notification: SkillUseNotification) -> Result<()> {
        self.outputs.push(PlayerSkillOutput::Used(notification));
        Ok(())
    }
    /// 发送及日志分别调用共同冷却求值，不能缓存第一次结果。
    fn local_skill_cool_time(&mut self, skill: &CNRDSkill) -> Result<i32> {
        skill.getCoolTime(-1, &mut self.owner())
    }
    /// BD3C60 的返回值是十五位随机数，原接口名保留供机器码探针比较。
    fn channel_time(&mut self) -> i32 {
        crate::random::next_15_bits(&mut self.channel_seed)
    }
    /// 频道正文与对等技能通知分别保存，交各自传输消费者处理。
    fn send_channel_skill_use(&mut self, skill: u8, cool_time: u16, time: u16) -> Result<()> {
        self.outputs
            .push(PlayerSkillOutput::Channel(dnf_protocol::skill::UseSkill {
                skill,
                cool_time,
                random: time,
            }));
        Ok(())
    }
    /// 完整数值已由共同消费者求值，基础环境没有额外日志订阅者。
    fn trace_channel_skill_use(&mut self, _skill: i32, _cool_time: i32) {}
}
impl SkillInputEnvironment for PlayerSkillEnvironment {
    /// 当前管理器的玩家所有者存在。
    fn owner_present(&self) -> bool {
        true
    }
    /// 中性方向转换读取同一共享输入。
    fn owner_input_direction(&mut self) -> MovementDirection {
        self.input_direction
    }
    /// 当前真实水平朝向。
    fn owner_facing(&mut self) -> Result<MovementDirection> {
        Ok(self.facing)
    }
    /// 技能管理器根据实际所有者选择快捷栏。
    fn owner_is_ai(&mut self) -> bool {
        crate::global::object::IsAiCharacter(self)
    }
    /// 在公共匹配入口返回触摸发动键，供原技能的持续按住逻辑使用。
    fn context_binding(&mut self, index: i32) -> Option<KeyBinding> {
        self.bindings.take_context_binding(index)
    }
    /// 逻辑键对应角色共同绑定，不把扫描码当作逻辑键。
    fn binding(&mut self, key: i32) -> Result<KeyBinding> {
        self.bindings
            .keys
            .get(&key)
            .cloned()
            .context("skill logical binding missing")
    }
    /// 与 HUD 共用原两排设置。玩家环境不读取 AI 的 FB5B50。
    fn shortcut_binding(&mut self, bank: SkillShortcutBank, index: usize) -> Result<KeyBinding> {
        let keys = &self.bindings.shortcuts;
        let row = match bank {
            SkillShortcutBank::Player => &keys[..6],
            SkillShortcutBank::Extended => &keys[6..],
            SkillShortcutBank::Ai if crate::global::object::IsAiCharacter(self) => &keys[..6],
            SkillShortcutBank::Ai => anyhow::bail!("AI binding on player"),
        };
        Ok(KeyBinding::keyboard(
            *row.get(index).context("invalid shortcut column")?,
        ))
    }
}
