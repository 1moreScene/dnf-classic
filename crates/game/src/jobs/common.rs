//! 4EE23D..4EE5F0 的公共技能输入、状态 14/15 和附加对象。
use dnf_pvf::equipment::change_status as stat;
use crate::character::runtime::skill_on::buff_category;
use crate::character::movement_control::RateSource;
use crate::global::animation::{GetAnimationFrameIndex, GetCurrentAnimation, IsEnd, ProcAnimation};
use crate::global::attack::GetAttackType;
use crate::global::input::{IsDownKey, IsEnterCommand};
use crate::global::object::{GetDirection, GetState, IsMyControlObject, getJob};
use crate::global::skill::{
    GetCastTime, GetIntData, GetLevelData, GetSkill, GetSkillLevel,
};
use crate::global::state::AddSetStatePacketActiveObject;
use super::{
    basic::{self, BasicJob},
    mage::buffs::{self, Buffs},
    player::{PlayerCharacter, PlayerEffects},
    priest::exorcist_magic::is_chakra,
};
use crate::character::skill_use::SkillUseState;
use crate::{particle_scene::ParticleScene, passive_object::ObjectWorld};
use crate::{
    animation::CNRDAnimation,
    character::{
        StateRequest, StateRequestQueue,
        action_entry::{
            ActionEntryEnvironment, ActionEntryRequest, ActionMotion, CommonActionState,
        },
        actions::CommonActionControl,
        casting::Casting,
        movement::MovementDirection,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        skill_control::PlayerSkillControl,
        state::{CharacterState, PauseKind},
    },
    passive_object::EffectClip,
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::{Archive, equipment::ChangeStatus};
use std::collections::BTreeSet;
mod area;
mod buff;
mod linked;
mod throwing;
pub(super) mod quick_standing;
mod status;
pub(crate) use area::{AreaChange, TimedIcon, reduce_damage};

use super::constants::common as skill_id;
/// FCD974 依次查询远古记忆、跃翔和不屈意志。受身蹲伏由倒地状态另行查询。
const BUFFS: [i32; 3] = [skill_id::MAGICAL_ATTACK_UP, skill_id::JUMP_POWER_UP, skill_id::SUPER_ARMOR_ON_CAST];
pub(super) use skill_id::QUICK_STANDING as QUICK;
const ICON_SPACING: i32 = 30;
/// 5793D9 在三层开始动画入场之后播放，结束阶段不重播。
pub(crate) const ICON_SOUND: &str = "BUFF_ICON_SET";

/// 4DB8E0 读取施放端的计时、期限和剩余次数。仅保存本次绘制需要的字段。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CountedGauge {
    pub slot: i32,
    pub icon: i32,
    pub elapsed: i32,
    pub duration: i32,
    /// 4DB921 的 −1 省略次数底框及数字，0 与正数照常绘制。
    pub stock: i32,
    /// 4DBB86 的负值选择灰色图标和数字，否则表示亮框已过毫秒。
    pub highlight_ms: i32,
    /// 4DBC35 为真时亮框只淡出一次，否则按 4A2510 往返闪烁。
    pub fade: bool,
    pub red: bool,
}

impl PlayerCharacter {
    /// 各职业按 +6AC 的调用顺序提交零至多个槽。角色持有装填和次数，界面只在本帧读取。
    pub fn counted_gauges(&self) -> impl Iterator<Item = CountedGauge> + '_ {
        crate::global::effects::GetStrikerSkillUi(self).into_iter().chain(self.candy_gauge()).chain(self.ammunition_gauges()).chain(self.gseries_gauge()).chain(self.dryout_gauge()).chain(self.fighting_aura_gauge())
    }
}

pub struct Visual {
    /// 5AE985 保留浮点高度至屏幕投影之后，普通附加的整数偏移仍在 offset 内。
    pub projected_height: f64,
    pub alpha: Option<u8>,
    pub path: &'static str,
    pub animation: CNRDAnimation,
    pub icon: Option<i32>,
    pub offset: [i32; 3],
}

impl Visual {
    /// 5AE9A4 先用屏幕纵坐标减高度，再统一经 C5C294 向零截断，屏幕上边缘允许为负。
    pub fn projected_y(&self, y: i32) -> i32 {
        if self.projected_height == 0. { y } else {
            crate::numeric::truncate_i32(f64::from(y as f32) - self.projected_height)
        }
    }
}

/// 5B1FC2 持有起始和循环两份独立时钟，恢复结束时一同释放。
pub(crate) struct RecoveryVisual {
    pub icon: i32,
    pub layers: Option<TimedIcon>,
    pub initial: Visual,
    pub repeat: Visual,
    pub end: i32,
}

impl RecoveryVisual {
    /// 起始动画完成后的下一帧才推进循环层。
    fn current(&self) -> &Visual {
        if IsEnd(&self.initial.animation) {
            &self.repeat
        } else {
            &self.initial
        }
    }

    /// 5B2022..5B2063 剩余不足五百毫秒时只覆盖实例透明度。
    fn advance(&mut self, now: i32) -> Result<()> {
        let remaining = self.end.wrapping_sub(now);
        let layer = if IsEnd(&self.initial.animation) {
            &mut self.repeat
        } else {
            &mut self.initial
        };
        ProcAnimation(&mut layer.animation, now)?;
        layer.alpha = (remaining < 500).then(|| (remaining.max(0) * 255 / 500) as u8);
        Ok(())
    }
}

/// 4C5DB0 的 +30h 逐项写回整数伤害，按各自实现区分整数比例和单精度百分比常量。
#[derive(Clone, Copy)]
pub(crate) enum DamageReduction {
    Percent(i32),
    Berith(i32),
}

impl From<i32> for DamageReduction {
    /// 5CC270 的既有百分比减伤使用整数乘除。
    fn from(percent: i32) -> Self { Self::Percent(percent) }
}

impl DamageReduction {
    /// 886C30 先乘 D15FF4 指向的 0.01f，再乘当前伤害，按 C5C294 截断扣除值。
    pub(crate) fn apply(self, damage: i32) -> i32 {
        match self {
            Self::Percent(p) => reduce_damage(damage, p),
            Self::Berith(p) => damage.wrapping_sub(crate::numeric::truncate_i32(
                f64::from(p) * f64::from(0.01f32) * f64::from(damage)
            )),
        }
    }
}

pub(super) struct TimedEffect {
    pub(super) order: u64,
    /// 5B6429 只登记挂接当刻 CNChangeStatus 实际持有的属性行。
    status: Option<status::RegisteredChanges>,
    /// 578F40 按 +5C 类别限制数量。自身技能和外来效果也可能使用同一类别。
    pub(super) category: i32,
    /// 角色持有的技能附加可由自身技能查询。外来类别附加不占用受益者的同号技能。
    bound: bool,
    particle: Option<Box<(std::sync::Arc<crate::particle_scene::GraphicSource>,Option<crate::particle::Emitter>)>>,
    /// 4CD500 的派生 +40 回调策略；已证空回调的 CNChangeStatus 不因死亡失效。
    pub(super) clear_on_death: bool,
    pub(super) dispellable: bool,
    skill: i32,
    start: i32,
    pub(super) duration: i32,
    pub(super) icon: i32,
    /// 只有施法成功且 +54 有图像时才创建。重挂时连同旧实例的主图和光晕一起替换。
    layers: Option<Box<TimedIcon>>,
    pub(super) hide_icon: bool,
    pub(super) changes: Vec<ChangeStatus>,
    pub(super) weapon_wear_percent: Option<i32>,
    armor_percent: f32,
    reduction: Option<DamageReduction>,
    /// 5D1540 的零期限只按余量结束，5CC110 的非零期限同时限制余量和时间。
    pub(super) stock: Option<i32>,
    /// 施放时由技能列算出的实参，读取消费者不再受换装或重新学技能影响。
    pub(super) parameters: [i32; 2],
    pub(super) reference_hp: bool,
}

impl TimedEffect {
    /// 仅构造待挂接的字段，调用方决定登记顺序、覆盖策略、驱散和入队时机。
    fn new(order: u64, skill: i32, start: i32) -> Self {
        Self {
            order, skill, start, status: None, category: 0, bound: true, particle: None,
            reduction: None, stock: None, parameters: [0; 2], reference_hp: false,
            clear_on_death: false, dispellable: false, duration: 0, changes: Vec::new(),
            layers: None, icon: 0, hide_icon: false, armor_percent: 0., weapon_wear_percent: None,
        }
    }
}

/// 原 5C39D0 以每秒消耗和上次结算时间累计不足一整点的余数。
struct Sustain {
    skill: i32,
    start: i32,
    last: i32,
    per_second: f32,
    fraction: f32,
    changes: Vec<ChangeStatus>,
}

/// 4EA190 将所有持续耗蓝的技能放在一个角色列表里，共用上次结算时间和小数余额。
#[derive(Default)]
struct MaintainMp {
    active: Vec<(i32, i32)>,
    last: i32,
    fraction: f32,
}

/// 按命中积累的小数只留在控制端，双方通过技能效果消息推进整数值。
pub(crate) struct SkillMeter {
    pub(crate) skill:i32,
    pub(crate) start:i32,
    pub(crate) duration:i32,
    pub(crate) limit:i32,
    pub(crate) amount:i32,
    pub(crate) fraction:f32,
    pub(crate) changes:Vec<ChangeStatus>,
}

/// 5C7D60、5C8010 的受击减伤和剩余承受次数，随所属效果结束。
pub(crate) struct DamageBarrier {
    pub skill:i32,
    pub ratio:[f32;2],
    pub remaining:i32,
}

/// 78709D、788AB9。多目标的初次判交记录与本体直击分离。键由网络号和对象号组成。
#[derive(Default)]
pub(crate) struct DelayedHits {
    /// 73DD26 以受体 X、Y 和施放者 Z 为基准指定偏移，空值沿用 788B08 的半高中心。
    pub direct_offset:Option<[i32;2]>,
    pub received:std::collections::BTreeSet<[u16;2]>,
    pub collecting:bool,
    pub started:bool,
    pub striking:bool,
    pub targets:std::collections::BTreeMap<[u16;2],([i32;3],i32,bool)>,
}

#[derive(Default)]
pub struct CommonSkills {
    /// 4EF4E2 在主人受击时向本次的攻击者请求异常。
    pub(crate) creature_counter: Option<crate::attack::AttackActiveStatus>,
    /// 75D24E 在净化落到受体时只移除已经存在的符文。
    pub(crate) purify_runes_at: Option<i32>,
    pub(in crate::jobs) priest_protection: super::priest::crusader::protection::ProtectionState,
    /// 4EA520 还原身份后才将本次施放的效果交给场景中的队员或 APC。
    pub(crate) priest_gifts: std::collections::VecDeque<crate::jobs::priest::crusader::Gift>,
    /// 受体图层可以落到任意职业，只有圣职者持有本职业的原始模板。
    pub(in crate::jobs) blessing_templates: Option<std::sync::Arc<super::priest::blessing::Templates>>,
    pub(in crate::jobs) blessing_layers: Vec<super::priest::blessing::Layers>,
    /// 5ACBB0 的异常抗性表与 5DF790 的上限附加独立于 CNChangeStatus。
    pub(crate) skill_resistances: Vec<(usize, i32)>,
    pub(crate) fountain: Option<(u64, crate::character::equipment_effects::CNRDAuraModule)>,
    pub(in crate::jobs) fighting_aura: super::priest::exorcist_mastery::FightingAura,
    /// 76C708 的 +335C，状态 8 由技能发动时保留第二参数，与当前伤害统计的技能号无关。
    pub(in crate::jobs) priest_attack_skill: Option<i32>,
    /// 719E38 的冰冻等级、概率与时长，仅在冰冻弹仍有余量时使用。
    pub(in crate::jobs) bullet_data: [i32; 3],
    /// 4F8E50 的次数同步，正文是本次消耗后的绝对余量。
    pub(crate) stock_notifications: Vec<dnf_protocol::peer::SkillEffectPacket<1>>,
    /// 756090 建立独立生命值，755FF0 拦截减少请求，解除时丢弃余量。
    pub(crate) substitute_hp: Option<i32>,
    /// 5D7EA0 在受体控制端保留解附时要重新提交的致死请求。
    pub(crate) deferred_death: Option<crate::character::hp::DeferredDeath>,
    /// 父附加状态或网络分段变化直接控制的属性，不用虚构持续时间。
    pub(crate) linked_changes: linked::LinkedChanges,
    pub(crate) super_armor: crate::character::super_armor::SuperArmorAppendages,
    pub(crate) delayed_hits:DelayedHits,
    pub(crate) barrier:Option<DamageBarrier>,
    pub(crate) broken_barrier:Option<i32>,
    /// 578EA0 清除有效位后，附加对象可以在当前动作内通过 +64 恢复有效位，不重置原始起点。
    pub(crate) held_effect:Option<i32>,
    pub(crate) phased:bool,
    /// 来源物件销毁即卸载的 CNChangeStatus，按来源角色汇总同类物件。
    pub(crate) object_defense:Option<ChangeStatus>,
    /// 652347 的帧级保护独立于霸体和受击框定时事件。
    pub(crate) nen_guard:bool,
    pub(crate) ice_wall:bool,
    clips: std::sync::Arc<[EffectClip]>,
    pub(crate) area_changes: Vec<AreaChange>,
    pub(crate) taunt: Option<super::fighter::brawler::Taunt>,
    pub(crate) dispel: Option<super::mage::buffs::Dispel>,
    pub(crate) sacrifice: Option<super::mage::summoner_support::Sacrifice>,
    /// 5DB6D0 受击回调给跟随中的召唤物指定实际攻击者，命中与掉血是两个时点。
    pub(crate) follow_contact: Option<(i32, crate::action::Key)>,
    pub(crate) camouflage_until: Option<i32>,
    pub(crate) camouflage_targets: Vec<([u16;2],i32)>,
    pub(crate) detonation: Option<super::gunner::mechanic::commands::Detonation>,
    pub(crate) detonation_packet: Option<(dnf_protocol::peer::SkillTargetPacket,[i32;2])>,
    pub(crate) robotics: Option<[i32;4]>,
    pub(crate) area_packet: Option<dnf_protocol::peer::SkillTargetPacket>,
    active: Vec<TimedEffect>,
    /// 场景内自动生效的被动能力，刷新时和限时效果分别重建。
    pub(crate) passive: Vec<ChangeStatus>,
    /// 5CCA90 根据移动起点和当前坐标动态投影，不与重算的固定被动属性互相覆盖。
    pub(super) movement_bonus: Option<ChangeStatus>,
    pub(super) bleeding_mastery: super::swordman::techniques::berserker::BleedingMastery,
    pub(crate) party_targets:Vec<([u16;2],[i32;3])>,
    /// 4E7D64 在确定本次施法之后、分配方向之前查询职业。顺序和活动表相同。
    pub(super) party_jobs: [Option<i32>; 4],
    pub(crate) cast_targets: [Option<[u16;2]>;4],
    pub(crate) party_effect:Option<PartyEffect>,
    /// 同一出手会命中多名同队受体，按原席位顺序逐个交付。
    pub(crate) party_deliveries: std::collections::VecDeque<PartyEffect>,
    pub(crate) recovery_visual: Option<Box<RecoveryVisual>>,
    /// 4BF220 给普通附加对象挂图标，不经 CNChangeStatus，不生成能力行。
    mp_protection_icon: Option<Box<(i32, TimedIcon)>>,
    sustain: Option<Sustain>,
    maintain: MaintainMp,
    pub(crate) waves: super::swordman::techniques::asura::WaveEffects,
    pub(crate) meter: Option<SkillMeter>,
    visuals: Vec<Visual>,
    attached: Option<Visual>,
    preparing: Option<i32>,
    pub(crate) gauge_ms: Option<i32>,
    /// 4BACF0 的第二参数为零时使用传入的毫秒值，不按当前动作速率再次换算。
    pub(crate) fixed_gauge: bool,
    pub(crate) cancel_requested: bool,
    pub(crate) throwing: throwing::Throw,
    pub(crate) armor_hits: Vec<(i32, [i32; 3], bool, i32)>,
    quick: quick_standing::QuickStanding,
}

pub(crate) use throwing::throw_origin;

/// 公共施法资源只预载一次，每次开始时单独建立时钟。
pub(super) fn load(a: &Archive, r: &mut CharacterRuntime) -> Result<()> {
    Casting::load(a, r)?;
    r.common_skills.super_armor.load(a)?;
    r.common_skills.clips = [
        "common/commoneffect/animation/selfbuff_start.ani",
        "common/commoneffect/animation/selfbuff_loop.ani",
        "common/commoneffect/animation/buffstarticon.ani",
        "common/commoneffect/animation/buffstarticonglow.ani",
        "common/commoneffect/animation/selfbuff_end.ani",
        "common/commoneffect/animation/buffendicon.ani",
        "common/commoneffect/animation/buffendiconglow.ani",
        "common/commoneffect/animation/quickstandingeffect.ani",
        "common/commoneffect/animation/superarmoreffect.ani",
        "common/commoneffect/animation/lightweapon.ani",
    ]
    .into_iter()
    .map(|path| EffectClip::load(a, path))
    .collect::<Result<Vec<_>>>()?.into();
    Ok(())
}

/// 5C393F 把关闭请求交还角色的公共冷却入口，保留武器和装备修正。
pub(super) fn stop_sustain(r:&mut CharacterRuntime, env:&mut PlayerSkillEnvironment, id:i32) -> Result<()> {
    if !r.common_skills.stop_sustain(id) {
        return Ok(());
    }
    if getJob(env) == crate::jobs::constants::job::SWORDMAN {
        super::swordman::techniques::asura::stop(r, id);
    }
    if GetSkillLevel(&r.skills, id) > 0 {
        r.skills.start_cool_time(id, crate::skill::CoolTimeRequest::standard(-1, r.resources.now_ms), Some(&mut env.owner()))?;
    }
    Ok(())
}

impl CommonSkills {
    /// 4D3CE0 对仍在状态十四的准备技能调用 +7B8 并清 +2DB8，换房站立不补发成功回调。
    pub(crate) fn leave_room(&mut self) {
        self.deferred_death=None;
        self.fountain = None;
        self.priest_protection.leave_room();
        self.priest_gifts.clear();
        self.object_defense = None;
        self.nen_guard = false;
        self.ice_wall = false;
        self.dispel = None;
        self.sacrifice = None;
        self.area_packet = None;
        self.camouflage_targets.clear();
        self.detonation=None;
        self.detonation_packet=None;
        self.area_changes.clear();
        self.throwing.leave_room();
        self.taunt=None;
        self.party_effect = None;
        self.party_deliveries.clear();
        self.party_targets.clear();
        self.cast_targets = [None; 4];
        self.preparing = None;
        self.attached = None;
        self.gauge_ms = None;
        self.fixed_gauge = false;
    }
    /// 派生职业读取状态十四正在准备的技能，不以图标或动画路径推断施放身份。
    pub(crate) fn preparing_skill(&self)->Option<i32> {self.preparing}
    /// 5C4A08 → B48BA0 的保护消息和装备共用 4BE277，不修改角色装备的持续时间。
    pub fn protection_alpha(&self) -> Option<u8> {
        (self.phased || self.recovering_fountain()).then_some(crate::character::equipment_effects::buff::PROTECTION_ALPHA)
    }

    /// 4F5920、4770B0 的本职技能，挂接时登记已填好的属性。
    pub(crate) fn timed_changes(&mut self, skill:i32, now:i32, duration:i32, changes:Vec<ChangeStatus>) {
        self.timed_projection(skill, now, duration, changes).register_skill(0);
    }

    /// 以技能替换自身附加。职业专用的 +0C 能力投影没有经过 5B5FC0。
    pub(super) fn timed_projection(&mut self, skill:i32, now:i32, duration:i32, changes:Vec<ChangeStatus>) -> &mut TimedEffect {
        self.active.retain(|effect| !effect.bound || effect.skill != skill);
        self.append_projection(skill, now, duration, changes)
    }

    /// 6C801B → 4770B0 的对象编号不能按受体职业查询技能名。
    pub(crate) fn append_timed_changes(&mut self, skill:i32, now:i32, duration:i32, changes:Vec<ChangeStatus>) {
        self.foreign_changes(0, skill, now, duration, changes);
    }

    /// 来源不互斥时每次命中各有独立计时，已有实例不被延长或替换。
    pub(super) fn append_projection(&mut self, skill:i32, now:i32, duration:i32, changes:Vec<ChangeStatus>) -> &mut TimedEffect {
        self.active.push(TimedEffect {
            duration, changes,
            ..TimedEffect::new(crate::character::appendage_order(), skill, now)
        });
        self.active.last_mut().unwrap()
    }

    /// 7399C9、75214F 外来属性附加使用原类别，避免与受体相同编号的本职业增益互相覆盖。
    pub(crate) fn foreign_changes(&mut self,category:i32,skill:i32,now:i32,duration:i32,changes:Vec<ChangeStatus>) {
        let effect = self.append_projection(skill, now, duration, changes);
        effect.category = category;
        effect.bound = false;
        effect.register_status(category, None, 0);
    }

    /// 578F40 第三个参数为一时，附加允许 739A40 的驱散查询。
    pub(crate) fn capped_foreign_changes(&mut self,category:i32,limit:usize,skill:i32,now:i32,duration:i32,changes:Vec<ChangeStatus>) {
        self.limited_foreign_changes(category,limit,skill,now,duration,changes);
        self.active.last_mut().unwrap().dispellable=true;
    }

    /// 578F40 对同类附加按挂接顺序淘汰，零上限不淘汰旧项。默认保留 +52 为零。
    pub(crate) fn limited_foreign_changes(&mut self,category:i32,limit:usize,skill:i32,now:i32,duration:i32,changes:Vec<ChangeStatus>) {
        self.make_category_room(category, limit, now);
        self.foreign_changes(category,skill,now,duration,changes);
    }

    /// 578F40 的单份外来附加以类别互斥，附加序号同时标识武器着色与能力变化。
    pub(super) fn replace_foreign(&mut self, category:i32, skill:i32, now:i32, duration:i32, changes:Vec<ChangeStatus>)->&mut TimedEffect {
        self.active.retain(|e|e.category!=category);
        let e=self.append_projection(skill, now, duration, changes);
        e.category=category;
        e.bound=false;
        e.dispellable=true;
        e
    }

    /// 78AF49、79DE8C、752160、7521F5 指定的分类在 FD63D8 中上限均为一，按受益者替换。
    pub(super) fn personal_changes(&mut self, category:i32, skill:i32, now:i32, duration:i32,
        changes:Vec<ChangeStatus>, own:bool) -> &mut TimedEffect {
        let effect=self.replace_foreign(category,skill,now,duration,changes);
        effect.bound=own;
        effect.register_status(category,own.then_some(skill),0);
        effect
    }

    /// 8875EB 只替换主人已有的 CNBerithDamageGuardAppendage，保留其他同类减伤的挂接顺序。
    pub fn creature_damage_guard(&mut self, now: i32, duration: i32, percent: i32) {
        self.active.retain(|s| !matches!(s.reduction, Some(DamageReduction::Berith(_))));
        if duration > 0 {
            // 578D74、578D77 初始化为无技能编号、无类别。887651..887678 不设置驱散位。
            let effect = self.append_projection(-1, now, duration, Vec::new());
            effect.bound = false;
            effect.reduction = Some(DamageReduction::Berith(percent));
        }
    }

    /// 4C1C82 在写入延时伤害或直接请求 HP 前按附加次序逐项调整伤害。
    pub(crate) fn adjust_damage(&self, damage:i32)->i32 {
        self.active.iter().filter_map(|s|s.reduction).fold(damage, |v, reduction| reduction.apply(v))
    }
    /// 5B5C4D 粒子跟随实际属性附加，不改变其 +40 死亡回调或 +52 驱散位。
    pub(super) fn attach_foreign_particle(&mut self,order:u64,source:std::sync::Arc<crate::particle_scene::GraphicSource>){
        if let Some(effect)=self.active.iter_mut().find(|e|e.order==order){
            effect.particle=Some(Box::new((source,None)));
        }
    }
    /// 4C5DB0 的其他伤害附加存在时提供相同顺序的 5CC270 记录。
    pub(crate) fn damage_reductions(&self)->impl Iterator<Item=(u64,DamageReduction)> + '_ {
        self.active.iter().filter_map(|s|s.reduction.map(|p|(s.order,p)))
    }

    /// 7369C9 → 578F40，满层时只移除最早的一份，粒子发射器同其所属状态一起回收。
    pub(super) fn attach_whip(&mut self,effect:super::mage::melee::WhipEffect,now:i32) {
        if effect.duration<=0 {return;}
        self.make_category_room(11, effect.limit, now);
        let state=self.append_projection(crate::jobs::constants::mage::WHIP_SKILL,now,effect.duration,effect.changes);
        state.category=11;
        state.bound=false;
        state.dispellable=true;
        // DDC94C 的 +40 是空回调，鞭挞不写 4E933C 查询的 +6C，仍沿用原到期时刻。
        state.particle=Some(Box::new((effect.power,None)));
    }
    /// 579160 将最近挂接的同号附加交给公共图标时钟，后续由该实例的期限控制渐隐。
    pub(crate) fn show_timed_icon(&mut self, skill: i32, icon: i32, now: i32, height: i32) -> Result<()> {
        let i = self.active.iter().rposition(|e| e.skill == skill).context("missing timed effect")?;
        self.active[i].layers = Some(Box::new(self.start_icon(icon, now, height)?));
        Ok(())
    }

    /// 578F40 的 +52 由调用者传入。按次消耗与是否可以驱散是两个独立的条件。
    pub(super) fn counted_effect(
        &mut self, skill: i32, count: i32, parameters: [i32; 2],
        icon: i32, dispellable: bool, now: i32, height: i32,
    ) -> Result<()> {
        ensure!(count > 0, "invalid appendage count");
        self.timed_stock(skill, now, 0, count, dispellable);
        self.active.last_mut().unwrap().parameters = parameters;
        self.show_timed_icon(skill, icon, now, height)
    }

    /// 72BC37 更新属性不重新计时，不改变原来登记的驱散顺序。
    pub(super) fn replace_changes(&mut self,skill:i32,changes:Vec<ChangeStatus>) {
        if let Some(e)=self.active.iter_mut().find(|e|e.bound && e.skill==skill) {e.changes=changes;}
    }

    /// 6FD910 只有附加仍在且次数大于零才允许读取，普通按时结束的附加没有次数限制。
    pub(super) fn parameters(&self,skill:i32)->Option<[i32;2]> {
        self.active.iter().find(|v|v.bound && v.skill==skill && v.stock!=Some(0)).map(|v|v.parameters)
    }

    /// +6AC 使用附加本身的时间和余量，换装不重新查询新等级的原始期限。
    pub(super) fn counted_gauge(&self, skill: i32, slot: i32, icon: i32, now: i32) -> Option<CountedGauge> {
        let effect = self.active.iter().find(|v| v.skill == skill && v.bound)?;
        let elapsed = now.wrapping_sub(effect.start);
        let stock = effect.stock?;
        (stock > 0 && (effect.duration == 0 || elapsed < effect.duration)).then_some(CountedGauge {
            slot, icon, elapsed, duration: effect.duration, stock,
            // 6DA062、72E01E 的附加效果都使用无亮框的正常表盘。
            highlight_ms: 10000, fade: true, red: false,
        })
    }

    /// 5CC190 的期限和次数都有效时才允许扣除，不依赖本帧是否已推进附加表。
    pub(super) fn remaining_stock(&self, skill: i32, now: i32) -> i32 {
        self.active.iter().find(|v| v.skill == skill && v.bound
            && (v.duration == 0 || now.wrapping_sub(v.start) < v.duration))
            .and_then(|v| v.stock).unwrap_or_default()
    }

    /// 578F40 对同一来源的自身附加重置时钟。持续时间和可用次数由不同列控制。
    pub(super) fn timed_stock(&mut self,skill:i32,now:i32,duration:i32,stock:i32,dispellable:bool) {
        self.timed_changes(skill,now,duration,Vec::new());
        let v=self.active.last_mut().unwrap();
        v.stock=Some(stock);
        v.dispellable=dispellable;
    }

    /// 同时核对到期与剩余次数，允许归零后图形在独立的收尾期内继续绘制。
    pub(super) fn stock_clock(&self,skill:i32,now:i32)->Option<(i32,i32,i32)> {
        let v=self.active.iter().find(|v|v.skill==skill && v.bound)?;
        let age=now.wrapping_sub(v.start);
        (age<v.duration).then_some((age,v.duration,v.stock?))
    }

    /// 有效的本体附加才向动画和概率消费者提供已过时间、总时长。
    pub(crate) fn effect_clock(&self,skill:i32,now:i32)->Option<(i32,i32)> {
        let v=self.active.iter().find(|v|v.skill==skill && v.bound)?;
        let age=now.wrapping_sub(v.start);
        (age<v.duration).then_some((age,v.duration))
    }

    /// 5D9590 直接写剩余次数，最后一次把结束时间改成当前时间加退场长度。
    pub(super) fn set_stock(&mut self,skill:i32,now:i32,left:i32,ending_ms:i32)->bool {
        let Some(v)=self.active.iter_mut().find(|v|v.skill==skill && v.bound
            && now.wrapping_sub(v.start)<v.duration && v.stock.is_some_and(|n|n>left))
        else {return false};
        v.stock=Some(left);
        if left==0 {v.duration=now.wrapping_sub(v.start).wrapping_add(ending_ms);}
        true
    }

    /// 5D1630、5CC190 归零后图标至多收尾 1200 毫秒，不延长已有的期限。
    pub(super) fn consume(&mut self,skill:i32,now:i32)->Option<[i32;2]> {
        let v=self.active.iter_mut().find(|v|v.skill==skill && v.bound
            && (v.duration == 0 || now.wrapping_sub(v.start) < v.duration))?;
        let count=v.stock.as_mut().filter(|n|**n>0)?;
        *count-=1;
        if *count==0 {
            let end = now.wrapping_sub(v.start).wrapping_add(1200);
            v.duration = if v.duration == 0 { end } else { v.duration.min(end) };
        }
        Some(v.parameters)
    }

    /// 8388E9 枚举与 7FD610 相同的附加列表，按 +74 返回值计数，包含可解除的武器附魔。
    pub(crate) fn dispellable_count(
        &self,
        enchantments: &[crate::character::equipment_attack::CNEnchantWeapon],
    ) -> usize {
        self.active.iter().filter(|e| e.dispellable).count()
            + self.super_armor.dispellable_count()
            + usize::from(self.waves.dispellable_order().is_some())
            // 75D097 的元素附加和主附加共用一个驱散次序。只单计没有父附加的武器附魔。
            + enchantments.iter().filter(|e| e.dispel_order.is_some_and(|order|
                !self.active.iter().any(|a|a.order==order && a.dispellable))).count()
    }

    /// 827DB0 按正在生效的附加判断，不把已学技能当作已施放。
    pub(crate) fn has_dispellable(&self)->bool {
        self.active.iter().any(|e|e.dispellable) || self.super_armor.first_dispellable().is_some()
            || self.waves.dispellable_order().is_some()
    }

    /// 7FD610 找到可驱散附加后立即退出，不能调用全量驱散。
    pub(crate) fn remove_one_dispellable(
        &mut self,
        enchantments: &mut Vec<crate::character::equipment_attack::CNEnchantWeapon>,
    ) -> bool {
        let armor = self.super_armor.first_dispellable();
        let wave = self.waves.dispellable_order();
        let skill = self.active.iter().enumerate().find(|(_, e)| e.dispellable);
        let spell = enchantments.iter().enumerate().find_map(|(i, e)| Some((i, e.dispel_order?)));
        let first = armor.into_iter().chain(wave).chain(skill.map(|(_, e)| e.order)).chain(spell.map(|(_, o)| o)).min();
        let Some(first) = first else { return false };
        if Some(first) == wave {
            self.waves.disenchant();
            return true;
        }
        if Some(first) == armor {
            return self.super_armor.remove_one_dispellable();
        }
        if let Some((i, _)) = spell.filter(|(_, order)| *order == first) {
            enchantments.remove(i);
            self.active.retain(|e|e.order!=first);
        } else if let Some((i, _)) = skill {
            self.active.remove(i);
        }
        true
    }

    /// 827FD1 和 6C6CBC 按附加效果逐项解除。装备变化和异常状态不属于主动施放的增益。
    pub(crate) fn disenchant(&mut self) {
        self.active.retain(|e| !e.dispellable);
        self.super_armor.disenchant();
        self.waves.disenchant();
    }
    /// 撤销指定附加对象和它提供的能力，不影响同一角色的其他限时效果。
    pub(crate) fn remove_effect(&mut self, skill:i32) {
        self.active.retain(|effect| !effect.bound || effect.skill != skill);
        self.super_armor.remove_cached(skill);
        if self.barrier.as_ref().is_some_and(|b|b.skill==skill) { self.barrier=None; }
    }

    /// 579990 → 5C7D60 在格挡覆盖前修改防御百分比。多次查询同一击不扣次数。
    pub(crate) fn barrier_percent(&self, attack: &crate::attack::AttackInfo, percent: i32) -> i32 {
        let Some(b) = &self.barrier else {
            return percent;
        };
        let Some(&ratio) = b.ratio.get(GetAttackType(attack) as usize) else {
            return percent;
        };
        crate::numeric::truncate_i32(f64::from(percent) * (1. - f64::from(ratio)))
    }

    /// 5C8010 的 +24 回调只看 ATK 来源、STUCK 和当前受击类别，与扣除的 HP 无关。
    pub(crate) fn barrier_hit(&mut self, attack:&crate::attack::AttackInfo, stuck:bool, damage_type:i16) {
        let Some(b)=&mut self.barrier else { return; };
        if stuck || damage_type==2 || !(attack.weapon_damage_apply || attack.damage>0. || attack.absolute_damage>0) {
            return;
        }
        b.remaining-=1;
        if b.remaining<=0 {
            let id=b.skill;
            self.broken_barrier=Some(id);
            self.remove_effect(id);
        }
    }

    /// 79FF10 保存施放时的消耗和能力值，跨房仍以原起点计时。
    pub(crate) fn sustain(&mut self, skill:i32, now:i32, per_second:f32, changes:Vec<ChangeStatus>) {
        self.sustain = Some(Sustain {skill, start:now, last:now, per_second, fraction:0., changes});
    }

    /// 4EA190 首项启动时钟，重复登记不重置已有时间和余额。
    pub(crate) fn maintain_mp(&mut self, skill: i32, now: i32) {
        let mp = &mut self.maintain;
        if mp.active.is_empty() {
            mp.last = now;
            mp.fraction = 0.;
        }
        if !mp.active.iter().any(|&(id, _)| id == skill) {
            mp.active.push((skill, now));
        }
    }

    /// 791853 从效果实际生效时刻计算再次使用门槛。
    pub(crate) fn sustained_for(&self, skill:i32, now:i32) -> Option<i32> {
        self.sustain.as_ref().filter(|s| s.skill == skill).map(|s| now.wrapping_sub(s.start))
            .or_else(|| self.maintain.active.iter().find(|&&(id, _)| id == skill)
                .map(|&(_, start)| now.wrapping_sub(start)))
    }

    /// 5C3900 解除后再对实际技能启动冷却，重复解除不覆盖原冷却。
    pub(crate) fn stop_sustain(&mut self, skill:i32) -> bool {
        if let Some(i) = self.maintain.active.iter().position(|&(id, _)| id == skill) {
            self.maintain.active.remove(i);
            return true;
        }
        self.sustain.take_if(|s| s.skill == skill).is_some()
    }

    /// 只在新副本清空效果，跨房继续按原起点计时。
    pub(crate) fn clear(&mut self) {
        let mut super_armor = std::mem::take(&mut self.super_armor);
        super_armor.clear();
        self.priest_protection.reset();
        *self = Self {
            clips: std::mem::take(&mut self.clips),
            blessing_templates: self.blessing_templates.take(),
            priest_protection: std::mem::take(&mut self.priest_protection),
            super_armor,
            ..Default::default()
        };
    }

    /// 附加被同类覆盖或驱散后，原顺序号不再参与命中回调。
    pub(in crate::jobs) fn attached_order(&self, order: u64) -> bool {
        self.active.iter().any(|e| e.order == order)
    }
    /// 5DE7B0 进入复活阶段只撤销恢复速度，保留同一实例的范围和倒地计时。
    pub(in crate::jobs) fn clear_order_changes(&mut self, order: u64) {
        if let Some(e) = self.active.iter_mut().find(|e| e.order == order) {
            e.changes.clear();
        }
    }
    /// 附加耗尽时按实例解绑，避免移除其他职业同号技能。
    pub(in crate::jobs) fn detach_order(&mut self, order: u64) {
        self.active.retain(|e| e.order != order);
    }

    /// D34AFC 的两项基数随 25h 同类替换或驱散一起撤销。同值重施也有独立的挂接序号。
    pub(crate) fn maximum_bonus(&self) -> Option<(u64, [i32; 2], bool)> {
        self.active.iter().find(|e| e.category == buff_category::HEAVENLY_MELODY)
            .map(|e| (e.order, e.parameters, e.reference_hp))
    }

    /// 75BE4B 按 +4 父对象和 +68 有效位查询受体已挂接的实例，不读 +38 来源、+5C 类别或能力行。
    pub(crate) fn has_live_appendage(&self) -> bool {
        !self.active.is_empty() || self.sustain.is_some() || self.super_armor.has_live_appendage()
    }

    /// 579AD0 只计仍挂接的类别，供同队 APC 的技能条件读取。
    pub(crate) fn has_buff_category(&self, category: i32) -> bool {
        self.active.iter().any(|e| e.category == category)
    }

    /// 5B0470 与 5B6005 共用同一份能力变化，普通附加对象没有属性行。
    pub fn changes(&self) -> impl Iterator<Item = &ChangeStatus> {
        self.linked_changes
            .ordered(&self.active)
            .flat_map(|(_, rows)| rows)
            .chain(self.other_changes())
    }

    /// 578F40、4C5C50。技能与动作来自同一受体时，合并实际挂接次序后再逐行计算浮点倍率。
    pub(crate) fn actor_changes<'a>(
        &'a self,
        actions: &'a crate::action::appendage::Appendages,
    ) -> impl Iterator<Item = &'a ChangeStatus> {
        crate::character::merge_status_changes(
            self.linked_changes.ordered(&self.active),
            actions.ordered_changes(),
        )
        .flat_map(|(_, rows)| rows)
        .chain(actions.visible_changes())
        .chain(self.other_changes())
    }

    /// 其它由角色维持的连续能力不因每次查询重新挂接。
    fn other_changes(&self) -> impl Iterator<Item = &ChangeStatus> {
        self.passive
            .iter()
            .chain(&self.movement_bonus)
            .chain(self.meter.iter().flat_map(|m| &m.changes))
            .chain(self.sustain.iter().flat_map(|s| &s.changes))
            .chain(self.waves.changes())
            .chain(&self.object_defense)
            .chain(self.super_armor.changes())
    }

    /// 状态提示只读取生效中的属性与剩余时间。技能自身维持的效果没有倒计时。
    pub fn timed_statuses(&self, now: i32) -> impl Iterator<Item = (i32, i32, &[ChangeStatus])> {
        self.active.iter().filter_map(move |effect| {
            let remaining = effect.duration.saturating_sub(now.wrapping_sub(effect.start));
            ((!effect.bound || Some(effect.skill) != self.held_effect) && remaining > 0)
                .then_some((effect.skill, remaining, effect.changes.as_slice()))
        })
    }

    /// 角色持有的施法效果由统一时钟移除，受击时只查询仍在生效的实例。
    pub fn active(&self, skill: i32) -> bool {
        self.active.iter().any(|effect| effect.bound && effect.skill == skill)
            || self.super_armor.active(skill)
            || self.sustain.as_ref().is_some_and(|s| s.skill == skill)
            || self.maintain.active.iter().any(|&(id, _)| id == skill)
    }

    /// 780F04 只在附加对象有效时应用普通武器磨损倍率。
    pub(crate) fn weapon_wear_percent(&self) -> Option<i32> {
        self.active.iter().find_map(|v| v.weapon_wear_percent)
    }

    /// 头顶图标取自当前附加实例。重挂同一效果后，旧渐隐层不会与新图标叠在同一位置。
    pub fn visuals(&self) -> impl Iterator<Item = &Visual> {
        self.attached.iter().chain(&self.visuals)
            .chain(self.active.iter().filter_map(|v| v.layers.as_ref()).flat_map(|i| &i.visuals))
            .chain(self.mp_protection_icon.iter().flat_map(|entry| &entry.1.visuals))
            .chain(self.recovery_visual.iter().map(|v|v.current()))
            .chain(self.recovery_visual.iter().filter_map(|v|v.layers.as_ref()).flat_map(|i|&i.visuals))
    }

    /// 4DAAA0 按受击次数判定，4DAB25 保留类别 3，霸体只对本次受击生效。
    pub(crate) fn resist(&self, seed: u32) -> bool {
        self.active.iter().any(|v| {
            v.armor_percent > 0.
                && v.armor_percent * 100.
                    > crate::random::room_random(seed, 0x53a8c8a, 10000) as f32
        })
    }

    /// 使用原 ANI 的播放参数，仅替换原来由附加对象写入的图像。
    fn visual(&self, index: usize, now: i32, z: i32, icon: Option<i32>) -> Result<Visual> {
        let clip = &self.clips[index];
        Ok(Visual {
            projected_height: 0.,
            alpha:None,
            path: clip.path,
            animation: clip.start(now)?,
            icon,
            offset: [0, 0, z],
        })
    }

    /// 5790D0 在同一受体上合并普通附加、恢复及复活保护的占位。
    fn free_icon_slot(&self) -> i32 {
        let effects = self.active.iter().filter_map(|v| v.layers.as_deref());
        let recovery = self.recovery_visual.as_ref().and_then(|v| v.layers.as_ref());
        let protection = self.mp_protection_icon.as_ref().map(|v| &v.1);
        TimedIcon::free_slot(effects.chain(recovery).chain(protection))
    }

    /// 579160 普通技能、恢复和复活保护共用受体的图标位置。
    fn start_icon(&self, frame: i32, now: i32, height: i32) -> Result<TimedIcon> {
        TimedIcon::start(self, frame, now, height, self.free_icon_slot())
    }

    /// 7520C8 将图标交给恢复对象，退场取恢复结束时间。
    pub(crate) fn begin_recovery(&mut self,mut visual:Box<RecoveryVisual>,now:i32,height:i32)->Result<()> {
        visual.layers = Some(self.start_icon(visual.icon, now, height)?);
        self.recovery_visual=Some(visual);
        Ok(())
    }
    /// 578EA0 在剩余 1200 毫秒开始退出动画，能力仍保留到实际期限。
    fn tick(&mut self, now: i32, height: i32, dead: bool) -> Result<()> {
        if self.mp_protection_icon.is_some() {
            let slot = self.free_icon_slot();
            if let Some((end, icon)) = self.mp_protection_icon.as_deref_mut() {
                if dead || end.wrapping_sub(now) <= 0 {
                    self.mp_protection_icon = None;
                } else if icon.advance(now, *end)? {
                    icon.begin_fade(now, height, slot)?;
                }
            }
        }
        let slot=if self.recovery_visual.is_some(){self.free_icon_slot()}else{0};
        if let Some(recovery)=&mut self.recovery_visual {
            if dead || now.wrapping_sub(recovery.end)>=0 {
                self.recovery_visual=None;
            } else {
                recovery.advance(now)?;
                if let Some(icon) = &mut recovery.layers && icon.advance(now, recovery.end)? {
                    icon.begin_fade(now, height, slot)?;
                }
            }
        }
        for v in &mut self.visuals {
            ProcAnimation(&mut v.animation, now)?;
        }
        self.visuals.retain(|v| !IsEnd(&v.animation));
        if dead {
            self.meter=None;
            self.active.retain(|v|!v.clear_on_death);
        }
        for i in 0..self.active.len() {
            let v = &mut self.active[i];
            if let Some(icon) = &mut v.layers && icon.advance(now, v.start.wrapping_add(v.duration))? {
                let slot = self.free_icon_slot();
                self.active[i].layers.as_mut().unwrap().begin_fade(now, height, slot)?;
            }
        }
        self.active
            .retain(|v| v.duration == 0 && (v.stock.is_some_and(|n|n>0) || v.category != 0) || v.bound && Some(v.skill) == self.held_effect || now.wrapping_sub(v.start) < v.duration);
        if self.barrier.as_ref().is_some_and(|b|!self.active(b.skill)) {self.barrier=None;}
        Ok(())
    }
}

impl CharacterRuntime {
    /// 5B65F0 的着色、涂毒与光之兵刃随各自的技能附加解除，保留装备和道具附魔。
    pub(in crate::jobs) fn sync_weapon_effects(&mut self) {
        let skills = &self.common_skills;
        // D20144+8 与 +C 分别消费 ATK 和面板。35 在 5B1668 的普通状态表跳过，单独交给 5B1740。
        let changes = &mut self.resources.attack_changes;
        changes.clear();
        changes.extend(skills.active.iter().flat_map(|s| &s.changes).filter(|c| c.kind == stat::HIT_DELAY_RATE_DAMAGER).cloned());
        let attached = |order| skills.active.iter().any(|effect| effect.order == order);
        self.resources.weapon_attack_change.take_if(|v| !attached(v.order));
        self.resources.status_enchantment.take_if(|e| {
            !skills.active.iter().any(|effect| effect.order == e.order && effect.skill == e.skill)
        });
        self.resources.weapon_colors.retain(|color| skills.active(color.skill));
        self.resources.enchantments.retain(|v| v.skill_order().is_none_or(attached));
    }
}

impl PlayerCharacter {
    /// 5C2AC0 关闭杀意波动双方范围并起冷却。凯贾注销后同次处理即停止分担伤害。
    pub(crate) fn flush_swordman_dispel(&mut self) -> Result<()> {
        let skills = &mut self.runtime.common_skills;
        if skills.barrier.as_ref().is_some_and(|b| !skills.active(b.skill)) {
            skills.barrier = None;
        }
        if skills.waves.dispelled() {
            // 5C2B36 → 4E4700 先按原来的开关列表结算上次扣费至今的维持消耗。
            advance_maintain_mp(&mut self.runtime, &mut self.skill_environment, &mut self.usage, true)?;
            stop_sustain(&mut self.runtime, &mut self.skill_environment, super::swordman::buff::DOT_AREA)?;
        }
        Ok(())
    }

    /// 739A40、7FD610 逐个驱散与全体驱散都在下一次攻击前撤下已解除的附加。
    pub(crate) fn flush_dispel(&mut self) -> Result<()> {
        self.flush_swordman_dispel()?;
        self.runtime.sync_weapon_effects();
        self.flush_super_armor()
    }

    /// 通知 32 同时启动两项保护，接收端在其间不能被前一次死亡的迟到同步覆盖。
    pub fn revival_protected(&self, now: i32) -> bool {
        self.runtime.defense.protected && self.skill_environment.mp_protection_start
            .is_some_and(|start| now.wrapping_sub(start) < self.usage.mp.decrease_block_limit_ms)
    }

    /// 4BF220 → 578F40 以相同的期限启动 MP 减少保护和 BuffIcon 第 37 帧。
    pub fn protect_mp(&mut self, duration: i32) -> Result<()> {
        let now = self.runtime.resources.now_ms;
        let skills = &mut self.runtime.common_skills;
        let icon = skills.start_icon(0x25, now, self.runtime.height)?;
        skills.mp_protection_icon = Some(Box::new((now.wrapping_add(duration), icon)));
        self.runtime.resources.play(ICON_SOUND);
        self.skill_environment.now_ms = now;
        self.skill_environment.mp_protection_start = Some(now);
        self.usage.mp.decrease_block_limit_ms = duration;
        Ok(())
    }
}

impl CharacterRuntime {
    /// 5DB390 用受益者实际身高的一半作发射位置，已经发出的粒子由场景继续推进。
    pub(super) fn emit_appendage_particles(&mut self, scene:&mut crate::particle_scene::ParticleScene)->Result<()> {
        let now=self.resources.now_ms;
        let [x,y,z]=self.position();
        self.appendages.elemental_weak.emit(scene,[x,y,z],self.height,now)?;
        for state in &mut self.common_skills.active {
            if let Some((graphic,clock))=state.particle.as_deref_mut() && now.wrapping_sub(state.start)<state.duration {
                let emitter=clock.get_or_insert_with(||scene.emitter(now));
                scene.emit_following(graphic,emitter,[x,y,z+self.height/2],now,None)?;
            }
        }
        Ok(())
    }
}

/// 56B360 保留受身蹲伏实际命中的键组，普通指令和两排快捷栏走同一条使用路径。
pub(super) fn process(
    control: &CommonActionControl,
    input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
    queue: &mut StateRequestQueue,
    common: &mut CommonSkills,
) -> Result<()> {
    if !control.controlling || control.pause_kind == PauseKind::Full {
        return Ok(());
    }
    if control.state == CharacterState::Damage {
        common.quick.process(input, queue)?;
    } else if matches!(
        control.state,
        CharacterState::Standing | CharacterState::Running
    ) {
        for id in BUFFS {
            if basic::request_skill(input, queue, id, CharacterState::Buff, &[id])? {
                break;
            }
        }
    }
    Ok(())
}

/// 同一次状态交付只借用当前职业的增益执行器，不持有角色、队列或其他职业的可变状态。
pub(super) enum BuffCaster<'a> {
    Swordman,
    Fighter(Option<&'a mut super::fighter::Fighter>),
    Gunner(BasicJob),
    Mage(Option<&'a mut Buffs>),
    Priest(Option<&'a super::priest::exorcist::Exorcist>),
}

impl BuffCaster<'_> {
    /// 先按公共技能号区分受身蹲伏和通用增益，再由实际职业解码自己的参数。
    fn decode(&self, request: &StateRequest) -> Option<(i32, bool)> {
        let args = request.arguments.as_slice();
        match args {
            [QUICK] if request.state == CharacterState::QuickStanding => Some((QUICK, false)),
            _ if request.state != CharacterState::Buff => None,
            &[id] if BUFFS.contains(&id) => Some((id, false)),
            _ => match (self,args) {
                (Self::Mage(_), args) => buffs::decode_buff(args),
                (Self::Swordman, &[id]) if super::swordman::buff::accepts(id) => Some((id,false)),
                (Self::Fighter(_), &[id]) if super::fighter::buff::accepts(id) => Some((id,false)),
                (Self::Gunner(_), &[id]) if super::gunner::ammo::accepts(id) => Some((id,false)),
                (Self::Priest(_), &[id]) if is_chakra(id) => Some((id,false)),
                _ => None,
            },
        }
    }
}

/// 仅保存本次请求的只读检查结果。离开旧动作时要释放职业借用，再由提交阶段取得执行器。
pub(super) struct BuffEntry {
    id: i32,
    close_follow: bool,
    body: crate::character::motion_player::BodyMotion,
    cast_ms: Option<i32>,
}

impl BuffCaster<'_> {
    /// 4E937E、4E940B。先核对职业参数、学习等级、主体动作和实际施放时间。
    pub(super) fn resolve(
        &self,
        r: &CharacterRuntime,
        env: &PlayerSkillEnvironment,
        request: &StateRequest,
    ) -> Result<BuffEntry> {
        let (id, close_follow) = self.decode(request).context("invalid common skill state")?;
        let skill = GetSkill(&r.skills, id)
            .filter(|s| s.level > 0)
            .context("unlearned common skill")?;
        if matches!(self, Self::Priest(None)) && is_chakra(id) {
            anyhow::bail!("missing Chakra layers");
        }
        let (action, cast_ms) = if request.state == CharacterState::Buff {
            let ms = GetCastTime(skill, &mut &env.modifier);
            ensure!(ms > 0, "invalid buff casting time");
            (ActionMotion::Buff, Some(ms))
        } else {
            (ActionMotion::Sitting, None)
        };
        let body = r.resources.motions.body_motion(action, 0).context("missing common skill motion")?;
        Ok(BuffEntry { id, close_follow, body, cast_ms })
    }
}

/// 完成旧动作退出后再安装预检对应的主体、速率和附层。受身蹲伏不使用增益施法时钟。
pub(super) fn enter(
    r: &mut CharacterRuntime, env: &mut PlayerSkillEnvironment, fx: &mut PlayerEffects,
    caster: BuffCaster<'_>, request: &StateRequest, entry: BuffEntry,
) -> Result<()> {
    let BuffEntry { id, close_follow, body, cast_ms } = entry;
    let res = &mut r.resources;
    let now = res.now_ms;
    r.character.begin_common_entry(GetState(&r.action), res);
    r.action.begin_common_entry(res);
    res.install_attack_info(None)?;
    res.motions.setCurrentAnimation(Some(body))?;
    let c = &mut r.common_skills;
    if let Some(ms) = cast_ms {
        let duration = GetCurrentAnimation(&res.motions)
            .context("missing buff animation")?
            .1
            .clip
            .duration_ms();
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        r.movement
            .set_directions([MovementDirection::Stopped; 2], false, &mut r.physics, res)?;
        r.movement.SetStaticSpeedInfo([RateSource::Fixed as i32, RateSource::Cast as i32],
            [1000; 2],
            [1., duration as f32 / ms as f32],
            &mut r.physics,
            res,
        )?;
        c.gauge_ms = Some(duration);
        c.preparing = Some(id);
        c.attached = Some(c.visual(0, now, r.height + ICON_SPACING, None)?);
        res.play("MOON_CURTAIN_LIGHT");
        match caster {
            BuffCaster::Swordman => super::swordman::buff::start(id, res),
            BuffCaster::Fighter(_) => super::fighter::buff::start(id, res),
            BuffCaster::Gunner(job) => super::gunner::ammo::start(id, res, job == BasicJob::AtGunner, fx)?,
            BuffCaster::Mage(Some(buffs)) => buffs.prepare_buff(id, close_follow, r),
            BuffCaster::Priest(own) if is_chakra(id) => {
                own.context("missing Chakra layers")?.magic.start_chakra(r, fx, id)?;
            }
            _ => {}
        }
    } else {
        let skill = GetSkill(&r.skills, id).context("missing quick standing skill")?;
        c.quick.enter(skill, env);
        r.setEnableDamageBox(false);
        let c = &mut r.common_skills;
        c.attached = Some(c.visual(7, now, ICON_SPACING, None)?);
        c.attached.as_mut().unwrap().offset[0] = -ICON_SPACING;
    }
    basic::finish_motion(
        r,
        ActionEntryRequest::from(request),
    )
}

/// 4E8976 只有切回站立才结算，4E7290 重新取实际等级和各列修正。
pub(super) fn exit(
    r: &mut CharacterRuntime, env: &mut PlayerSkillEnvironment, usage: &mut SkillUseState,
    fx: &mut PlayerEffects, objects: &mut ObjectWorld, particles: &mut ParticleScene,
    mut caster: BuffCaster<'_>, request: &StateRequest,
) -> Result<()> {
    let next = request.state;
    // 4EA190 往非空列表加新技能前，按旧列表补齐不足一次扫描的时间。
    if matches!(caster, BuffCaster::Swordman)
        && super::swordman::buff::flush_before_entry(r, request)
    {
        advance_maintain_mp(r, env, usage, true)?;
    }
    let now = r.resources.now_ms;
    if GetState(&r.action) == CharacterState::QuickStanding {
        quick_standing::exit(r, env)?;
    }
    let c = &mut r.common_skills;
    if GetState(&r.action) != CharacterState::Buff {
        return Ok(());
    }
    c.attached = None;
    c.gauge_ms = None;
    // 换房时准备技能号已先被清除。仅撤下已有槽，不依赖尚未完成的施放号。
    if matches!(caster, BuffCaster::Gunner(BasicJob::Gunner)) {
        super::gunner::launcher::buff_layers(fx, now, None)?;
    }
    let Some(id) = c.preparing.take() else { return Ok(()) };
    if next != CharacterState::Standing || r.hp.dead {
        return Ok(());
    }
    if let BuffCaster::Fighter(fighter) = &mut caster && super::fighter::buff::immediate(id) {
        return fighter.as_deref_mut().context("missing Fighter buff executor")?
            .finish_immediate(id, r, env, fx, objects, particles);
    }
    if GetSkillLevel(&r.skills, id) <= 0 {
        return Ok(());
    }
    match &caster {
        BuffCaster::Priest(_) if is_chakra(id) => return super::priest::exorcist_magic::finish_chakra(r, env, id),
        BuffCaster::Swordman if id == super::swordman::buff::DOT_AREA => {
            return super::swordman::techniques::asura::start_dot_area(r, env);
        }
        BuffCaster::Mage(Some(buffs)) if buffs.finish_special(id, r, &mut env.modifier)? => return Ok(()),
        _ => {}
    }
    let s = GetSkill(&r.skills, id).context("missing buff skill")?;
    let c = &mut r.common_skills;
    let refresh_chain = matches!(caster, BuffCaster::Mage(_)) && Buffs::refreshing(id, c, now);
    let mut effect = TimedEffect {
        // 4E7290 的 175/176 为 D20144，180 为 D1FDAC；两张表的 +40 均为 9A00B0。
        clear_on_death: !BUFFS.contains(&id),
        dispellable: true,
        ..TimedEffect::new(crate::character::appendage_order(), id, now)
    };
    match &caster {
        _ if BUFFS.contains(&id) => effect.finish_common(s,env,&mut r.resources)?,
        BuffCaster::Swordman => super::swordman::buff::finish(s, env, &mut effect, &mut r.resources)?,
        BuffCaster::Fighter(_) => super::fighter::buff::finish(s,env,&mut effect,&mut r.resources)?,
        BuffCaster::Gunner(_) => {
            super::gunner::ammo::finish(s, env, &mut effect, &mut r.resources, &mut c.robotics)?;
        }
        BuffCaster::Mage(_) => {
            if refresh_chain
                && let Some(previous) = c.active.iter_mut().find(|v| v.bound && v.skill == id)
            {
                effect.changes = std::mem::take(&mut previous.changes);
            }
            super::mage::buffs::finish(s,env,&mut effect)?;
            if id == buffs::SHIELD { c.held_effect = Some(id); }
        }
        _ => anyhow::bail!("unknown buff skill"),
    }
    // 792379 的类别 36h 也受 FD63D8 的单份上限约束。其它职业的同号技能互不影响。
    c.active.retain(|v| !(v.bound && v.skill == id || effect.category != 0 && v.category == effect.category));
    if matches!(caster, BuffCaster::Fighter(_)) {
        super::fighter::buff::before_registration(id, r, &mut env.modifier, &effect);
    }
    let c = &mut r.common_skills;
    if !effect.hide_icon {
        effect.layers = Some(Box::new(c.start_icon(effect.icon, now, r.height)?));
        r.resources.play(ICON_SOUND);
    }
    c.active.push(effect);
    match caster {
        BuffCaster::Gunner(job) => super::gunner::launcher::attach_buff(r, id, job == BasicJob::AtGunner)?,
        BuffCaster::Mage(Some(buffs)) if !refresh_chain => buffs.begin(r, fx, id)?,
        BuffCaster::Fighter(fighter) => fighter.context("missing Fighter buff executor")?
            .finish_buff(id, r, fx, &mut env.modifier, objects)?,
        _ => {}
    }
    Ok(())
}

/// 4E2E40、4E2F26 重新取实际等级和装备修正，所有开关共用一次 MP 请求。
pub(super) fn advance_maintain_mp(
    r: &mut CharacterRuntime, env: &mut PlayerSkillEnvironment, usage: &mut SkillUseState, flush: bool,
) -> Result<()> {
    let now = r.resources.now_ms;
    let mp = &mut r.common_skills.maintain;
    let elapsed = now.wrapping_sub(mp.last);
    if mp.active.is_empty() || elapsed <= 0 || !flush && elapsed < 100 {
        return Ok(());
    }
    let mut rate = 0.;
    for &(id, _) in &mp.active {
        if let Some(skill) = GetSkill(&r.skills, id) {
            rate += skill.maintain_mp(-1, Some(&mut env.owner()))?;
        }
    }
    mp.last = now;
    let total = f64::from(mp.fraction) + f64::from(rate) * f64::from(elapsed) * f64::from(0.001f32);
    let cost = crate::numeric::truncate_i32(total);
    mp.fraction = (total - f64::from(cost)) as f32;
    let available = usage.mp.value;
    // 77D450 两端均检查现有 MP，只有 +414 的实际 MP 请求需要控制权。
    if cost > available {
        while let Some(&(id, _)) = r.common_skills.maintain.active.last() {
            stop_sustain(r, env, id)?;
        }
    }
    if IsMyControlObject(r) && cost > 0 && !r.hp.dead {
        usage.mp.sendSetMpPacket((available - cost).max(0), false, env)?;
    }
    Ok(())
}

/// 4EDAB1 按主体结束位请求站立，4EE3C5 先检查最短时间，再检查按键与最长时间。
pub(super) fn advance(
    r: &mut CharacterRuntime, env: &mut PlayerSkillEnvironment, usage: &mut SkillUseState,
    fx: &mut PlayerEffects, objects: &mut ObjectWorld, particles: &mut ParticleScene, held: &BTreeSet<i32>,
) -> Result<()> {
    // 4CD500 的 +40 仅令杀意波动父子两项失效，波动刻印的生成器和已有印均为空回调。
    let end_wave = r.hp.dead && getJob(env) == crate::jobs::constants::job::SWORDMAN && r.common_skills.active(super::swordman::buff::DOT_AREA);
    advance_maintain_mp(r, env, usage, end_wave)?;
    if end_wave {
        stop_sustain(r, env, super::swordman::buff::DOT_AREA)?;
    }
    r.advance_defense_events(false)?;
    if let Some(s) = &mut r.common_skills.sustain {
        let now = r.resources.now_ms;
        let elapsed = now.wrapping_sub(s.last).max(0);
        s.last = now;
        let total = f64::from(s.fraction)
            + f64::from(s.per_second) * f64::from(elapsed) * f64::from(0.001f32);
        let cost = crate::numeric::truncate_i32(total);
        s.fraction = (total - f64::from(cost)) as f32;
        let skill = s.skill;
        let end = r.hp.dead || r.hp.value <= cost;
        if IsMyControlObject(r) && !r.hp.dead && cost > 0 {
            r.request_hp((r.hp.value - cost).max(1), end)?;
        }
        if end {
            stop_sustain(r, env, skill)?;
        }
    }
    let now = r.resources.now_ms;
    r.common_skills.tick(now, r.height, r.hp.dead)?;
    r.advance_protection(objects, particles)?;
    if matches!(getJob(env), crate::jobs::constants::job::GUNNER | crate::jobs::constants::job::AT_GUNNER) {
        super::gunner::launcher::advance_buff(r, fx)?;
    }
    r.sync_weapon_effects();
    if !r.common_skills.blessing_layers.is_empty() {
        r.advance_blessings(now)?;
    }
    let c = &mut r.common_skills;
    // 5B84F0 仅跨越启动延迟时创建一次跟随光效，5B7D80 另在每次安装 ATK 时加属性。
    for v in &mut r.resources.enchantments {
        if v.begin_light_visual(now) { c.visuals.push(c.visual(9,now,r.height/2,None)?); }
    }
    // 4EF2A4..4EF3A6 与头顶附加动画不同，霸体光效创建后留在命中地点。
    for (start, position, right, height) in c.armor_hits.drain(..) {
        let mut effect = c.clips[8].CreatePooledObject(start, position, right)?;
        effect.scale = height as f32 * f32::from_bits(0x3bea0ea1);
        objects.effects.push(effect);
    }
    if let Some(v) = &mut c.attached {
        ProcAnimation(&mut v.animation, now)?;
        if IsEnd(&v.animation) {
            c.attached = if c.preparing.is_some() {
                Some(c.visual(1, now, r.height + ICON_SPACING, None)?)
            } else {
                None
            };
        }
    }
    if !IsMyControlObject(r) || crate::global::state::GetPauseType(&r.movement) == PauseKind::Full {
        return Ok(());
    }
    let done = match GetState(&r.action) {
        CharacterState::Buff => r
            .resources
            .motions
            .motion_snapshot()
            .is_some_and(|m| m.finished),
        CharacterState::QuickStanding => {
            r.common_skills.quick.finished(&r.resources, env, held)
        }
        _ => false,
    };
    if done {
        AddSetStatePacketActiveObject(&mut r.queue, CharacterState::Standing, vec![], 0, true);
    }
    Ok(())
}

#[cfg(test)]
include!("common/throw_test.rs");

/// 4E7CC0 的候选表由所在房间提供，角色间只传目标身份及本次施放的效果。
pub struct PartyEffect {
    pub(super) priest: Option<super::priest::blessing::Blessing>,
    pub(super) nen:Option<super::fighter::nen_buff::Personal>,
    pub(crate) recovery_visual: Option<Box<RecoveryVisual>>,
    pub target:[u16;2],
    pub(crate) skill:i32,
    pub(crate) changes:Vec<ChangeStatus>,
    pub(crate) duration:i32,
    pub(crate) restore:Option<crate::character::equipment_effects::Restore>,
    pub(crate) sound:&'static str,
    pub(super) bullets:Option<super::gunner::ammo::BulletBuff>,
}

impl CharacterRuntime {
    /// 4DBD00 筛选未死亡的友方，按席位顺序登记，排除离场玩家。
    pub fn set_party_targets(&mut self,targets:impl IntoIterator<Item=([u16;2],[i32;3])>){
        self.common_skills.party_jobs = [None; 4];
        let list=&mut self.common_skills.party_targets;
        list.clear();
        list.extend(targets.into_iter().take(4));
    }

    /// 技能真正产生待交付受体时才收集角色，空读条无需逐帧遍历房间。
    pub fn has_party_effect(&self) -> bool {
        self.common_skills.party_effect.is_some() || !self.common_skills.party_deliveries.is_empty()
            || !self.common_skills.priest_gifts.is_empty()
    }

    /// 目标释放阶段提交一次，场景负责分派到本地控制者或其队伍副本。
    pub fn take_party_effect(&mut self)->Option<PartyEffect>{
        self.common_skills.party_effect.take().or_else(||self.common_skills.party_deliveries.pop_front())
    }

    /// 由目标自身的能力链和回血队列结算，死亡及已离场角色不承接效果。
    pub fn apply_party_effect(&mut self,effect:PartyEffect,now:i32)->bool{
        self.apply_personal_effect(effect, now, false)
    }

    /// 目标等于施放者时才能将本次属性归入自身技能，不能以技能编号相同推断。
    pub(super) fn apply_personal_effect(&mut self,mut effect:PartyEffect,now:i32,own:bool)->bool{
        if self.hp.dead || self.network_identity!=Some(effect.target){return false;}
        if let Some(buff)=effect.priest {return buff.apply(self,now).is_ok();}
        if let Some(buff)=effect.nen {return buff.apply(self,now,own).is_ok();}
        if let Some(buff)=effect.bullets {return buff.apply(self,now).is_ok();}
        let c=&mut self.common_skills;
        if let Some(visual)=effect.recovery_visual {
            if c.begin_recovery(visual,now,self.height).is_err(){return false}
            c.personal_changes(0xb1,effect.skill,now,effect.duration,effect.changes,own).dispellable=false;
        } else {
            c.personal_changes(0x36,effect.skill,now,effect.duration,effect.changes,own);
        }
        if let Some(restore)=effect.restore.take(){self.damage.delayed.push(restore);}
        if !effect.sound.is_empty(){self.resources.play(effect.sound);}
        true
    }
}

/// 4E0560 与 4ED7B0 使用同一份目标快照。方向顺序为左、右、上、下。
pub struct PersonalCast {
    pub skill: i32,
    pub targets: [Option<([u16; 2], i32)>; 4],
    pub range: i32,
}

impl CharacterRuntime {
    /// 4E8F24 进入选择时固定方向，期间离场的席位不再分配给其他角色。
    pub(crate) fn begin_personal_cast(&mut self) {
        let c = &mut self.common_skills;
        c.cast_targets = [None; 4];
        for (direction, &(id, _)) in [2, 1, 3, 0].into_iter().zip(&c.party_targets) {
            c.cast_targets[direction] = Some(id);
        }
    }

    /// 4E070D 按角色当前位置核算距离，界面和输入各自使用原指令的边界条件。
    pub fn personal_cast(&self) -> Option<PersonalCast> {
        use crate::character::state::CastingPhase;
        let cast = self.casting?;
        if self.hp.dead
            || GetState(&self.action) != CharacterState::Casting
            || cast.phase != CastingPhase::Recovery
        {
            return None;
        }
        let range = cast.target_range?;
        let targets = self.common_skills.cast_targets.map(|target| {
            let id = target?;
            let (_, pos) = self.common_skills.party_targets.iter().find(|(owner, _)| *owner == id)?;
            Some((id, crate::global::motion::GetDistanceObject(self.position(), *pos, false)))
        });
        Some(PersonalCast {skill: cast.skill, targets, range})
    }
}

/// 4ED7DB 查询本次按下，4ED814 要求严格小于范围。攻击、增益及再次发动技能对自身释放。
pub(super) fn select_party_target(r:&mut CharacterRuntime, env:&mut PlayerSkillEnvironment) -> Result<()> {
    let Some(cast) = r.personal_cast() else { return Ok(()) };
    if !IsMyControlObject(r) || crate::global::state::GetPauseType(&r.movement) == PauseKind::Full {return Ok(());}
    for (key, target) in [2, 3, 0, 1].into_iter().zip(cast.targets) {
        if let Some((id, distance)) = target
            && IsDownKey(&r.checker, key, true)
        {
            if distance < cast.range {
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::Casting,
                    vec![crate::character::casting::args::CASTING, i32::from(id[1])],
                    0,
                    true,
                );
                return Ok(());
            }
            // 4ED835 只提示本次按下对应的队员，选择阶段仍继续计时。
            env.outputs.push(crate::character::player_skill_environment::PlayerSkillOutput::OutOfRange(id));
            break;
        }
    }
    if [r.bindings.attack, r.bindings.buff]
        .into_iter()
        .any(|i| IsEnterCommand(&r.checker.commands[i]))
        || r.skill_input
            .match_skill(cast.skill, &mut r.skills, &r.checker, None, env)?
            .is_some()
    {
        AddSetStatePacketActiveObject(&mut r.queue, CharacterState::Casting, vec![crate::character::casting::args::CASTING], 0, true);
    }
    Ok(())
}

#[cfg(test)]
include!("common_test.rs");
