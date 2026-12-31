//! 4EE23D..4EE5F0 的公共技能输入、状态 14/15 和附加对象。
use crate::global::animation::{GetAnimationFrameIndex, GetCurrentAnimation, IsEnd, ProcAnimation};
use crate::global::attack::{GetAttackType, GetCurrentAttackBonusRate};
use crate::global::input::{IsDownKey, IsEnterCommand};
use crate::global::object::{GetCastSpeed, GetDirection, GetState, IsMyControlObject, getJob};
use crate::global::skill::{
    GetAttackBonusRate, GetCastTime, GetIntData, GetLevelData, GetSkill, GetSkillLevel,
};
use crate::global::state::AddSetStatePacketActiveObject;
use super::{basic, player::PlayerCharacter};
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
    input::KeyBinding,
    passive_object::EffectClip,
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::{Archive, equipment::ChangeStatus};
use std::collections::BTreeSet;
mod area;
mod linked;
mod status;
pub(crate) use area::{AreaChange, TimedIcon, reduce_damage};

// FCD974 的实际查询顺序，受身蹲伏由倒地状态另行查询。
const BUFFS: [i32; 3] = [176, 175, 180];
pub(super) const QUICK: i32 = 190;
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
    slot: Option<i32>,
    /// 未注册图标或已经进入图标结束阶段时，不再发起结束闪烁。
    pub(super) ending: bool,
    pub(super) changes: Vec<ChangeStatus>,
    pub(super) weapon_wear_percent: Option<i32>,
    armor_percent: f32,
    reduction: Option<i32>,
    /// 5D1540 的零期限只按余量结束，5CC110 的非零期限同时限制余量和时间。
    pub(super) stock: Option<i32>,
    /// 施放时由技能列算出的实参，读取消费者不再受换装或重新学技能影响。
    pub(super) parameters: [i32; 2],
    pub(super) reference_hp: bool,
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
    pub(super) awaiting_tiger: bool,
    pub(super) pending_taunt: Option<super::fighter::brawler::Taunt>,
    pub(crate) taunt: Option<super::fighter::brawler::Taunt>,
    pub(crate) dispel: Option<super::mage::buffs::Dispel>,
    pub(crate) sacrifice: Option<super::mage::summoner_support::Sacrifice>,
    /// 5DB6D0 受击回调给跟随中的召唤物指定实际攻击者，命中与掉血是两个时点。
    pub(crate) follow_contact: Option<(i32, crate::action::Key)>,
    close_follow: bool,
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
    pub(crate) status_scan: Option<(i32, usize)>,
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
    pub(crate) preparing_item: Option<dnf_protocol::avatar::Cell>,
    /// 首次投掷出手后才能再次交给投掷入口。第二次准备不再登记下一次。
    repeat_throw: Option<(u32, dnf_pvf::equipment::ThrowItem)>,
    repeated_cooldown: Option<u32>,
    /// 4E8D69 限制未决次数。4891BE 的类型 8 只在频道收到结果后依次出队。
    throw_limit: usize,
    pending_throws: std::collections::VecDeque<(dnf_protocol::avatar::Cell, i32)>,
    pub(crate) released_item: Option<dnf_pvf::equipment::ThrowItem>,
    pub(crate) mastery_target: Option<[u16; 2]>,
    pub(crate) armor_hits: Vec<(i32, [i32; 3], bool, i32)>,
    keys: Vec<KeyBinding>,
    hold: [i32; 2],

}

/// 784317、6DD00A、707E66、735D85、75D898 依次写 +2D40、+2D44、+2D48。
pub(crate) fn throw_origin(job: i32) -> (i32, i32, usize) {
    match job {
        1 => (65, 50, 1),
        2 => (44, 65, 2),
        5 => (60, 50, 2),
        3 | 4 => (43, 60, 1),
        _ => (44, 65, 1),
    }
}

impl PlayerCharacter {
    /// 58B66A 请求准备动作。缺失 OBJ 或 PTL 的物品不扣库存。
    pub fn prepare_throw(
        &mut self,
        pvf: &Archive,
        cell: dnf_protocol::avatar::Cell,
        item: &dnf_pvf::equipment::ThrowItem,
    ) -> Result<bool> {
        if !self.can_throw_item()
            || !IsMyControlObject(&self.runtime)
            || self.runtime.hp.dead
            || self.runtime.common_skills.preparing_item.is_some()
            || self.throw_pending()
        {
            return Ok(false);
        }
        let index = item.values[0];
        if index != 0
            && crate::passive_object::ObjectDefinition::load(pvf, index.try_into()?).is_err()
            || (!item.particle.is_empty()
                && crate::passive_object::load_motion(pvf, &item.particle).is_err())
        {
            return Ok(false);
        }
        if !self.request_throw(cell, item) {
            return Ok(false);
        }
        self.runtime.common_skills.repeat_throw = self.double_throw_active(item).then(|| (cell.id, item.clone()));
        Ok(true)
    }

    /// 58B5DD…58B766 两次进入都重新取速。默认 +4C8(3) 扣除武器攻速，STK 第五项为一才走 4C9520 施放速度。
    fn request_throw(&mut self, cell: dnf_protocol::avatar::Cell, item: &dnf_pvf::equipment::ThrowItem) -> bool {
        let [_, _, prepare, release, casting, percent] = item.values;
        let stats = &self.runtime.resources.attributes;
        let speed = if casting == 1 {
            GetCastSpeed(stats)
        } else {
            stats.jump_attack_speed
        };
        let rate = speed.wrapping_mul(percent) / 100;
        let args = vec![
            0,
            item.style,
            cell.id as i32,
            prepare,
            release,
            0,
            0,
            0,
            rate,
            rate,
        ];
        if rate <= 0
            || !AddSetStatePacketActiveObject(
                &mut self.runtime.queue,
                CharacterState::Casting,
                args,
                0,
                true,
            )
        {
            return false;
        }
        self.runtime.common_skills.preparing_item = Some(cell);
        self.runtime.common_skills.throw_limit =
            1 + usize::from(GetState(&self.runtime.action) == CharacterState::Casting);
        true
    }

    /// 频道拒绝首投后该次动作没有交付物品，清掉与本次确认关联的复投。
    fn reject_throw(&mut self, id: u32) {
        let repeat = &mut self.runtime.common_skills.repeat_throw;
        if repeat.as_ref().is_some_and(|(first, _)| *first == id) {
            *repeat = None;
        }
    }

    /// 背包在途的类型 8 允许同一动作复投，其他手动背包命令须等待余量。
    pub fn throw_pending(&self) -> bool {
        !self.runtime.common_skills.pending_throws.is_empty()
    }

    /// 4891BE 只在命令交给频道后登记。保留出手时刻，防止两条回复同帧返回时第二条 18 被误判重放。
    pub fn sent_throw(&mut self, cell: dnf_protocol::avatar::Cell, at: i32) {
        self.runtime.common_skills.pending_throws.push_back((cell, at));
    }

    /// 417AA0 后按顺序核销。换房前的回复仍更新背包，不能在新房补发物件。
    pub fn finish_throw(&mut self, cell: dnf_protocol::avatar::Cell, at: i32, ok: bool) -> bool {
        let pending = &mut self.runtime.common_skills.pending_throws;
        if pending.front() != Some(&(cell, at)) {
            return false;
        }
        pending.pop_front();
        if !ok {
            self.reject_throw(cell.id);
        }
        ok
    }

    /// 6F65F1 仅格斗家样式一的物品允许重复，技能和放置式投掷不参与。
    pub fn double_throw_active(&self, item: &dnf_pvf::equipment::ThrowItem) -> bool {
        item.style == 1 && self.fighter.is_some()
            && self.runtime.common_skills.active(super::fighter::DOUBLE_THROW)
    }

    /// 6E2E2F 清旧冷却，4E8D23 由下一次准备动作重启本机背包时钟。
    pub fn take_repeated_cooldown(&mut self) -> Option<u32> {
        self.runtime.common_skills.repeated_cooldown.take()
    }

    /// 6E2D45..6E2E44 出手阶段结束时再次使用同一投掷物，下一次出手仍须通过频道库存检查。
    pub(super) fn repeat_throw(&mut self) {
        let r=&mut self.runtime;
        if r.common_skills.repeat_throw.is_none() || !IsMyControlObject(r) {return;}
        let Some(cast)=r.casting.filter(|c| GetState(&r.action)==CharacterState::Casting && c.item_style==1 && !r.hp.dead
            && r.common_skills.active(super::fighter::brawler::DOUBLE_THROW)) else {
            r.common_skills.repeat_throw=None;
            return;
        };
        if cast.phase!=crate::character::state::CastingPhase::Casting || crate::global::state::GetPauseType(&r.movement)==PauseKind::Full
            || r.resources.GetStateTimer()<cast.getThrowShootTime() {return;}
        if let Some((id, item)) = r.common_skills.repeat_throw.take()
            && cast.skill == id as i32 && r.common_skills.preparing_item.is_none()
            && let Some((cell, _)) = self.skill_environment.inventory.throw_slot(id)
            && self.request_throw(cell, &item) {
            self.runtime.common_skills.repeated_cooldown = Some(id);
        }
    }

    /// 4E231B 出手帧只允许一次频道使用，受击取消时撤销等待。
    pub fn release_throw(&mut self) -> Option<dnf_protocol::avatar::Cell> {
        use crate::character::state::CastingPhase;
        let r = &mut self.runtime;
        let cell = r.common_skills.preparing_item?;
        if let Some(cast) = r.casting.filter(|cast| {
            GetState(&r.action) == CharacterState::Casting
                && cast.skill == cell.id as i32
                && !r.hp.dead
        }) {
            let (_, _, threshold) = throw_origin(getJob(&self.skill_environment));
            if cast.phase == CastingPhase::Preparing
                || (cast.item_style == 1
                    && GetCurrentAnimation(&r.resources.motions)
                        .and_then(|(_, a)| GetAnimationFrameIndex(a))
                        .is_none_or(|i| i < threshold))
            {
                return None;
            }
            r.common_skills.preparing_item = None;
            // 4ED61E 对已找到的第一堆比较未决数，不跳到另一堆。4890BD 还检查本次动作上限。
            let count = r.common_skills.pending_throws.len();
            if let Some((slot, amount)) = self.skill_environment.inventory.throw_slot(cell.id)
                && amount as usize > count && count < r.common_skills.throw_limit {
                return Some(slot);
            }
            r.common_skills.repeat_throw = None;
            AddSetStatePacketActiveObject(&mut r.queue, CharacterState::Standing, vec![], 0, true);
            return None;
        }
        r.common_skills.preparing_item = None;
        None
    }

    /// 4E2382 频道确认后按创建顺序提交 18h、15h、11h。远端仅登记一次 STK 许可。
    pub fn use_throw(
        &mut self,
        pvf: &Archive,
        item: &dnf_pvf::equipment::ThrowItem,
        seat: u8,
        now: i32,
        remote: bool,
    ) -> Result<()> {
        use crate::passive_object::{ObjectDefinition, ObjectSpawn, load_motion};
        if item.values[0] == 0 {
            return Ok(());
        }
        if remote {
            self.runtime.common_skills.released_item = Some(item.clone());
            return Ok(());
        }
        let owner = self
            .runtime
            .network_identity
            .context("missing throw owner")?;
        let net = dnf_protocol::peer::passive_network(seat);
        let [index, level, ..] = item.values;
        let (dx, dz, _) = if item.style == 0 {
            (0, 0, 0)
        } else {
            throw_origin(getJob(&self.skill_environment))
        };
        let right = GetDirection(&self.runtime.resources) == MovementDirection::Right;
        let [x, y, z] = self.runtime.position();
        let pos = [
            x + if right { dx } else { -dx },
            y,
            z + if item.style == 2 { 0 } else { dz },
        ];
        let spawn = ObjectSpawn {
            definition: ObjectDefinition::load(pvf, index.try_into()?)?.into(),
            level,
            master: Some(crate::action::Key::Character(owner)),
        };
        let id = if item.particle.is_empty() {
            self.objects
                .send_child(owner, net, spawn, pos, right.into(), now)?
        } else {
            self.objects.create_moving(
                spawn,
                load_motion(pvf, &item.particle)?,
                pos,
                right,
                now,
                Some((owner, net)),
            )?
        };
        let identity = [net, id as u16];
        self.objects.published.insert(identity);
        if item.style != 0 && let Some(p) = self.throw_mastery(identity, None)? {
            self.objects.queue_throw_mastery(p);
        }
        Ok(())
    }

    /// 944F0D 用本地 STK 校验编号、等级、轨迹和所属者后才实例化。
    pub fn receive_throw(
        &mut self,
        pvf: &Archive,
        body: &[u8],
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        use dnf_protocol::peer::{
            ParticleMovement, PassiveObjectPacket, StationaryObjectPacket, passive_network,
        };
        let Some(item) = &self.runtime.common_skills.released_item else {
            return Ok(false);
        };
        let owner = self
            .runtime
            .network_identity
            .context("missing throw owner")?;
        let [index, level, ..] = item.values;
        let valid = |id: [u16; 2], n: u16, l: i32| {
            id[0] == passive_network(seat) && index == i32::from(n) && l == level
        };
        let target = if item.particle.is_empty() {
            let Ok(p) = StationaryObjectPacket::<0>::decode_body(body) else {
                return Ok(false);
            };
            if p.owner != Some(owner)
                || !p.direction.horizontal()
                || !valid(p.identity, p.index, p.parameter)
                || self
                    .objects
                    .instances
                    .iter()
                    .any(|o| o.local_identity() == p.identity)
            {
                return Ok(false);
            }
            self.objects.create_stationary(
                crate::passive_object::ObjectDefinition::load(pvf, index.try_into()?)?.into(),
                p.position.map(i32::from),
                p.direction.initial_right(),
                level,
                now,
                (p.identity[0], Some(p.identity[1])),
            )?;
            p.identity
        } else {
            let Ok(p) = PassiveObjectPacket::<ParticleMovement>::decode_particle(body) else {
                return Ok(false);
            };
            if p.owner != owner
                || !p.data.is_empty()
                || p.secondary != [u16::MAX, 0]
                || !valid(p.identity, p.index, p.parameter)
                || !self.objects.accept_moving(
                    pvf,
                    &p,
                    &item.particle,
                    Some(crate::action::Key::Character(owner)),
                    now,
                )?
            {
                return Ok(false);
            }
            p.identity
        };
        self.runtime.common_skills.mastery_target = (item.style != 0).then_some(target);
        self.runtime.common_skills.released_item = None;
        Ok(true)
    }

    /// 只允许刚收到的本人投掷物叠加一次 11h。
    pub fn receive_throw_bonus(
        &mut self,
        p: dnf_protocol::peer::ThrowMasteryPacket,
    ) -> Result<bool> {
        if self.runtime.common_skills.mastery_target != Some(p.identity)
            || self.throw_mastery(p.identity, Some(p.bonus))?.is_none()
        {
            return Ok(false);
        }
        self.runtime.common_skills.mastery_target = None;
        Ok(true)
    }

    /// 4DC7D0 的状态门。普攻中必须同时开放取消且持有 171。
    pub fn can_throw_item(&self) -> bool {
        let r = &self.runtime;
        matches!(
            GetState(&r.action),
            CharacterState::Standing | CharacterState::Running
        ) || (GetState(&r.action) == CharacterState::NormalAttack
            && r.common_skills.cancel_requested
            && GetSkillLevel(&r.skills, 171) > 0)
    }

    /// 4E238A..4E23F6 对本次生成的实例使用投掷精通，远端只核对等级列，不再扣费。
    pub(crate) fn throw_mastery(
        &mut self,
        identity: [u16; 2],
        received: Option<i16>,
    ) -> Result<Option<dnf_protocol::peer::ThrowMasteryPacket>> {
        let Some(attack) = self
            .objects
            .instances
            .iter_mut()
            .find(|o| o.local_identity() == identity && !o.dead)
            .and_then(|o| o.attack.as_mut())
        else {
            return Ok(None);
        };
        let Some(skill) = GetSkill(&self.runtime.skills, 177).filter(|s| s.level > 0) else {
            return Ok(None);
        };
        if received.is_none()
            && !self.usage.try_use_skill(
                177,
                Some(skill),
                crate::character::skill_use::SkillUseOptions {
                    show_alerts: true,
                    consume_mp: true,
                    consume_items: true,
                },
                &mut self.skill_environment,
            )?
        {
            return Ok(None);
        }
        let bonus = GetAttackBonusRate(skill, 0, None) as i16;
        if received.is_some_and(|v| v != bonus) {
            return Ok(None);
        }
        attack.damage_bonus = GetCurrentAttackBonusRate(attack).wrapping_add(i32::from(bonus));
        Ok(Some(dnf_protocol::peer::ThrowMasteryPacket {
            identity,
            bonus,
        }))
    }
}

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
    if getJob(env) == 0 {
        super::swordman::techniques::asura::stop(r, id);
    }
    if GetSkillLevel(&r.skills, id) > 0 {
        r.skills.start_cool_time(id, crate::skill::CoolTimeRequest {
            level:-1, multiplier:1., duration_override_ms:None, now_ms:r.resources.now_ms,
        }, Some(&mut env.owner()))?;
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
        self.awaiting_tiger=false;
        self.pending_taunt=None;
        self.repeat_throw=None;
        self.repeated_cooldown=None;
        self.preparing_item=None;
        self.pending_throws.clear();
        self.released_item=None;
        self.mastery_target=None;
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
    /// 快速起身的持续时间沿用当前等级写入的原最大按住时长。
    pub(super) fn quick_standing_limit(&self) -> i32 {
        self.hold[1]
    }
    /// 5C4A08 → B48BA0 的保护消息和装备共用 4BE277，不修改角色装备的持续时间。
    pub fn protection_alpha(&self) -> Option<u8> {
        (self.phased || self.recovering_fountain()).then_some(crate::character::equipment_effects::buff::PROTECTION_ALPHA)
    }

    /// 78AF1A、4770B0 直接附加一个限时能力变化，不经过施法准备和头顶图标。
    #[cfg(test)]
    pub(crate) fn timed_change(&mut self, skill: i32, now: i32, duration: i32, change: ChangeStatus) {
        self.timed_changes(skill, now, duration, vec![change]);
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
            order: crate::character::appendage_order(),
            status: None,
            category:0,bound:true,particle:None,reduction:None,
            stock: None, parameters: [0; 2], reference_hp: false,
            clear_on_death: false,
            dispellable: false,
            skill, start: now, duration, changes,
            slot: None, icon: 0, ending: true, armor_percent: 0., weapon_wear_percent: None,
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

    /// 4C1C82 在写入延时伤害或直接请求 HP 前按附加次序逐项调整伤害。
    pub(crate) fn adjust_damage(&self, damage:i32)->i32 {
        self.active.iter().filter_map(|s|s.reduction).fold(damage,area::reduce_damage)
    }
    /// 5B5C4D 粒子跟随实际属性附加，不改变其 +40 死亡回调或 +52 驱散位。
    pub(super) fn attach_foreign_particle(&mut self,order:u64,source:std::sync::Arc<crate::particle_scene::GraphicSource>){
        if let Some(effect)=self.active.iter_mut().find(|e|e.order==order){
            effect.particle=Some(Box::new((source,None)));
        }
    }
    /// 4C5DB0 的其他伤害附加存在时提供相同顺序的 5CC270 记录。
    pub(crate) fn damage_reductions(&self)->impl Iterator<Item=(u64,i32)> + '_ {
        self.active.iter().filter_map(|s|s.reduction.map(|p|(s.order,p)))
    }

    /// 7369C9 → 578F40，满层时只移除最早的一份，粒子发射器同其所属状态一起回收。
    pub(super) fn attach_whip(&mut self,effect:super::mage::melee::WhipEffect,now:i32) {
        if effect.duration<=0 {return;}
        self.make_category_room(11, effect.limit, now);
        let state=self.append_projection(20,now,effect.duration,effect.changes);
        state.category=11;
        state.bound=false;
        state.dispellable=true;
        // DDC94C 的 +40 是空回调，鞭挞不写 4E933C 查询的 +6C，仍沿用原到期时刻。
        state.particle=Some(Box::new((effect.power,None)));
    }
    /// 579160 将已经安装的状态交给公共图标时钟，过期前由 tick 播放消失动画。
    pub(crate) fn show_timed_icon(&mut self, skill:i32, icon:i32, now:i32, height:i32)->Result<()> {
        let i=self.active.iter().rposition(|e|e.skill==skill).context("missing timed effect")?;
        self.active[i].icon=icon;
        self.icon(i, now, height, false)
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
        self.active.iter().find(|e| e.category == 0x25)
            .map(|e| (e.order, e.parameters, e.reference_hp))
    }

    /// 75BE4B 按 +4 父对象和 +68 有效位查询受体已挂接的实例，不读 +38 来源、+5C 类别或能力行。
    pub(crate) fn has_live_appendage(&self) -> bool {
        !self.active.is_empty() || self.sustain.is_some() || self.super_armor.has_live_appendage()
    }

    /// 579AD0 只计仍挂接的类别，供同队 APC 的技能条件读取。
    pub(crate) fn has_buff_category(&self, category: u8) -> bool {
        self.active.iter().any(|e| e.category == i32::from(category))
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

    /// 主体附加层被打断时撤下，独立场景动画继续播放。
    pub fn visuals(&self) -> impl Iterator<Item = &Visual> {
        self.attached.iter().chain(&self.visuals)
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

    /// 5790D0 选最小空闲位置，579160/579400 分别创建三层和两层动画。
    fn free_icon_slot(&self) -> i32 {
        let recovery = self.recovery_visual.as_ref()
            .and_then(|effect| effect.layers.as_ref()?.slot());
        let protection = self.mp_protection_icon.as_ref().and_then(|effect| effect.1.slot());
        let mut slot = 0;
        while recovery == Some(slot) || protection == Some(slot)
            || self.active.iter().any(|v| v.slot == Some(slot))
        {
            slot += 1;
        }
        slot
    }
    /// 7520C8 将图标交给恢复对象，退场取恢复结束时间。
    pub(crate) fn begin_recovery(&mut self,mut visual:Box<RecoveryVisual>,now:i32,height:i32)->Result<()> {
        visual.layers=Some(TimedIcon::start(self,visual.icon,now,height,self.free_icon_slot())?);
        self.recovery_visual=Some(visual);
        Ok(())
    }
    /// 共享图标按附加对象顺序占用头顶空位。
    fn icon(&mut self, index: usize, now: i32, height: i32, ending: bool) -> Result<()> {
        let slot=self.free_icon_slot();
        let z = height + (slot + 1) * ICON_SPACING;
        self.active[index].slot = Some(slot);
        self.active[index].ending = ending;
        let icon = self.active[index].icon;
        area::icon_layers(&self.clips, &mut self.visuals, now, z, icon, ending)
    }

    /// 578EA0 在剩余 1200 毫秒开始退出动画，能力仍保留到实际期限。
    fn tick(&mut self, now: i32, height: i32, dead: bool) -> Result<()> {
        if self.mp_protection_icon.is_some() {
            let slot = self.free_icon_slot();
            if let Some((end, icon)) = self.mp_protection_icon.as_deref_mut() {
                if dead || end.wrapping_sub(now) <= 0 {
                    self.mp_protection_icon = None;
                } else {
                    icon.advance(now, *end, height, slot)?;
                }
            }
        }
        let slot=if self.recovery_visual.is_some(){self.free_icon_slot()}else{0};
        if let Some(recovery)=&mut self.recovery_visual {
            if dead || now.wrapping_sub(recovery.end)>=0 {
                self.recovery_visual=None;
            } else {
                recovery.advance(now)?;
                if let Some(icon)=&mut recovery.layers {icon.advance(now,recovery.end,height,slot)?;}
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
            let age = now.wrapping_sub(v.start);
            if age >= 1000 && !v.ending {
                v.slot = None;
            }
            if age >= v.duration - 1200 && age < v.duration && v.slot.is_none() && !v.ending {
                self.icon(i, now, height, true)?;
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
        changes.extend(skills.active.iter().flat_map(|s| &s.changes).filter(|c| c.kind == 35).cloned());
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
            advance_maintain_mp(self, true)?;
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
        let icon = TimedIcon::start(skills, 0x25, now, self.runtime.height, skills.free_icon_slot())?;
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
        let mut keys = vec![];
        if input
            .input
            .match_skill(
                QUICK,
                input.skills,
                input.checker,
                Some(&mut keys),
                input.environment,
            )?
            .is_some()
            && basic::request_matched_skill(
                input,
                queue,
                QUICK,
                CharacterState::QuickStanding,
                &[QUICK],
            )?
        {
            common.keys = keys;
        }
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

/// 4E937E 和 4E940B 在接收端验证技能与等级，再切换主体并安装动作速率。
pub(super) fn enter(player: &mut PlayerCharacter, request: &StateRequest) -> Result<()> {
    let buff = request.state == CharacterState::Buff;
    // 7535A5 取向量第二项；中断或换动作不能在准备阶段提前解除跟随。
    let (id, close_follow) = match request.arguments.as_slice() {
        [30, flag @ (0 | 1)] if buff && getJob(&player.skill_environment) == 3 => (30, *flag == 0),
        &[id] if id != 30 || getJob(&player.skill_environment) != 3 => (id, false),
        _ => anyhow::bail!("invalid common skill state"),
    };
    ensure!(
        if buff {
            BUFFS.contains(&id) || player.skill_environment.job==4 && matches!(id,47|48) || player.skill_environment.job==3 && matches!(id,2|29|30|37|40|89|90)
                || matches!(player.skill_environment.job, 2 | 5) && super::gunner::ammo::accepts(id)
                || player.skill_environment.job==1 && super::fighter::buff::accepts(id) || (player.skill_environment.job == 0
                && super::swordman::buff::accepts(id))
        } else {
            id == QUICK
        },
        "invalid common skill"
    );
    let r = &mut player.runtime;
    let s = GetSkill(&r.skills, id)
        .filter(|s| s.level > 0)
        .context("unlearned common skill")?;
    let env = &mut player.skill_environment;
    let res = &mut r.resources;
    let now = res.now_ms;
    let action = if buff {
        ActionMotion::Buff
    } else {
        ActionMotion::Sitting
    };
    let body = res
        .motions
        .body_motion(action, 0)
        .context("missing common skill motion")?;
    r.character.begin_common_entry(GetState(&r.action), res);
    r.action.begin_common_entry(res);
    res.install_attack_info(None)?;
    res.motions.setCurrentAnimation(Some(body))?;
    let c = &mut r.common_skills;
    if buff {
        let ms = GetCastTime(s, env);
        ensure!(ms > 0, "invalid buff casting time");
        let duration = GetCurrentAnimation(&res.motions)
            .context("missing buff animation")?
            .1
            .clip
            .duration_ms();
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        r.movement
            .set_directions([MovementDirection::Stopped; 2], false, &mut r.physics, res)?;
        r.movement.SetStaticSpeedInfo(
            [0, 4],
            [1000; 2],
            [1., duration as f32 / ms as f32],
            &mut r.physics,
            res,
        )?;
        c.gauge_ms = Some(duration);
        c.preparing = Some(id);
        c.close_follow=close_follow;
        c.attached = Some(c.visual(0, now, r.height + ICON_SPACING, None)?);
        res.play("MOON_CURTAIN_LIGHT");
        if getJob(env) == 0 {
            super::swordman::buff::start(id, res);
        }
        if getJob(env) == 3
            && !close_follow
            && let Some(voice) = super::mage::buffs::voice(id, c.substitute_hp.is_some())
        {
            res.play(voice);
        }
        if getJob(env) == 1 {
            super::fighter::buff::start(id, res);
        }
        if getJob(env) == 2 && id == 62 {
            super::gunner::launcher::buff_layers(
                &mut player.effects,
                now,
                Some(res.animation_percent),
            )?;
        }
        if matches!(getJob(env), 2 | 5) {
            super::gunner::ammo::start(id, res, getJob(env) == 5);
        }
        if getJob(env) == 4 && matches!(id, 47 | 48) {
            let own = player.exorcist.as_ref().context("missing Chakra layers")?;
            own.magic.start_chakra(r, &mut player.effects, id)?;
        }
    } else {
        c.hold = [
            GetIntData(s, 0, Some(env)),
            GetLevelData(s, 0, s.level, Some(env)),
        ];
        r.setEnableDamageBox(false);
        let c = &mut r.common_skills;
        c.attached = Some(c.visual(7, now, ICON_SPACING, None)?);
        c.attached.as_mut().unwrap().offset[0] = -ICON_SPACING;
    }
    basic::finish_motion(
        r,
        ActionEntryRequest {
            state: request.state,
            arguments: request.arguments.clone(),
            reset_state_timer: true,
            reset_body_motion: true,
        },
    )
}

/// 4E8976 只有切回站立才结算，4E7290 重新取实际等级和各列修正。
pub(super) fn exit(player: &mut PlayerCharacter, request: &StateRequest) -> Result<()> {
    let next = request.state;
    // 4EA190 往非空列表加新技能前，按旧列表补齐不足一次扫描的时间。
    if getJob(&player.skill_environment) == 0
        && (next == CharacterState::Standing
            && player.runtime.common_skills.preparing == Some(super::swordman::buff::DOT_AREA)
            || next == CharacterState::Casting && request.arguments == [1]
                && player.runtime.casting.is_some_and(|c| c.skill == 47))
    {
        advance_maintain_mp(player, true)?;
    }
    let r = &mut player.runtime;
    let env = &mut player.skill_environment;
    let now = r.resources.now_ms;
    if GetState(&r.action) == CharacterState::QuickStanding {
        r.setEnableDamageBox(true);
        r.common_skills.keys.clear();
        r.common_skills.attached = None;
        if let Some(s) = GetSkill(&r.skills, QUICK) {
            use crate::character::runtime::DefenseEvent;
            let event = if GetIntData(s, 1, Some(env)) == 1 {
                DefenseEvent::DisableDamageBox
            } else {
                DefenseEvent::SuperArmor
            };
            let duration = GetLevelData(s, 1, s.level, Some(env));
            r.start_defense_event(event, duration)?;
        }
    }
    let c = &mut r.common_skills;
    if GetState(&r.action) != CharacterState::Buff {
        return Ok(());
    }
    c.attached = None;
    c.gauge_ms = None;
    // 换房时准备技能号已先被清除。仅撤下已有槽，不依赖尚未完成的施放号。
    if getJob(env) == 2 {
        super::gunner::launcher::buff_layers(&mut player.effects, now, None)?;
    }
    let Some(id) = c.preparing.take() else {
        return Ok(());
    };
    if next != CharacterState::Standing || r.hp.dead {
        return Ok(());
    }
    let Some(s) = GetSkill(&r.skills, id).filter(|s| s.level > 0) else {
        return Ok(());
    };
    if getJob(env) == 4 && matches!(id, 47 | 48) {
        return super::priest::exorcist_magic::finish_chakra(r, env, id);
    }
    if getJob(env) == 0 && id == super::swordman::buff::DOT_AREA {
        return super::swordman::techniques::asura::start_dot_area(r, env);
    }
    if getJob(env) == 3 && id == 30 {
        c.follow_contact = None;
        if c.close_follow {
            c.remove_effect(30);
            return Ok(());
        }
    }
    if getJob(env) == 3 && matches!(id, 89 | 90) {
        return super::mage::powder::finish_buff(r, id, &mut env.modifier);
    }
    if getJob(env) == 1 && id == super::fighter::buff::SUPER_ARMOR {
        super::fighter::buff::finish_armor(s, env, &mut c.super_armor, &mut r.resources)?;
        player.flush_super_armor()?;
        super::fighter::buff::armor_sounds(&mut player.runtime.resources);
        return Ok(());
    }
    if getJob(env) == 1 && id == super::fighter::brawler::TAUNT {
        return super::fighter::brawler::begin_taunt(player);
    }
    // 7375AE..7375BF 活动中的元素点燃重挂同一附加，保留本轮亮起的元素和当前能力行。
    let refresh_chain = getJob(env) == 3 && id == 29 && c.effect_clock(id, now).is_some();
    let mut effect = TimedEffect {
        order: crate::character::appendage_order(),
        status: None,
        category:0,bound:true,particle:None,reduction:None,
        stock:None, parameters:[0;2], reference_hp:false,
        // 4E7290 的 175/176 为 D20144，180 为 D1FDAC；两张表的 +40 均为 9A00B0。
        clear_on_death: !matches!(id,175|176|180),
        dispellable: true,
        skill: id,
        duration: 0,
        start: now,
        icon: 0,
        slot: None,
        ending: false,
        changes: Vec::new(),
        weapon_wear_percent: None,
        armor_percent: 0.,
    };
    match id {
        175 | 176 => {
            effect.duration = GetLevelData(s, 0, s.level, Some(env));
            let (kind, value, frame, sound) = if id == 175 {
                (8, GetIntData(s, 0, Some(env)), 4, "BUFF_LEAP")
            } else {
                (1, GetLevelData(s, 1, s.level, Some(env)), 5, "BUFF_INTUP")
            };
            effect.changes.push(crate::global::status::CreateChangeStatus(kind, false, value as f32));
            effect.icon = frame;
            effect.register_skill(0);
            r.resources.play(sound);
        }
        180 => {
            effect.duration = GetLevelData(s, 1, s.level, Some(env));
            effect.armor_percent = GetLevelData(s, 0, s.level, Some(env)) as f32 * 0.1;
            effect.icon = 0x15;
        }
        _ if getJob(env) == 0 => super::swordman::buff::finish(s, env, &mut effect, &mut r.resources)?,
        _ if getJob(env) == 1 => super::fighter::buff::finish(s,env,&mut effect,&mut r.resources)?,
        _ if matches!(getJob(env), 2 | 5) => {
            super::gunner::ammo::finish(s,env,&mut effect)?;
            // 728836…728878 仅在读条完成后读取四项，接收端不从自己的技能重算同伴增益。
            if id == 46 {
                c.robotics =
                    Some([1, 2, 3, 4].map(|column| GetLevelData(s, column, s.level, Some(env))));
                r.resources.play("POWER_UP");
            }
            if s.index == super::gunner::ranger::DEATH_BY_REVOLVER {r.resources.play("DEATH_BUFF");}
        }
        _ if getJob(env) == 3 => {
            if refresh_chain
                && let Some(previous) = c.active.iter_mut().find(|v| v.bound && v.skill == id)
            {
                effect.changes = std::mem::take(&mut previous.changes);
            }
            super::mage::buffs::finish(s,env,&mut effect)?;
            if id==37 {c.held_effect=Some(id);}
        }
        _ => anyhow::bail!("unknown buff skill"),
    }
    // 792379 的类别 36h 也受 FD63D8 的单份上限约束。其它职业的同号技能互不影响。
    c.active.retain(|v| !(v.bound && v.skill == id || effect.category != 0 && v.category == effect.category));
    let show_icon = !effect.ending;
    if getJob(env) == 1 && id == super::fighter::brawler::POISON {
        super::fighter::brawler::enchant(r, &mut env.modifier, effect.order, effect.duration);
    }
    let c = &mut r.common_skills;
    c.active.push(effect);
    if show_icon {
        c.icon(c.active.len() - 1, now, r.height, false)?;
        r.resources.play(ICON_SOUND);
    }
    if matches!(getJob(env), 2 | 5) && id == 62 {
        super::gunner::launcher::attach_buff(r, getJob(env) == 5)?;
    }
    if getJob(env) == 3 && !refresh_chain {
        player.finish_mage_buff(id)?;
    } else if getJob(env) == 1 {
        player.finish_fighter_buff(id)?;
        if id==79 { super::fighter::nen_buff::begin_tiger(player)?; }
    }
    Ok(())
}

/// 4E2E40、4E2F26 重新取实际等级和装备修正，所有开关共用一次 MP 请求。
pub(super) fn advance_maintain_mp(player: &mut PlayerCharacter, flush: bool) -> Result<()> {
    let r = &mut player.runtime;
    let env = &mut player.skill_environment;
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
    let available = player.usage.mp.value;
    // 77D450 两端均检查现有 MP，只有 +414 的实际 MP 请求需要控制权。
    if cost > available {
        while let Some(&(id, _)) = r.common_skills.maintain.active.last() {
            stop_sustain(r, env, id)?;
        }
    }
    if IsMyControlObject(r) && cost > 0 && !r.hp.dead {
        player.usage.mp.sendSetMpPacket((available - cost).max(0), false, env)?;
    }
    Ok(())
}

/// 4EDAB1 按主体结束位请求站立，4EE3C5 先检查最短时间，再检查按键与最长时间。
pub(super) fn advance(player: &mut PlayerCharacter, held: &BTreeSet<i32>) -> Result<()> {
    // 4CD500 的 +40 仅令杀意波动父子两项失效，波动刻印的生成器和已有印均为空回调。
    let end_wave = player.runtime.hp.dead
        && getJob(&player.skill_environment) == 0
        && player
            .runtime
            .common_skills
            .active(super::swordman::buff::DOT_AREA);
    advance_maintain_mp(player, end_wave)?;
    if end_wave {
        stop_sustain(&mut player.runtime, &mut player.skill_environment, super::swordman::buff::DOT_AREA)?;
    }
    let r = &mut player.runtime;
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
            stop_sustain(r, &mut player.skill_environment, skill)?;
        }
    }
    let now = r.resources.now_ms;
    r.common_skills.tick(now, r.height, r.hp.dead)?;
    r.advance_protection(&mut player.objects, &mut player.particles)?;
    if matches!(getJob(&player.skill_environment), 2 | 5) {
        super::gunner::launcher::advance_buff(r, &mut player.effects)?;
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
        player.objects.effects.push(effect);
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
    if !r.controlling || crate::global::state::GetPauseType(&r.movement) == PauseKind::Full {
        return Ok(());
    }
    let done = match GetState(&r.action) {
        CharacterState::Buff => r
            .resources
            .motions
            .motion_snapshot()
            .is_some_and(|m| m.finished),
        CharacterState::QuickStanding => {
            let age = r.resources.GetStateTimer();
            age >= c.hold[0]
                && (age >= c.hold[1]
                    || !player.skill_environment.bindings.all_down(
                        &c.keys,
                        held,
                        &r.resources.shortcut_down,
                    ))
        }
        _ => false,
    };
    if done {
        AddSetStatePacketActiveObject(&mut r.queue, CharacterState::Standing, vec![], 0, true);
    }
    Ok(())
}

/// 对照 4E6EC1、4E238A 与 94427E 核对被动重算、投掷出手、复制和一次性加成。
#[test]
fn common_skill_passives_and_throw() -> Result<()> {
    use crate::character::{casting::Casting, equipment::EquipmentBonuses};
    use dnf_protocol::{avatar::Cell, peer::*};
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&a)?;
    let cell = Cell { slot: 3, id: 6001 };
    let item = catalog.1.stackables[&cell.id]
        .projectile
        .as_deref()
        .context("missing disk")?;
    let mut p = PlayerCharacter::load_initial(&a, [300., 200., 0.], 0, 0)?;
    let mut copy = PlayerCharacter::load_initial(&a, [300., 200., 0.], 0, 0)?;
    for player in [&mut p, &mut copy] {
        player.runtime.level = 60;
        player.runtime.network_identity = Some([0x111, 10000]);
        player.install_skills(
            &a,
            &[
                [171, 1],
                [177, 1],
                [178, 1],
                [186, 1],
                [188, 1],
                [189, 1],
                [200, 1],
            ],
        )?;
    }
    p.runtime.controlling = true;
    p.skill_environment.controlling = true;
    copy.runtime.controlling = false;
    copy.objects.remote = true;
    let mut bonuses = EquipmentBonuses::default();
    assert!(bonuses.refresh_mastery(&mut p)?);
    assert!(!bonuses.refresh_mastery(&mut p)?);
    let stats = &mut p.runtime.attributes;
    let old = stats.critical_hit;
    let power = stats.integer("[physical attack]")?;
    bonuses.apply(stats)?;
    assert_eq!(stats.critical_hit, old.map(|n| n + 1.));
    assert_eq!(stats.back_critical_hit, [1.5; 2]);
    assert_eq!(stats.integer("[physical attack]")?, power + 4);
    p.runtime.action.state = CharacterState::NormalAttack;
    assert!(!p.can_throw_item());
    p.runtime.common_skills.cancel_requested = true;
    assert!(p.can_throw_item());
    p.skill_environment.inventory.observe(&dnf_protocol::inventory::Item {
        slot: cell.slot, id: cell.id, additional: 1, ..Default::default()
    });
    assert!(p.prepare_throw(&a, cell, item)?);
    p.apply_local_notifications()?;
    assert!(p.release_throw().is_none());
    p.runtime.resources.now_ms = 70;
    Casting::update(&mut p.runtime);
    p.apply_local_notifications()?;
    p.runtime.resources.motions.advance(400)?;
    assert_eq!(p.release_throw(), Some(cell));
    assert!(p.release_throw().is_none());
    let before = p.usage.mp.value;
    p.use_throw(&a, item, 0, 400, false)?;
    assert!(p.usage.mp.value < before);
    let messages = p.objects.take_messages();
    let create = messages
        .iter()
        .find(|m| m.opcode == CREATE_PASSIVE_OBJECT)
        .context("missing throw")?;
    let increase = messages
        .iter()
        .find(|m| m.opcode == THROW_MASTERY)
        .context("missing mastery")?;
    let bonus = ThrowMasteryPacket::decode_body(&increase.body)?;
    assert_eq!(bonus.bonus, 10);
    assert!(!copy.receive_throw(&a, &create.body, 0, 400)?);
    copy.use_throw(&a, item, 0, 400, true)?;
    assert!(copy.receive_throw(&a, &create.body, 0, 400)?);
    assert!(copy.receive_throw_bonus(bonus)?);
    assert!(!copy.receive_throw_bonus(bonus)?);
    assert_eq!(
        p.objects.instances[0].attack.as_ref().unwrap().damage_bonus,
        copy.objects.instances[0]
            .attack
            .as_ref()
            .unwrap()
            .damage_bonus
    );
    Ok(())
}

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
                    vec![1, i32::from(id[1])],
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
        AddSetStatePacketActiveObject(&mut r.queue, CharacterState::Casting, vec![1], 0, true);
    }
    Ok(())
}
