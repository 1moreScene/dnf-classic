//! 4EE23D..4EE5F0 的公共技能输入、状态 14/15 和附加对象。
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
pub(crate) use area::{AreaChange, TimedIcon};

// FCD974 的实际查询顺序，受身蹲伏由倒地状态另行查询。
const BUFFS: [i32; 3] = [176, 175, 180];
pub(super) const QUICK: i32 = 190;
const ICON_SPACING: i32 = 30;
/// 5793D9 在三层开始动画入场之后播放，结束阶段不重播。
pub(crate) const ICON_SOUND: &str = "BUFF_ICON_SET";

pub struct Visual {
    pub path: &'static str,
    pub animation: CNRDAnimation,
    pub icon: Option<i32>,
    pub offset: [i32; 3],
}

pub(super) struct TimedEffect {
    order: u64,
    /// 4CD500 的派生 +40 回调策略；已证空回调的 CNChangeStatus 不因死亡失效。
    pub(super) clear_on_death: bool,
    dispellable: bool,
    skill: i32,
    start: i32,
    pub(super) duration: i32,
    pub(super) icon: i32,
    slot: Option<i32>,
    ending: bool,
    pub(super) changes: Vec<ChangeStatus>,
    pub(super) weapon_wear_percent: Option<i32>,
    armor_percent: f32,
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
    pub received:std::collections::BTreeSet<[u16;2]>,
    pub collecting:bool,
    pub started:bool,
    pub striking:bool,
    pub targets:std::collections::BTreeMap<[u16;2],([i32;3],i32,bool)>,
}

#[derive(Default)]
pub struct CommonSkills {
    pub(crate) super_armor: crate::character::super_armor::SuperArmorAppendages,
    pub(crate) delayed_hits:DelayedHits,
    pub(crate) barrier:Option<DamageBarrier>,
    pub(crate) broken_barrier:Option<i32>,
    /// 578EA0 清除有效位后，附加对象可以在当前动作内通过 +64 恢复有效位，不重置原始起点。
    pub(crate) held_effect:Option<i32>,
    pub(crate) phased:bool,
    clips: std::sync::Arc<[EffectClip]>,
    pub(crate) area_changes: Vec<AreaChange>,
    pub(crate) area_packet: Option<dnf_protocol::peer::SkillTargetPacket>,
    active: Vec<TimedEffect>,
    /// 场景内自动生效的被动能力，刷新时和限时效果分别重建。
    pub(crate) passive: Vec<ChangeStatus>,
    pub(crate) status_scan: Option<(i32, usize)>,
    pub(crate) party_targets:Vec<([u16;2],[i32;3])>,
    pub(crate) cast_targets: [Option<[u16;2]>;4],
    pub(crate) party_effect:Option<PartyEffect>,
    sustain: Option<Sustain>,
    maintain: MaintainMp,
    pub(crate) waves: super::swordman::techniques::asura::WaveEffects,
    pub(crate) meter: Option<SkillMeter>,
    visuals: Vec<Visual>,
    attached: Option<Visual>,
    preparing: Option<i32>,
    pub(crate) gauge_ms: Option<i32>,
    pub(crate) cancel_requested: bool,
    pub(crate) preparing_item: Option<dnf_protocol::avatar::Cell>,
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
            || !self.runtime.controlling
            || self.runtime.hp.dead
            || self.runtime.common_skills.preparing_item.is_some()
        {
            return Ok(false);
        }
        let [index, _, prepare, release, _, percent] = item.values;
        if index != 0
            && crate::passive_object::ObjectDefinition::load(pvf, index.try_into()?).is_err()
            || (!item.particle.is_empty()
                && crate::passive_object::load_motion(pvf, &item.particle).is_err())
        {
            return Ok(false);
        }
        let rate = self
            .runtime
            .attributes
            .action_speed("[attack speed]")?
            .wrapping_mul(percent)
            / 100;
        if rate <= 0
            || !self.runtime.queue.request(
                CharacterState::Casting,
                vec![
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
                ],
                0,
                true,
                false,
            )
        {
            return Ok(false);
        }
        self.runtime.common_skills.preparing_item = Some(cell);
        Ok(true)
    }

    /// 4E231B 出手帧只允许一次频道使用，受击取消时撤销等待。
    pub fn release_throw(&mut self) -> Option<dnf_protocol::avatar::Cell> {
        use crate::character::state::CastingPhase;
        let r = &mut self.runtime;
        let cell = r.common_skills.preparing_item?;
        if let Some(cast) = r.casting.filter(|cast| {
            r.action.state == CharacterState::Casting && cast.skill == cell.id as i32 && !r.hp.dead
        }) {
            let (_, _, threshold) = throw_origin(self.skill_environment.job);
            if cast.phase == CastingPhase::Preparing
                || (cast.item_style == 1
                    && r.resources
                        .motions
                        .current()
                        .and_then(|(_, a)| a.frame)
                        .is_none_or(|i| i < threshold))
            {
                return None;
            }
            return r.common_skills.preparing_item.take();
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
        let (dx, dz, _) = if item.style == 0 { (0, 0, 0) } else { throw_origin(self.skill_environment.job) };
        let right = self.runtime.resources.facing == MovementDirection::Right;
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
            r.action.state,
            CharacterState::Standing | CharacterState::Running
        ) || (r.action.state == CharacterState::NormalAttack
            && r.common_skills.cancel_requested
            && r.skills.skills.get(&171).is_some_and(|s| s.level > 0))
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
        let Some(skill) = self.runtime.skills.skills.get(&177).filter(|s| s.level > 0) else {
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
        let bonus = skill.attack_percent(0, None) as i16;
        if received.is_some_and(|v| v != bonus) {
            return Ok(None);
        }
        attack.damage_bonus = attack.damage_bonus.wrapping_add(i32::from(bonus));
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
    ]
    .into_iter()
    .map(|path| EffectClip::load(a, path))
    .collect::<Result<Vec<_>>>()?.into();
    Ok(())
}

/// 5C393F 把关闭请求交还角色的公共冷却入口，保留武器和装备修正。
pub(super) fn stop_sustain(r:&mut CharacterRuntime, env:&mut PlayerSkillEnvironment, id:i32) -> Result<()> {
    if r.common_skills.stop_sustain(id) && r.skills.skills.get(&id).is_some_and(|s| s.level>0) {
        if env.job == 0 {
            super::swordman::techniques::asura::stop(r, id);
        }
        r.skills.start_cool_time(id, crate::skill::CoolTimeRequest {
            level:-1, multiplier:1., duration_override_ms:None, now_ms:r.resources.now_ms,
        }, Some(&mut env.owner()))?;
    }
    Ok(())
}

impl CommonSkills {
    /// 4D3CE0 对仍在状态十四的准备技能调用 +7B8 并清 +2DB8，换房站立不补发成功回调。
    pub(crate) fn leave_room(&mut self) {
        self.preparing = None;
        self.attached = None;
        self.gauge_ms = None;
    }
    /// 派生职业读取状态十四正在准备的技能，不以图标或动画路径推断施放身份。
    pub(crate) fn preparing_skill(&self)->Option<i32> {self.preparing}
    /// 快速起身的持续时间沿用当前等级写入的原最大按住时长。
    pub(super) fn quick_standing_limit(&self) -> i32 {
        self.hold[1]
    }
    /// 5C4A08 → B48BA0 的保护消息和装备共用 4BE277，不修改角色装备的持续时间。
    pub fn protection_alpha(&self) -> Option<u8> {
        self.phased.then_some(crate::character::equipment_effects::buff::PROTECTION_ALPHA)
    }

    /// 78AF1A、4770B0 直接附加一个限时能力变化，不经过施法准备和头顶图标。
    pub(crate) fn timed_change(&mut self, skill: i32, now: i32, duration: i32, change: ChangeStatus) {
        self.timed_changes(skill, now, duration, vec![change]);
    }

    /// 同一附加对象的多个属性同时安装或替换。
    pub(crate) fn timed_changes(&mut self, skill:i32, now:i32, duration:i32, changes:Vec<ChangeStatus>) {
        self.active.retain(|effect| effect.skill != skill);
        self.append_timed_changes(skill, now, duration, changes);
    }

    /// 4770B0 来源不互斥时每次命中各有独立计时，已有实例不被延长或替换。
    pub(crate) fn append_timed_changes(&mut self, skill:i32, now:i32, duration:i32, changes:Vec<ChangeStatus>) {
        self.active.push(TimedEffect {
            order: crate::character::appendage_order(),
            clear_on_death: false,
            dispellable: false,
            skill, start: now, duration, changes,
            slot: None, icon: 0, ending: true, armor_percent: 0., weapon_wear_percent: None,
        });
    }

    /// 579160 将已经安装的状态交给公共图标时钟，过期前由 tick 播放消失动画。
    pub(crate) fn show_timed_icon(&mut self, skill:i32, icon:i32, now:i32, height:i32)->Result<()> {
        let i=self.active.iter().rposition(|e|e.skill==skill).context("missing timed effect")?;
        self.active[i].icon=icon;
        self.icon(i, now, height, false)
    }

    /// 827DB0 按正在生效的附加判断，不把已学技能当作已施放。
    pub(crate) fn has_dispellable(&self)->bool {self.active.iter().any(|e|e.dispellable)||self.super_armor.first_dispellable().is_some()}

    /// 7FD610 找到可驱散附加后立即退出，不能调用全量驱散。
    pub(crate) fn remove_one_dispellable(
        &mut self,
        enchantments: &mut Vec<crate::character::equipment_attack::CNEnchantWeapon>,
    ) -> bool {
        let armor = self.super_armor.first_dispellable();
        let skill = self.active.iter().enumerate().find(|(_, e)| e.dispellable);
        let spell = enchantments.iter().enumerate().find_map(|(i, e)| Some((i, e.dispel_order?)));
        let first = armor.into_iter().chain(skill.map(|(_, e)| e.order)).chain(spell.map(|(_, o)| o)).min();
        let Some(first) = first else { return false };
        if Some(first) == armor {
            return self.super_armor.remove_one_dispellable();
        }
        if let Some((i, _)) = spell.filter(|(_, order)| *order == first) {
            enchantments.remove(i);
        } else if let Some((i, _)) = skill {
            self.active.remove(i);
        }
        true
    }

    /// 827FD1 和 6C6CBC 按附加效果逐项解除。装备变化和异常状态不属于主动施放的增益。
    pub(crate) fn disenchant(&mut self) {
        self.active.retain(|e| !e.dispellable);
        self.super_armor.disenchant();
    }
    /// 撤销指定附加对象和它提供的能力，不影响同一角色的其他限时效果。
    pub(crate) fn remove_effect(&mut self, skill:i32) {
        self.active.retain(|effect| effect.skill != skill);
        self.super_armor.remove_cached(skill);
        if self.barrier.as_ref().is_some_and(|b|b.skill==skill) { self.barrier=None; }
    }

    /// 579990 → 5C7D60 在格挡覆盖前修改防御百分比。多次查询同一击不扣次数。
    pub(crate) fn barrier_percent(&self, attack:&crate::attack::AttackInfo, percent:i32)->i32 {
        let Some(b)=&self.barrier else { return percent; };
        let Some(&ratio)=b.ratio.get(attack.attack_type as usize) else {return percent;};
        crate::numeric::truncate_i32(f64::from(percent) * (1.-f64::from(ratio)))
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
        *self = Self {
            clips: std::mem::take(&mut self.clips),
            super_armor,
            ..Default::default()
        };
    }

    /// 5B0470 与 5B6005 共用同一份能力变化，普通附加对象没有属性行。
    pub fn changes(&self) -> impl Iterator<Item = &ChangeStatus> {
        self.active.iter().flat_map(|v| &v.changes).chain(&self.passive).chain(self.meter.iter().flat_map(|m|&m.changes))
            .chain(self.sustain.iter().flat_map(|s| &s.changes))
            .chain(self.waves.changes())
            .chain(self.super_armor.changes())
    }

    /// 状态提示只读取生效中的属性与剩余时间。技能自身维持的效果没有倒计时。
    pub fn timed_statuses(&self, now: i32) -> impl Iterator<Item = (i32, i32, &[ChangeStatus])> {
        self.active.iter().filter_map(move |effect| {
            let remaining = effect.duration.saturating_sub(now.wrapping_sub(effect.start));
            (Some(effect.skill) != self.held_effect && remaining > 0)
                .then_some((effect.skill, remaining, effect.changes.as_slice()))
        })
    }

    /// 角色持有的施法效果由统一时钟移除，受击时只查询仍在生效的实例。
    pub(crate) fn active(&self, skill: i32) -> bool {
        self.active.iter().any(|effect| effect.skill == skill)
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
            path: clip.path,
            animation: clip.start(now)?,
            icon,
            offset: [0, 0, z],
        })
    }

    /// 5790D0 选最小空闲位置，579160/579400 分别创建三层和两层动画。
    fn icon(&mut self, index: usize, now: i32, height: i32, ending: bool) -> Result<()> {
        let mut slot = 0;
        while self.active.iter().any(|v| v.slot == Some(slot)) {
            slot += 1;
        }
        let z = height + (slot + 1) * ICON_SPACING;
        self.active[index].slot = Some(slot);
        self.active[index].ending = ending;
        let icon = self.active[index].icon;
        area::icon_layers(&self.clips, &mut self.visuals, now, z, icon, ending)
    }

    /// 578EA0 在剩余 1200 毫秒开始退出动画，能力仍保留到实际期限。
    fn tick(&mut self, now: i32, height: i32, dead: bool) -> Result<()> {
        for v in &mut self.visuals {
            v.animation.advance(now)?;
        }
        self.visuals.retain(|v| !v.animation.finished);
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
            .retain(|v| Some(v.skill) == self.held_effect || now.wrapping_sub(v.start) < v.duration);
        if self.barrier.as_ref().is_some_and(|b|!self.active(b.skill)) {self.barrier=None;}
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
    let &[id] = request.arguments.as_slice() else {
        anyhow::bail!("invalid common skill state")
    };
    let buff = request.state == CharacterState::Buff;
    ensure!(
        if buff {
            BUFFS.contains(&id) || player.skill_environment.job==3 && matches!(id,89|90)
                || player.skill_environment.job==1 && super::fighter::buff::accepts(id) || (player.skill_environment.job == 0
                && super::swordman::buff::accepts(id))
        } else {
            id == QUICK
        },
        "invalid common skill"
    );
    let r = &mut player.runtime;
    let s = r
        .skills
        .skills
        .get(&id)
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
    r.character.begin_common_entry(r.action.state, res);
    r.action.begin_common_entry(res);
    res.install_attack_info(None)?;
    res.motions.select_body(Some(body))?;
    let c = &mut r.common_skills;
    if buff {
        let ms = s.casting_time(env);
        ensure!(ms > 0, "invalid buff casting time");
        let duration = res
            .motions
            .current()
            .context("missing buff animation")?
            .1
            .clip
            .duration_ms();
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        r.movement
            .set_directions([MovementDirection::Stopped; 2], false, &mut r.physics, res)?;
        r.movement.set_rates(
            [0, 4],
            [1000; 2],
            [1., duration as f32 / ms as f32],
            &mut r.physics,
            res,
        )?;
        c.gauge_ms = Some(duration);
        c.preparing = Some(id);
        c.attached = Some(c.visual(0, now, r.height + ICON_SPACING, None)?);
        res.play("MOON_CURTAIN_LIGHT");
        if env.job == 0 {
            super::swordman::buff::start(id, res);
        }
        if env.job==1 {super::fighter::buff::start(id,res);}
    } else {
        c.hold = [
            s.static_data(0, Some(env)),
            s.level_data(0, s.level, Some(env)),
        ];
        r.damage_box_enabled = false;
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
    if player.skill_environment.job == 0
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
    if r.action.state == CharacterState::QuickStanding {
        r.damage_box_enabled = true;
        r.common_skills.keys.clear();
        r.common_skills.attached = None;
        if let Some(s) = r.skills.skills.get(&QUICK) {
            use crate::character::runtime::DefenseEvent;
            let event = if s.static_data(1, Some(env)) == 1 {
                DefenseEvent::DisableDamageBox
            } else {
                DefenseEvent::SuperArmor
            };
            let duration = s.level_data(1, s.level, Some(env));
            r.start_defense_event(event, duration)?;
        }
    }
    let c = &mut r.common_skills;
    if r.action.state != CharacterState::Buff {
        return Ok(());
    }
    c.attached = None;
    c.gauge_ms = None;
    let Some(id) = c.preparing.take() else {
        return Ok(());
    };
    if next != CharacterState::Standing || r.hp.dead {
        return Ok(());
    }
    let Some(s) = r.skills.skills.get(&id).filter(|s| s.level > 0) else {
        return Ok(());
    };
    if env.job == 0 && id == super::swordman::buff::DOT_AREA {
        return super::swordman::techniques::asura::start_dot_area(r, env);
    }
    if env.job==3 && matches!(id,89|90) {
        return super::mage::powder::finish_buff(r,id,&mut env.modifier);
    }
    if env.job==1 && id==super::fighter::buff::SUPER_ARMOR {
        super::fighter::buff::finish_armor(s,env,&mut c.super_armor,&mut r.resources)?;
        player.flush_super_armor()?;
        super::fighter::buff::armor_sounds(&mut player.runtime.resources);
        return Ok(());
    }
    let mut effect = TimedEffect {
        order: crate::character::appendage_order(),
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
            effect.duration = s.level_data(0, s.level, Some(env));
            let (kind, value, frame, sound) = if id == 175 {
                (8, s.static_data(0, Some(env)), 4, "BUFF_LEAP")
            } else {
                (1, s.level_data(1, s.level, Some(env)), 5, "BUFF_INTUP")
            };
            effect.changes.push(ChangeStatus {
                kind,
                value: value as f32,
                percent: false,
            });
            effect.icon = frame;
            r.resources.play(sound);
        }
        180 => {
            effect.duration = s.level_data(1, s.level, Some(env));
            effect.armor_percent = s.level_data(0, s.level, Some(env)) as f32 * 0.1;
            effect.icon = 0x15;
        }
        _ if env.job == 0 => super::swordman::buff::finish(s, env, &mut effect, &mut r.resources)?,
        _ if env.job == 1 => super::fighter::buff::finish(s,env,&mut effect,&mut r.resources)?,
        _ => anyhow::bail!("unknown buff skill"),
    }
    c.active.retain(|v| v.skill != id && !(id==super::swordman::buff::RECKLESS && v.skill==23));
    c.active.push(effect);
    c.icon(c.active.len() - 1, now, r.height, false)?;
    r.resources.play(ICON_SOUND);
    if env.job==1 {player.finish_fighter_buff(id)?;}
    Ok(())
}

/// 4E2E40、4E2F26 重新取实际等级和装备修正，所有开关共用一次 MP 请求。
pub(super) fn advance_maintain_mp(player: &mut PlayerCharacter, flush: bool) -> Result<()> {
    let r = &mut player.runtime;
    let env = &mut player.skill_environment;
    let now = r.resources.now_ms;
    let mp = &mut r.common_skills.maintain;
    let elapsed = now.wrapping_sub(mp.last);
    if mp.active.is_empty() || (!r.hp.dead && (elapsed <= 0 || !flush && elapsed < 100)) {
        return Ok(());
    }
    let mut rate = 0.;
    for &(id, _) in &mp.active {
        if let Some(skill) = r.skills.skills.get(&id) {
            rate += skill.maintain_mp(-1, Some(&mut env.owner()))?;
        }
    }
    mp.last = now;
    let total = f64::from(mp.fraction) + f64::from(rate) * f64::from(elapsed) * f64::from(0.001f32);
    let cost = crate::numeric::truncate_i32(total);
    mp.fraction = (total - f64::from(cost)) as f32;
    let available = player.usage.mp.value;
    // 77D450 两端均检查现有 MP，只有 +414 的实际 MP 请求需要控制权。
    if r.hp.dead || cost > available {
        while let Some(&(id, _)) = r.common_skills.maintain.active.last() {
            stop_sustain(r, env, id)?;
        }
    }
    if r.controlling && cost > 0 && !r.hp.dead {
        player.usage.mp.request((available - cost).max(0), false, env)?;
    }
    Ok(())
}

/// 4EDAB1 按主体结束位请求站立，4EE3C5 先检查最短时间，再检查按键与最长时间。
pub(super) fn advance(player: &mut PlayerCharacter, held: &BTreeSet<i32>) -> Result<()> {
    advance_maintain_mp(player, false)?;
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
        if r.controlling && !r.hp.dead && cost > 0 {
            r.request_hp((r.hp.value - cost).max(1), end)?;
        }
        if end {
            stop_sustain(r, &mut player.skill_environment, skill)?;
        }
    }
    let c = &mut r.common_skills;
    let now = r.resources.now_ms;
    c.tick(now, r.height, r.hp.dead)?;
    // 4EF2A4..4EF3A6 与头顶附加动画不同，霸体光效创建后留在命中地点。
    for (start, position, right, height) in c.armor_hits.drain(..) {
        let mut effect = c.clips[8].place(start, position, right)?;
        effect.scale = height as f32 * f32::from_bits(0x3bea0ea1);
        player.objects.effects.push(effect);
    }
    if let Some(v) = &mut c.attached {
        v.animation.advance(now)?;
        if v.animation.finished {
            c.attached = if c.preparing.is_some() {
                Some(c.visual(1, now, r.height + ICON_SPACING, None)?)
            } else {
                None
            };
        }
    }
    if !r.controlling || r.movement.pause_kind == PauseKind::Full {
        return Ok(());
    }
    let done = match r.action.state {
        CharacterState::Buff => r
            .resources
            .motions
            .motion_snapshot()
            .is_some_and(|m| m.finished),
        CharacterState::QuickStanding => {
            let age = now.wrapping_sub(r.resources.state_started_ms);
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
        r.queue
            .request(CharacterState::Standing, vec![], 0, true, false);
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
    pub target:[u16;2],
    pub(crate) skill:i32,
    pub(crate) changes:Vec<ChangeStatus>,
    pub(crate) duration:i32,
    pub(crate) restore:Option<crate::character::equipment_effects::Restore>,
    pub(crate) sound:&'static str,
    pub(crate) excludes:Option<i32>,
}

impl CharacterRuntime {
    /// 4DBD00 筛选未死亡的友方，按席位顺序登记，排除离场玩家。
    pub fn set_party_targets(&mut self,targets:impl IntoIterator<Item=([u16;2],[i32;3])>){
        let list=&mut self.common_skills.party_targets;
        list.clear();
        list.extend(targets.into_iter().take(4));
    }

    /// 目标释放阶段提交一次，场景负责分派到本地控制者或其队伍副本。
    pub fn take_party_effect(&mut self)->Option<PartyEffect>{
        self.common_skills.party_effect.take()
    }

    /// 由目标自身的能力链和回血队列结算，死亡及已离场角色不承接效果。
    pub fn apply_party_effect(&mut self,mut effect:PartyEffect,now:i32)->bool{
        if self.hp.dead || self.network_identity!=Some(effect.target){return false;}
        let c=&mut self.common_skills;
        c.active.retain(|e|Some(e.skill)!=effect.excludes);
        c.timed_changes(effect.skill,now,effect.duration,effect.changes);
        if let Some(restore)=effect.restore.take(){self.damage.delayed.push(restore);}
        self.resources.play(effect.sound);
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
        use crate::character::{equipment_effects::object_distance, state::CastingPhase};
        let cast = self.casting?;
        if self.hp.dead || self.action.state != CharacterState::Casting || cast.phase != CastingPhase::Recovery {
            return None;
        }
        let range = cast.target_range?;
        let targets = self.common_skills.cast_targets.map(|target| {
            let id = target?;
            let (_, pos) = self.common_skills.party_targets.iter().find(|(owner, _)| *owner == id)?;
            Some((id, object_distance(self.position(), *pos)))
        });
        Some(PersonalCast {skill: cast.skill, targets, range})
    }
}

/// 4ED7DB 查询本次按下，4ED814 要求严格小于范围。攻击、增益及再次发动技能对自身释放。
pub(super) fn select_party_target(r:&mut CharacterRuntime, env:&mut PlayerSkillEnvironment) -> Result<()> {
    let Some(cast) = r.personal_cast() else { return Ok(()) };
    if !r.controlling || r.movement.pause_kind == PauseKind::Full {return Ok(());}
    for (key, target) in [2, 3, 0, 1].into_iter().zip(cast.targets) {
        if let Some((id, distance)) = target && r.checker.key_down(key, true) {
            if distance < cast.range {
                r.queue.request(CharacterState::Casting,vec![1,i32::from(id[1])],0,true,false);
                return Ok(());
            }
            // 4ED835 只提示本次按下对应的队员，选择阶段仍继续计时。
            env.outputs.push(crate::character::player_skill_environment::PlayerSkillOutput::OutOfRange(id));
            break;
        }
    }
    if [r.bindings.attack, r.bindings.buff].into_iter().any(|i|r.checker.commands[i].matched())
        || r.skill_input.match_skill(cast.skill,&mut r.skills,&r.checker,None,env)?.is_some() {
        r.queue.request(CharacterState::Casting,vec![1],0,true,false);
    }
    Ok(())
}
