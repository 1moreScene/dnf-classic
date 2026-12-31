//! CNMage 733980…734CAC。待机、发射、自动生成和强压均读 ObjectWorld 的同一批 CNChaser。
use dnf_pvf::equipment::change_status as stat;
use crate::jobs::constants::mage::{
    self as skill_id, CHASER_DEFAULT, CHASER_LAUNCH, CHASER_AUTO_CREATE,
};

use crate::global::animation::GetCurrentAnimation;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetIntData, GetLevelData, GetSkill};
use super::super::spells::{Spells, Template};
use super::{MageState, layer, learned, phase, show};
use crate::{
    character::{
        StateRequestQueue,
        action_entry::{ActionEntryEnvironment, ActionEntryRequest, CommonActionState},
        movement::MovementDirection,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        runtime_resources::ActionOutput,
        skill_control::{PlayerSkillControl, PlayerSkillInput},
        skill_use::SkillUseOptions,
        state::{CharacterState, JumpMode, JumpPhase},
    },
    interval_timer::IntervalTimer,
    jobs::{
        basic,
        player::{PlayerCharacter, PlayerEffects},
    },
    numeric::truncate_i32,
    particle_scene::GraphicSource,
    passive_object::{CNChaser, EffectClip, ObjectDefinition, ObjectWorld},
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::{
    ObjectDirection, ScorePacket, SkillEffectPacket, StationaryObjectPacket, passive_network,
};
use dnf_pvf::Archive;
use std::{collections::BTreeMap, sync::Arc};
pub(in crate::jobs::mage) const BELLATRIX_CHASER: u32 = 23037;
pub(in crate::jobs::mage) const CHASERS_EXPLOSION: u32 = 23030;

/// 733980 的五种基础炫纹使用对象类原表，贝亚娜与强压另读各自的参数长度。
pub(in crate::jobs::mage) fn ordinary(index: u16) -> bool {
    CNChaser::INDICES.contains(&u32::from(index))
}

mod press;
use press::Press;
#[cfg(test)]
#[path = "chaser_test.rs"]
mod tests;

#[derive(Default)]
pub(in crate::jobs) struct Chasers {
    templates: BTreeMap<u32, Template>,
    aura: BTreeMap<usize, Arc<GraphicSource>>,
    press: Option<Press>,
    messages: Vec<SkillEffectPacket<10>>,
    auto: Option<IntervalTimer>,
    waiting: usize,
    last: Option<usize>,
    full_notice: bool,
    target: Option<([u16; 2], i32)>,
    combo: i32,
    combo_time: i32,
    created: bool,
    alternate_attack: bool,
    looped: bool,
    bellatrix: bool,
    form: Vec<Form>,
}

enum Form {
    Prepare(i32),
    Gather([i32; 2]),
    Activate(usize),
    Cancel(usize),
    Restore,
}

/// 733980 枚举本人当前有效实例，+8B4 排序。物件数组在命中回调中只能追加，不能重排。
fn ordered(world: &ObjectWorld, phases: &[u8]) -> Vec<usize> {
    let mut indices: Vec<_> = world
        .instances
        .iter()
        .enumerate()
        .filter_map(|(i, o)| {
            (!o.dead
                && o.mage_chaser
                    .as_ref()
                    .is_some_and(|c| phases.contains(&c.phase)))
            .then_some(i)
        })
        .collect();
    indices.sort_by_key(|i| world.instances[*i].mage_chaser.as_ref().unwrap().ordinal);
    indices
}

/// 反复调用的技能门只查状态二和当前序号，未发生排序变化时不分配临时表。
fn waiting(world: &ObjectWorld) -> impl Iterator<Item = (usize, i32)> + '_ {
    world.instances.iter().enumerate().filter_map(|(i, o)| {
        let c = o.mage_chaser.as_ref()?;
        (!o.dead && c.is_ready()).then_some((i, c.ordinal))
    })
}

/// 72C010 先取背击百分比，再加命中档减一百；元素系在原普通连击基础上加一。
fn ratio(
    r: &CharacterRuntime,
    m: &mut SkillModifierChain,
    group: usize,
    back: bool,
    combo: i32,
) -> i32 {
    let s = &r.skills.skills[&CNChaser::SKILLS[group]];
    let mut column = |k| GetIntData(s, k, Some(m));
    let base = if back { column(4) } else { 100 };
    let count = combo.saturating_add(i32::from(group != 4));
    base + if count >= column(6) {
        column(8) - 100
    } else if count >= column(5) {
        column(7) - 100
    } else {
        0
    }
}

impl Chasers {
    /// 只预载具有真实学习等级的组；重装武器和再学习时保留现场已有模板。
    pub(in crate::jobs) fn load(
        &mut self,
        a: &Archive,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        for (group, skill) in CNChaser::SKILLS.into_iter().chain([skill_id::TEANA, skill_id::CHASERS_EXPLOSION_SKILL]).enumerate() {
            if !learned(r, skill) {
                continue;
            }
            let index = match group {
                5 => BELLATRIX_CHASER,
                6 => CHASERS_EXPLOSION,
                g => CNChaser::INDICES[g],
            };
            if self.templates.contains_key(&index) {
                continue;
            }
            if group < 5 {
                let name = ["fire", "water", "dark", "light", "default"][group];
                self.aura.insert(
                    group,
                    crate::global::particle::CreateParticleCreater(
                        a,
                        &format!("character/mage/effect/particle/chaseraura{name}.ptl"),
                    )?,
                );
            } else if group == 6 {
                self.press = Some(Press::load(a, r, fx)?);
            }
            self.templates.insert(
                index,
                Template {
                    definition: ObjectDefinition::load(a, index)?.into(),
                    particle: None,
                },
            );
        }
        Ok(())
    }
    /// 7310C0 只数状态二；发射途中和强压汇聚的炫纹不能再次使用。
    pub(in crate::jobs) fn count(&self) -> usize {
        self.waiting
    }
    /// 72E096 斗神意志共用原普通连击值。
    pub(in crate::jobs) fn combo_count(&self) -> i32 {
        self.combo
    }
    /// 745A26 变身预备时将当前待机队列收拢到圆周。
    pub(in crate::jobs) fn begin_bellatrix(&mut self, duration: i32) {
        self.form.push(Form::Prepare(duration));
    }
    /// 745DB0 取变身动作九帧和十一帧累计时间。
    pub(in crate::jobs) fn gather_bellatrix(&mut self, times: [i32; 2]) {
        self.form.push(Form::Gather(times));
    }
    /// 743B2B 强制中断时只消耗所需个数，其余回到队列。
    pub(in crate::jobs) fn cancel_bellatrix(&mut self, n: usize) {
        self.form.push(Form::Cancel(n));
    }
    /// 746C2E 原变身生效和恢复回调提交转换，统一由物件更新入口完成。
    pub(in crate::jobs) fn bellatrix(&mut self, active: bool, consume: usize) {
        self.bellatrix = active;
        self.form.push(if active {
            Form::Activate(consume)
        } else {
            Form::Restore
        });
    }
    /// 733B10 队列变化后紧凑重排，连续音只在非空边界切换。
    fn refresh(&mut self, r: &mut CharacterRuntime, w: &mut ObjectWorld) {
        let mut reorder = false;
        self.waiting = 0;
        for (_, ordinal) in waiting(w) {
            reorder |= ordinal != self.waiting as i32;
            self.waiting += 1;
        }
        if reorder {
            for (n, i) in ordered(w, &[CNChaser::READY]).into_iter().enumerate() {
                w.instances[i].mage_chaser.as_mut().unwrap().ordinal = n as i32;
            }
        }
        if self.looped != (self.waiting > 0) {
            self.looped = self.waiting > 0;
            if self.looped {
                r.resources
                    .outputs
                    .push(ActionOutput::StatusLoop("CHASERP_LOOP".into(), 20));
            } else {
                r.resources.stop_sound_group(20);
            }
        }
    }
    /// 733D30 大炫纹参数加一万。变身期间基础组和攻击倍率均由固定参数覆盖。
    fn create(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        group: usize,
        large: bool,
        size: i32,
    ) -> Result<()> {
        if !IsMyControlObject(r) || r.hp.dead {
            return Ok(());
        }
        let Some(s) = GetSkill(&r.skills, CHASER_DEFAULT) else {
            return Ok(());
        };
        let n = waiting(w).count() as i32;
        let (index, param, size) = if self.bellatrix {
            (BELLATRIX_CHASER, n, 100)
        } else {
            let skill = CNChaser::SKILLS[group];
            if !learned(r, skill) || r.skills.skills[&skill].sealed {
                return Ok(());
            }
            (
                CNChaser::INDICES[group],
                n + if large { 10000 } else { 0 },
                size,
            )
        };
        if n >= GetIntData(s, 1, Some(m)) {
            self.full_notice = true;
            return Ok(());
        }
        let Some(t) = self.templates.get(&index) else {
            return Ok(());
        };
        let before = w.instances.len();
        // 5A1130 改本次等级。普通 15 保留原 WORD，触发时由 Additional 附带一级增量。
        let boosted=!self.bellatrix && r.resources.equipment_damage.specific.chaser() && r.damage.random_value()%100<2;
        let [lo,hi]=u16::try_from(size)?.to_le_bytes();
        let data=[lo,hi,1];
        Spells::stationary(
            t,
            r,
            w,
            param,
            r.position(),
            ObjectDirection::Right,
            &data[..if boosted {3}else{2}],
            m,
            None,
        )?;
        if before != w.instances.len() {
            if !self.bellatrix {
                self.last = Some(group);
            }
            self.refresh(r, w);
        }
        Ok(())
    }
    /// 733EF0 分别抽样创建与大型化。72C4F9、72F0DF 写入的是技能号 5，72B950 转为无属性组 4。
    fn automatic(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        column: Option<i32>,
    ) -> Result<()> {
        if !IsMyControlObject(r) || !r.common_skills.active(skill_id::CHASER_AUTO_CREATE) || r.hp.dead {
            return Ok(());
        }
        let group = self.last.unwrap_or(4);
        let Some(source) = GetSkill(&r.skills, CNChaser::SKILLS[group]) else {
            return Ok(());
        };
        if self.count() as i32 >= GetIntData(source, 1, Some(m)) {
            return Ok(());
        }
        let s = &r.skills.skills[&CHASER_AUTO_CREATE];
        let chance = column.map_or(1000, |k| GetLevelData(s, k, s.level, Some(m)));
        if (r.damage.random_value() % 1000) as i32 >= chance {
            return Ok(());
        }
        let large =
            ((r.damage.random_value() % 1000) as i32) < GetLevelData(s, 1, s.level, Some(m));
        self.create(r, m, w, group, large, 100)
    }
    /// 734060、730100 按同一元素的类别替换增益，属性附加结束时同时释放 PTL。
    fn apply(&self, r: &mut CharacterRuntime, m: &mut SkillModifierChain, g: usize, boosted:bool) {
        let id = CNChaser::SKILLS[g];
        let Some(s) = GetSkill(&r.skills, id).filter(|s| s.level > 0) else {
            return;
        };
        let mut stronger;
        let s=if boosted {stronger=s.clone();stronger.level+=1;&stronger}else{s};
        let k = [4, 7, 4, 4, 2][g];
        let value = if g < 2 {
            let category = if m.mode == 4 { 13 } else { [3, 1][g] };
            s.scaled_level_data(k, i32::from(r.level), category, Some(m)) as f32
        } else {
            GetLevelData(s, k, s.level, Some(m)) as f32 * 0.1
        };
        let change = crate::global::status::CreateChangeStatus(
            [
                stat::STRENGTH,
                stat::PHYSICAL_DEFENSE,
                stat::PHYSICAL_CRITICAL,
                stat::ATTACK_SPEED,
                stat::MOVE_SPEED,
            ][g],
            g >= 2,
            value,
        );
        let duration = GetLevelData(s, k + 1, s.level, Some(m));
        let category = 24 + g as i32;
        let effect = r.common_skills.replace_foreign(
            category,
            id,
            r.resources.now_ms,
            duration,
            vec![change],
        );
        // 7341DB、7341DC 的目标和来源均为炫纹所属角色。
        effect.register_skill(category);
        // 7341D9 的 +52 为零，不能被驱散。
        effect.dispellable = false;
        let order = effect.order;
        if let Some(aura) = self.aura.get(&g) {
            r.common_skills.attach_foreign_particle(order, aura.clone());
        }
    }
    /// 05 变身阶段序列只由控制席生产，接收端等待相应 05、17、15 通知。
    fn convert(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        for action in std::mem::take(&mut self.form) {
            if !IsMyControlObject(r) {
                continue;
            }
            match action {
                Form::Prepare(ms) => {
                    let queue = ordered(w, &[CNChaser::READY]);
                    let n = queue.len() as i32;
                    for (i, o) in queue.into_iter().enumerate() {
                        w.instances[o].request_chaser(CNChaser::BELLATRIX_SPREAD, &[ms, 360 / n * i as i32], now)?;
                    }
                }
                Form::Gather(args) => {
                    for o in ordered(w, &[CNChaser::BELLATRIX_SPREAD]) {
                        w.instances[o].request_chaser(CNChaser::BELLATRIX_GATHER, &args, now)?;
                    }
                }
                Form::Cancel(required) => {
                    for (i, o) in ordered(w, &[CNChaser::READY, CNChaser::BELLATRIX_SPREAD, CNChaser::BELLATRIX_GATHER]).into_iter().enumerate() {
                        w.instances[o].request_chaser(
                            if i < required { CNChaser::DISAPPEARING } else { CNChaser::READY },
                            &[],
                            now,
                        )?;
                    }
                }
                Form::Activate(required) => {
                    let queue = ordered(w, &[CNChaser::BELLATRIX_GATHER]);
                    let n = queue.len().saturating_sub(required);
                    for o in queue {
                        w.instances[o].destroy()?;
                    }
                    for _ in 0..n {
                        self.create(r, m, w, 4, false, 100)?;
                    }
                }
                Form::Restore => {
                    for o in ordered(w, &[CNChaser::READY, CNChaser::PRESS_SPREAD, CNChaser::PRESS_GATHER, CNChaser::BELLATRIX_SPREAD, CNChaser::BELLATRIX_GATHER]) {
                        let o = &mut w.instances[o];
                        if o.mage_chaser.as_ref().unwrap().bellatrix {
                            o.request_chaser(CNChaser::DISAPPEARING, &[], now)?;
                        }
                    }
                }
            }
        }
        Ok(())
    }
    /// 744C40 等入口的单次生成门只在新动作安装时复位，不能按每个敌人重置。
    pub(in crate::jobs) fn after_entry(&mut self, r: &CharacterRuntime, fx: &mut PlayerEffects) {
        self.created = false;
        if GetState(&r.action).job::<MageState>() != Some(MageState::ChasersExplosion)
            && let Some(p) = &mut self.press
        {
            p.clear(fx);
        }
    }
    /// 73AB7D 在动作无关的角色计时器上更新自动炫纹，强压状态切换仍由控制席提交。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        if r.hp.dead || now.wrapping_sub(self.combo_time) >= 1500 {
            self.combo = 0;
        }
        if self.templates.is_empty() {
            return Ok(());
        }
        self.convert(r, m, w)?;
        let pressing = GetState(&r.action).job::<MageState>() == Some(MageState::ChasersExplosion);
        for o in &mut w.instances {
            let Some(c) = &mut o.mage_chaser else {
                continue;
            };
            if o.dead {
                continue;
            }
            c.owner = r.position();
            c.right = GetDirection(&r.resources) == MovementDirection::Right;
            if IsMyControlObject(r) && !matches!(c.phase, CNChaser::FLYING..=CNChaser::DISAPPEARING) {
                if r.hp.dead {
                    o.destroy()?;
                } else if !pressing && matches!(c.phase, CNChaser::PRESS_SPREAD | CNChaser::PRESS_GATHER) {
                    o.return_chaser(now)?;
                }
            }
        }
        if r.hp.dead {
            self.target = None;
            self.combo = 0;
            self.last = None;
        }
        self.refresh(r, w);
        if r.common_skills.active(skill_id::CHASER_AUTO_CREATE) && IsMyControlObject(r) {
            let timer = self.auto.get_or_insert_with(|| {
                let s = &r.skills.skills[&CHASER_AUTO_CREATE];
                IntervalTimer::new(GetLevelData(s, 5, s.level, Some(m)), -1, false, true)
            });
            if timer.isOnEvent(now) {
                self.automatic(r, m, w, None)?;
            }
        } else {
            self.auto = None;
        }
        if pressing {
            self.advance_press(r, m, w, fx)?;
        }
        Ok(())
    }
    /// 72C4EE 在 4EC6B0 之后无条件清除上次属性。已生效的计时增益独立于房间对象。
    pub(in crate::jobs) fn leave_room(&mut self, r: &mut CharacterRuntime, fx: &mut PlayerEffects) {
        self.last = None;
        self.target = None;
        self.messages.clear();
        self.form.clear();
        self.waiting = 0;
        self.combo = 0;
        self.created = false;
        self.full_notice = false;
        if let Some(p) = &mut self.press {
            p.clear(fx);
        }
        if std::mem::take(&mut self.looped) {
            r.resources.stop_sound_group(20);
        }
    }
    /// 整场退出时连同自动生成周期一起释放，避免重新进图误用上一场的首次触发时间。
    pub(in crate::jobs) fn clear(&mut self, r: &mut CharacterRuntime, fx: &mut PlayerEffects) {
        self.leave_room(r, fx);
        self.auto = None;
        self.bellatrix = false;
    }
    /// 94500B 对已有角色、原创建席、序号、倍率和收束结果逐项检查，拒绝重复网络身份。
    pub(in crate::jobs) fn receive<const N: usize>(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        p: StationaryObjectPacket<N>,
        seat: u8,
    ) -> Result<bool> {
        let index = u32::from(p.index);
        let Some(t) = self.templates.get(&index) else {
            return Ok(false);
        };
        if IsMyControlObject(r)
            || p.owner.is_none()
            || p.owner != r.network_identity
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || p.owner == Some(p.identity)
            || w.instances
                .iter()
                .any(|o| o.network_identity() == Some(p.identity))
            || !w.permits_creation(p.owner.map(crate::action::Key::Character), index)
        {
            return Ok(false);
        }
        if index == CHASERS_EXPLOSION {
            let Some(press) = self.press.as_mut() else {
                return Ok(false);
            };
            if !p.direction.horizontal() || !press.accept(p.parameter, &p.data) {
                return Ok(false);
            }
        } else {
            let extra=N==3 && p.data.get(2)==Some(&1) && index!=BELLATRIX_CHASER && r.resources.equipment_damage.specific.chaser();
            if (N != 2 && !extra) || p.direction != ObjectDirection::Right || p.parameter < 0 {
                return Ok(false);
            }
            let n = waiting(w).count() as i32;
            let Some(capacity) = GetSkill(&r.skills, CHASER_DEFAULT) else {
                return Ok(false);
            };
            if n >= GetIntData(capacity, 1, Some(m))
                || p.parameter % 10000 != n
                || p.parameter >= 20000
            {
                return Ok(false);
            }
            let scale = i32::from(u16::from_le_bytes(p.data[..2].try_into()?));
            if index == BELLATRIX_CHASER {
                if !self.bellatrix || p.parameter != n || scale != 100 {
                    return Ok(false);
                }
            } else {
                let Some(g) = CNChaser::INDICES.iter().position(|i| *i == index) else {
                    return Ok(false);
                };
                if self.bellatrix || !learned(r, CNChaser::SKILLS[g]) {
                    return Ok(false);
                }
                // 733FBD 的自动炫纹倍率为 100；普通与背击取当前装备实际修正后的静态列。
                let skill = &r.skills.skills[&CNChaser::SKILLS[g]];
                let counts = [
                    0,
                    GetIntData(skill, 5, Some(m)) - i32::from(g != 4),
                    GetIntData(skill, 6, Some(m)) - i32::from(g != 4),
                ];
                if scale != 100
                    && ![false, true].into_iter().any(|back| {
                        counts
                            .into_iter()
                            .any(|count| ratio(r, m, g, back, count) == scale)
                    })
                {
                    return Ok(false);
                }
            }
        }
        Spells::stationary(
            t,
            r,
            w,
            p.parameter,
            p.position.map(i32::from),
            p.direction,
            &p.data,
            m,
            Some(p.identity),
        )?;
        Ok(true)
    }
}

impl PlayerCharacter {
    /// 战斗计分只对已装入炫纹或斗神意志的玩家执行附加回调。
    pub(crate) fn mage_chasers_enabled(&self) -> bool {
        self.profession.mage()
            .is_some_and(|v| !v.chaser.templates.is_empty() || learned(&self.runtime, skill_id::GROOVE))
    }
    /// 733FF0 只对正向且类别至五的得分增量触发自动生成，直击与派生物件共用普通连击。
    pub(crate) fn chaser_score(&mut self, combo: i32, events: &[ScorePacket]) -> Result<()> {
        let Some(mage) = self.profession.mage_mut() else {
            return Ok(());
        };
        let c = &mut mage.chaser;
        c.combo = combo;
        c.combo_time = self.runtime.resources.now_ms;
        for p in events.iter().filter(|p| p.category <= 5 && p.amount > 0) {
            if self
                .runtime
                .network_identity
                .is_some_and(|id| id[1] == p.actor)
            {
                c.automatic(
                    &mut self.runtime,
                    &mut self.skill_environment.modifier,
                    &mut self.objects,
                    Some(4),
                )?;
            }
        }
        Ok(())
    }
    /// 决斗场的直接角色命中没有普通地下城 Score 对象，按同一时限复位本地连击数。
    pub(crate) fn chaser_character_hit(&mut self, id: [u16; 2], back: bool) -> Result<()> {
        if !self.mage_chasers_enabled() {
            return Ok(());
        }
        let c = &self.profession.mage().unwrap().chaser;
        let combo = if self.runtime.resources.now_ms.wrapping_sub(c.combo_time) >= 1500 {
            1
        } else {
            c.combo.saturating_add(1)
        };
        self.chaser_hit(id, back, combo)
    }
    /// 传递此次接触已确认的身份、背击与连击数。
    pub fn chaser_hit(&mut self, id: [u16; 2], back: bool, combo: i32) -> Result<()> {
        let Some(mage) = self.profession.mage_mut() else {
            return Ok(());
        };
        mage.chaser.onAttack_Chaser(
            &mut self.runtime, &mut self.skill_environment.modifier, &mut self.objects,
            id, back, combo,
        )
    }
    /// 保留公共按键匹配前的发射时点，MP 仍取同一技能使用实例。
    pub(in crate::jobs) fn process_chasers(&mut self) -> Result<()> {
        let Some(mage) = self.profession.mage_mut() else {
            return Ok(());
        };
        mage.chaser.onProc_Chaser(
            &mut self.runtime, &mut self.skill_environment, &mut self.objects, &mut self.usage,
        )
    }
    /// 1Ah 沿用物件发布队列，防止重新发布时重复提交汇聚结果。
    pub(crate) fn take_chaser_effects(&mut self) -> Vec<SkillEffectPacket<10>> {
        self.profession.mage_mut()
            .map_or_else(Vec::new, |v| std::mem::take(&mut v.chaser.messages))
    }
}

impl Chasers {
    /// 7364E7 对真实命中的目标打开 39 时间窗。736AA2…737116 每次动作只生成一次对应炫纹。
    #[allow(non_snake_case)]
    fn onAttack_Chaser(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        id: [u16; 2],
        back: bool,
        combo: i32,
    ) -> Result<()> {
        if !IsMyControlObject(r) || r.hp.dead {
            return Ok(());
        }
        self.combo = combo;
        self.combo_time = r.resources.now_ms;
        if let Some(s) = GetSkill(&r.skills, CHASER_LAUNCH).filter(|s| s.level > 0) {
            self.target = Some((
                id,
                r.resources.now_ms.wrapping_add(GetIntData(s, 0, Some(m))),
            ));
        }
        let ordinary = matches!(
            GetState(&r.action),
            CharacterState::DashAttack | CharacterState::JumpAttack
        ) || GetState(&r.action) == CharacterState::NormalAttack
            && !self.alternate_attack;
        self.automatic(r, m, w, Some(if ordinary { 2 } else { 3 }))?;
        if self.created {
            return Ok(());
        }
        let group = match GetState(&r.action).job::<MageState>() {
            Some(MageState::HandStrike)
                if GetCurrentAnimation(&r.resources.motions).is_some_and(|(b, _)| b.index == 4) =>
            {
                0
            }
            Some(MageState::Thrust) => 1,
            Some(MageState::PokeThrow)
                if GetCurrentAnimation(&r.resources.motions).is_some_and(|(b, _)| b.index == 6) =>
            {
                2
            }
            Some(MageState::UpperSwing) => 3,
            Some(MageState::BellatrixUpper) => 4,
            _ if GetState(&r.action) == CharacterState::NormalAttack
                && !self.alternate_attack
                && r.action.getAttackIndex() == 2 =>
            {
                4
            }
            _ => return Ok(()),
        };
        if !self.bellatrix && !learned(r, CNChaser::SKILLS[group]) {
            return Ok(());
        }
        self.created = true;
        let size = if self.bellatrix {
            100
        } else {
            ratio(r, m, group, back, combo)
        };
        self.create(r, m, w, group, false, size)
    }

    /// 741146 发射窗口独立于当前动作输入。734AE0 发射先查余额，68B87F 爆炸再次取实际消耗。
    #[allow(non_snake_case)]
    fn onProc_Chaser(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        w: &mut ObjectWorld,
        usage: &mut crate::character::skill_use::SkillUseState,
    ) -> Result<()> {
        if self.templates.is_empty() {
            return Ok(());
        }
        let now = r.resources.now_ms;
        // 733E00 仅本地角色走 A5BD20 的 16 类原词条和同色消息。
        if std::mem::take(&mut self.full_notice)
            && IsMyControlObject(r)
            && env.modifier.ai.is_none()
        {
            env.outputs.push(
                crate::character::player_skill_environment::PlayerSkillOutput::SummonNotice(0x4b5),
            );
        }
        for o in &mut w.instances {
            let Some(ch) = &mut o.mage_chaser else {
                continue;
            };
            if std::mem::take(&mut ch.buff) {
                self.apply(r, &mut env.modifier, ch.group, ch.boosted);
            }
            if o.dead || ch.phase != CNChaser::HIT || ch.bomb {
                continue;
            }
            let s = &r.skills.skills[&CNChaser::SKILLS[ch.group]];
            let cost = if ch.bellatrix {
                0
            } else {
                s.mp_cost(s.level.max(1), Some(&mut env.owner()))?
            };
            let mp = usage.mp.value;
            // 68B93F 对两席都检查余额，68B9C4 只允许原控制方扣蓝。观察席不足时等待物件 05。
            if mp <= cost {
                o.return_chaser(now)?;
                continue;
            }
            if IsMyControlObject(r) && cost != 0 {
                usage.mp.sendSetMpPacket(mp - cost, true, env)?;
            }
            o.explode_chaser(now)?;
        }
        if !IsMyControlObject(r) || !learned(r, skill_id::CHASER_LAUNCH) {
            return Ok(());
        }
        if matches!(
            GetState(&r.action),
            CharacterState::Knockback
                | CharacterState::Damage
                | CharacterState::Down
                | CharacterState::Dead
        ) || self
            .target
            .is_some_and(|(_, end)| now.wrapping_sub(end) >= 0)
        {
            self.target = None;
        }
        let first = waiting(w).min_by_key(|v| v.1).map(|v| v.0);
        let enabled = first.is_some()
            && self.target.is_some_and(|(id, _)| {
                w.action_scene()
                    .iter()
                    .any(|t| t.network == Some(id) && t.alive)
            });
        r.skills
            .skills
            .get_mut(&skill_id::CHASER_LAUNCH)
            .unwrap()
            .setCommandEnable(enabled, &mut r.checker)?;
        if !enabled {
            return Ok(());
        }
        let mut control = PlayerSkillControl {
            after_use: None,
            input: &mut r.skill_input,
            skills: &mut r.skills,
            checker: &r.checker,
            usage: usage,
            environment: env,
        };
        if control.match_skill(skill_id::CHASER_LAUNCH)?.is_none()
            || !control.use_skill(skill_id::CHASER_LAUNCH, SkillUseOptions::STANDARD)?
        {
            return Ok(());
        }
        let (target, _) = self.target.take().unwrap();
        let o = &mut w.instances[first.unwrap()];
        let ch = o.mage_chaser.as_ref().unwrap();
        if !ch.bellatrix {
            let s = &r.skills.skills[&CNChaser::SKILLS[ch.group]];
            if usage.mp.value < s.mp_cost(s.level.max(1), Some(&mut env.owner()))? {
                return Ok(());
            }
        }
        r.resources.play(if ch.bellatrix {
            "WZ_TEANA_CHASER"
        } else {
            [
                "WZ_LAUNCH_FIRE",
                "WZ_LAUNCH_WATER",
                "WZ_LAUNCH_DARK",
                "WZ_LAUNCH_LIGHT",
                "WZ_LAUNCH_COLORESS",
            ][ch.group]
        });
        o.request_chaser(CNChaser::FLYING, &[target[0].into(), target[1].into(), 400], now)?;
        self.refresh(r, w);
        Ok(())
    }
}
