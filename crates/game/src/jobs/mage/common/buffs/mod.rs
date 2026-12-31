//! CNMage 的增益、魔法护盾和元素点燃。技能效果与动画时钟分开，19h 不重复扣费。
use dnf_pvf::equipment::change_status as stat;
use crate::jobs::constants::{
    common::{JUMP_POWER_UP, MAGICAL_ATTACK_UP, SUPER_ARMOR_ON_CAST},
    mage::{self as skill_id, AURA_SHIELD_MASTERY, ELEMENTAL_BURN, MAGICAL_TEMPO_UP},
};

use crate::global::animation::{CreateAnimation, IsEnd, ProcAnimation, Rewind};
use crate::global::object::IsMyControlObject;
use crate::global::skill::{GetCastTime, GetIntData, GetLevelData, GetSkill, GetSkillLevel};
use crate::global::state::AddSetStatePacketActiveObject;
use crate::{
    character::{
        StateRequestQueue,
        action_entry::ActionEntryEnvironment,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        runtime_resources::ActionOutput,
        skill_control::{PlayerSkillControl, PlayerSkillInput},
        skill_use::SkillUseOptions,
        state::CharacterState,
    },
    jobs::{
        common::TimedEffect,
        player::{EffectAnimation, PlayerEffects},
    },
    particle::Emitter,
    particle_scene::{GraphicSource, ParticleScene},
    passive_object::{EffectClip, ObjectWorld},
    skill::{CNRDSkill, CoolTimeRequest, SkillModifierChain},
};
use anyhow::{Context, Result};
use dnf_pvf::{Archive, equipment::ChangeStatus};
use std::{collections::BTreeMap, sync::Arc};
mod magic;
#[cfg(test)]
#[path = "buffs_test.rs"]
mod tests;
pub(crate) use magic::Dispel;

pub(crate) use crate::jobs::constants::mage::FOLLOW;
pub(in crate::jobs) use crate::jobs::constants::mage::SHIELD;
/// 魔法师增益技能的按键查询顺序。召唤兽跟随另读开关参数。
const BUFFS: [i32; 7] = [
    MAGICAL_TEMPO_UP, ELEMENTAL_BURN, FOLLOW, SHIELD,
    skill_id::CHASER_AUTO_CREATE, skill_id::CHILLING_POWDER, skill_id::DEATH_POWDER,
];

/// 7535A5 跟随的第二项表示开关，只有开启时播放语音，不能把缺参当作关闭。
pub(in crate::jobs) fn decode_buff(args: &[i32]) -> Option<(i32, bool)> {
    match args {
        [FOLLOW, flag @ (0 | 1)] => Some((FOLLOW, *flag == 0)),
        &[id] if id != FOLLOW && BUFFS.contains(&id) => Some((id, false)),
        _ => None,
    }
}

/// 73ED98 第二次按下护盾只发技能通知，不再读条也不消耗第二次 MP。
pub(in crate::jobs) fn request(
    input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
    queue: &mut StateRequestQueue,
    shield: bool,
    follow: bool,
) -> Result<bool> {
    for skill in BUFFS {
        if input.match_skill(skill)?.is_none() {
            continue;
        }
        let close = skill == SHIELD && shield;
        let options = if close {
            SkillUseOptions::NO_COST
        } else {
            SkillUseOptions::STANDARD
        };
        if input.use_skill(skill, options)? {
            if !close {
                // 73ED0C 开启和关闭均走 +78C，第二项是本次要写入的开关。
                let args = if skill == FOLLOW {
                    vec![skill, i32::from(!follow)]
                } else {
                    vec![skill]
                };
                AddSetStatePacketActiveObject(queue, CharacterState::Buff, args, 1, true);
            }
            return Ok(true);
        }
    }
    Ok(false)
}

/// 753514…75368A。变身时跃翔和不屈意志均读 DDEA4C，效果仍在正常收招时提交。
pub(in crate::jobs) fn voice(id: i32, bellatrix: bool) -> Option<&'static str> {
    if bellatrix {
        return Some(match id {
            skill_id::MAGICAL_TEMPO_UP => "WZ_TEANA_SHOWTIME",
            skill_id::ELEMENTAL_BURN => "WZ_TEANA_ELEMENTAL_BURN",
            skill_id::SHIELD => "WZ_TEANA_SHIELD",
            skill_id::CHASER_AUTO_CREATE => "WZ_TEANA_AUTO_CHASER",
            JUMP_POWER_UP | SUPER_ARMOR_ON_CAST => "WZ_TEANA_UNYIELD_WILL",
            MAGICAL_ATTACK_UP => "WZ_TEANA_ANCIENT_MEMORY",
            _ => return None,
        });
    }
    Some(match id {
        skill_id::MAGICAL_TEMPO_UP => "WZ_SHOWTIME",
        skill_id::ELEMENTAL_BURN => "WZ_ELEMENTAL_BURN",
        skill_id::FOLLOW => "R_WZ_FOLLOW_ME",
        skill_id::SHIELD => "WZ_SHIELD",
        skill_id::CHASER_AUTO_CREATE => "WZ_AUTO_CHASER_01",
        _ => return None,
    })
}

/// 737410 分别安装 1F、元素点燃和护盾。0 表示护盾由关闭回调结束。
pub(in crate::jobs) fn finish(
    s: &CNRDSkill,
    env: &mut PlayerSkillEnvironment,
    e: &mut TimedEffect,
) -> Result<()> {
    let mut level = |col| GetLevelData(s, col, s.level, Some(env));
    match s.index {
        skill_id::MAGICAL_TEMPO_UP => {
            e.icon = 34;
            e.duration = level(0);
            e.changes.push(crate::global::status::CreateChangeStatus(stat::CAST_SPEED, false, level(2) as f32));
            e.register_skill(0);
        }
        ELEMENTAL_BURN => {
            e.icon = 28;
            e.duration = level(0);
            // 7377CC 首次挂接为空表，再次挂接时取 7375BF 保留的当前表。
            e.register_skill(0);
        }
        FOLLOW => {
            // 737B00…737BEB，施法者和召唤物使用不同三列。
            e.icon = 31;
            e.duration = level(0);
            for (kind, column) in [(stat::PHYSICAL_DEFENSE, 10), (stat::MAGICAL_DEFENSE, 11), (stat::VITALITY, 12)] {
                e.changes.push(crate::global::status::CreateChangeStatus(
                    kind,
                    false,
                    level(column) as f32,
                ));
            }
            e.register_skill(0);
        }
        SHIELD => {
            e.icon = 32;
            // DDCA8C 的 +40 为空，4E933C 查询的 +6C 也未置位。护盾由关闭或驱散结束。
            e.clear_on_death = false;
            e.parameters = [level(0), level(1)];
        }
        skill_id::CHASER_AUTO_CREATE => {
            e.icon = 33;
            // 737E02 使用 D1FDAC，死亡不注销，实际生成另查存活状态。
            e.clear_on_death = false;
            e.duration = level(0);
        }
        _ => anyhow::bail!("invalid mage buff"),
    }
    Ok(())
}

/// 72BCA0 只修正有施法时间且未列入魔法秀静态排除表的技能。
pub(in crate::jobs) fn cool_time(
    r: &CharacterRuntime,
    env: &mut PlayerSkillEnvironment,
    index: i32,
    level: i32,
) -> Result<Option<i32>> {
    if !IsMyControlObject(r) {
        return Ok(None);
    }
    let s = &r.skills.skills[&index];
    let show = GetSkill(&r.skills, MAGICAL_TEMPO_UP).filter(|show| {
        r.common_skills.active(skill_id::MAGICAL_TEMPO_UP)
            && GetCastTime(s, env) > 0
            && !show.data.static_data.contains(&index)
    });
    let affinity = super::witch::cool_time_rate(r, index, &mut env.modifier);
    if show.is_none() && affinity.is_none() {
        return Ok(None);
    }
    let mut ms = s.cool_time(level, Some(&mut env.owner()))?;
    for rate in show
        .map(|v| GetLevelData(v, 1, v.level, Some(env)))
        .into_iter()
        .chain(affinity)
    {
        ms = ms.wrapping_mul(1000i32.wrapping_sub(rate)) / 1000;
    }
    Ok(Some(ms))
}

#[derive(Default)]
pub(in crate::jobs) struct Buffs {
    close_follow: bool,
    candy: super::witch::Candy,
    layers: BTreeMap<String, usize>,
    marks: [[usize; 3]; 5],
    dispel_clips: Option<(EffectClip, [EffectClip; 4])>,
    book_clips: Option<[EffectClip; 2]>,
    particles: Vec<(Arc<GraphicSource>, Option<Emitter>)>,
    shield: bool,
    struck: bool,
    last: Option<usize>,
    expiry: [Option<i32>; 4],
    count: usize,
    awaiting: bool,
    show: bool,
    chain: bool,
}

impl Buffs {
    /// 7535A5 保留本次跟随施法的开关，取消只丢弃准备动作，不能提前移除旧附加。
    pub(in crate::jobs) fn prepare_buff(&mut self, id: i32, close: bool, r: &mut CharacterRuntime) {
        self.close_follow = close;
        if !close && let Some(tag) = voice(id, r.common_skills.substitute_hp.is_some()) {
            r.resources.play(tag);
        }
    }

    /// 737B00 跟随目标在读条完成才清空。魔法粉末有独立的命中附加登记。
    pub(in crate::jobs) fn finish_special(
        &self, id: i32, r: &mut CharacterRuntime, modifier: &mut SkillModifierChain,
    ) -> Result<bool> {
        match id {
            FOLLOW => {
                r.common_skills.follow_contact = None;
                if self.close_follow {
                    r.common_skills.remove_effect(FOLLOW);
                    return Ok(true);
                }
            }
            skill_id::CHILLING_POWDER | skill_id::DEATH_POWDER => {
                super::powder::finish_buff(r, id, modifier)?;
                return Ok(true);
            }
            _ => {}
        }
        Ok(false)
    }

    /// 7375AE 刷新元素点燃沿用已点亮的元素与能力行，初次施放才重建附层。
    pub(in crate::jobs) fn refreshing(id: i32, active: &super::super::common::CommonSkills, now: i32) -> bool {
        id == ELEMENTAL_BURN && active.effect_clock(id, now).is_some()
    }

    /// 7377CF、5D52F0 按原数组槽位创建独立动画，复用角色附层绘制、裁剪和局部重绘。
    fn layer(
        &mut self,
        a: &Archive,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
        name: &str,
        layer: i32,
        variation: Option<[u32; 2]>,
        persistent: bool,
    ) -> Result<()> {
        let key = match variation {
            Some([x, y]) => format!("{name}/{x}{y}"),
            None => name.into(),
        };
        if self.layers.contains_key(&key) {
            return Ok(());
        }
        let path = format!("character/mage/effect/animation/{name}.ani");
        let ani = dnf_pvf::ani::Animation::parse_for_playback(&a.read(&path)?)?;
        let clip = crate::animation::AnimationClip::from_animation(&ani)?;
        let animation = CreateAnimation(Arc::new(clip), r.resources.now_ms)?;
        let i = fx.animations.len();
        if persistent {
            fx.persistent_slots.insert(i);
        }
        self.layers.insert(key, i);
        fx.animations.push(EffectAnimation {
            path,
            animation,
            variation,
            layer,
            ground: false,
            alpha: None,
            attached: false,
            offset: [0; 2],
            scale: 1.,
        });
        Ok(())
    }
    /// 只加载已学技能。重复刷新技能等级不增加图层、发射器或粒子模板。
    pub fn load(
        &mut self,
        a: &Archive,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        let learned = |id| GetSkillLevel(&r.skills, id) > 0;
        if learned(skill_id::CANDY_SKILL) {
            self.candy.load(a, r, fx)?;
        }
        if learned(skill_id::SUCCESS_PREMONITION) {
            for name in ["normal", "dodge"] {
                self.layer(
                    a,
                    r,
                    fx,
                    &format!("successpremonition/success_premonition_{name}"),
                    1,
                    None,
                    true,
                )?;
            }
        }
        if learned(skill_id::MP_REGEN_RATE_UP) && self.book_clips.is_none() {
            self.load_book(a)?;
        }
        if learned(skill_id::MAGICAL_TEMPO_UP) && self.particles.is_empty() {
            for n in 1..=2 {
                self.particles.push((
                    crate::global::particle::CreateParticleCreater(
                        a,
                        &format!("character/mage/effect/particle/magicaltempoup{n}.ptl"),
                    )?,
                    None,
                ));
            }
        }
        if learned(skill_id::SHIELD) {
            for (n, layer) in [(1, 1), (2, -1)] {
                for phase in ["loop", "hit"] {
                    self.layer(
                        a,
                        r,
                        fx,
                        &format!("aurashield/{phase}{n}"),
                        layer,
                        None,
                        true,
                    )?;
                }
            }
        }
        if learned(skill_id::ELEMENTAL_BURN) {
            self.layer(a, r, fx, "elementalchain/start", 1, None, true)?;
            for i in 0..4 {
                for j in 0..2 {
                    self.layer(
                        a,
                        r,
                        fx,
                        &format!("elementalchain/lastelement{i}{j}"),
                        1,
                        None,
                        true,
                    )?;
                }
            }
            for i in 0..5 {
                let (k, j) = if i == 4 { (2, 1) } else { (i, 0) };
                for (idx, phase) in ["appear", "stay", "activate"].iter().enumerate() {
                    let path = format!("elementalchain/mark{phase}{}", j + 1);
                    self.layer(
                        a,
                        r,
                        fx,
                        &path,
                        if k < 2 { 1 } else { -1 },
                        Some([k, j]),
                        true,
                    )?;
                    self.marks[i as usize][idx] = self.layers[&format!("{path}/{k}{j}")];
                }
            }
        }
        if learned(skill_id::DISPEL) && self.dispel_clips.is_none() {
            self.layer(a, r, fx, "disenchantcast1", 1, None, false)?;
            self.dispel_clips = Some((
                EffectClip::load(a, "character/mage/effect/animation/disenchantcast2.ani")?,
                [
                    EffectClip::load(a, "character/mage/effect/animation/disenchantarea1.ani")?,
                    EffectClip::load(a, "character/mage/effect/animation/disenchantarea2.ani")?,
                    EffectClip::load(a, "character/mage/effect/animation/disenchantarea3.ani")?,
                    EffectClip::load(a, "character/mage/effect/animation/disenchantarea4.ani")?,
                ],
            ));
        }
        Ok(())
    }
    /// 附加对象的播放时钟不继承角色换动作时的重置。每次仅重启相应实例。
    fn play(&self, fx: &mut PlayerEffects, name: &str, offset: [i32; 2], now: i32) -> Result<()> {
        let i = *self
            .layers
            .get(name)
            .with_context(|| format!("mage layer missing {name}"))?;
        let e = &mut fx.animations[i];
        e.offset = offset;
        Rewind(&mut e.animation, now)?;
        ProcAnimation(&mut e.animation, now)?;
        e.attached = true;
        Ok(())
    }
    /// 附加对象被撤销时只摘掉自己的图层。
    fn hide(&self, fx: &mut PlayerEffects, prefix: &str) {
        for (key, &i) in &self.layers {
            if key.starts_with(prefix) {
                fx.animations[i].attached = false;
            }
        }
    }
    /// 5B4186、5B41CC 的两份 PTL 由施法者各持有一个发射时钟。已有粒子由场景推进到寿命结束。
    pub fn emit(&mut self, r: &CharacterRuntime, scene: &mut ParticleScene) -> Result<()> {
        let now = r.resources.now_ms;
        for (source, clock) in &mut self.particles {
            if !r.common_skills.active(skill_id::MAGICAL_TEMPO_UP) {
                *clock = None;
                continue;
            }
            let mut position = r.position();
            position[2] += r.height / 2;
            let timer = clock.get_or_insert_with(|| scene.emitter(now));
            if !scene.emit_following(source, timer, position, now, None)? {
                *clock = None;
            }
        }
        Ok(())
    }
    /// 7375AE、737CC1 只在开启时重建初始图层。
    pub fn begin(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        id: i32,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        match id {
            skill_id::MAGICAL_TEMPO_UP => {
                self.show = true;
                r.resources
                    .outputs
                    .push(ActionOutput::StatusLoop("BUFF_SHOWTIME_LOOP".into(), 6));
            }
            skill_id::SHIELD => {
                self.shield = true;
                r.resources
                    .outputs
                    .push(ActionOutput::StatusLoop("AURA_SHIELD_LOOP".into(), 5));
                for n in 1..=2 {
                    self.play(fx, &format!("aurashield/loop{n}"), [0, -r.height / 2], now)?;
                }
            }
            skill_id::ELEMENTAL_BURN => {
                self.chain = true;
                self.last = None;
                self.count = 0;
                self.expiry = [None; 4];
                self.hide(fx, "elementalchain/");
                self.play(fx, "elementalchain/start", [0; 2], now)?;
                for i in 0..5 {
                    self.mark(fx, i, "appear", now)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    /// DDBD20、DDBD30 是屏幕偏移。第五层复用暗属性计时，变体参数不同。
    fn mark(&self, fx: &mut PlayerEffects, i: usize, phase: &str, now: i32) -> Result<()> {
        let (k, j) = if i == 4 { (2, 1) } else { (i, 0) };
        self.play(
            fx,
            &format!("elementalchain/mark{phase}{}/{k}{j}", j + 1),
            [[-33, -8], [29, -8], [-30, -33], [23, -29]][k],
            now,
        )
    }
    /// 72CA70 的 19h 后处理。第一次只记录属性，同属性连续发动不刷新计时。
    pub fn used(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        fx: &mut PlayerEffects,
        id: i32,
    ) -> Result<()> {
        if id == skill_id::CHASER_LAUNCH {
            r.resources.play("CHASER_LAUNCH");
        }
        if id == skill_id::SHIELD && r.common_skills.active(skill_id::SHIELD) {
            r.common_skills.remove_effect(skill_id::SHIELD);
            return self.advance(r, env, fx);
        }
        if !r.common_skills.active(skill_id::ELEMENTAL_BURN) {
            return Ok(());
        }
        let Some(k) = super::element_group(id) else {
            return Ok(());
        };
        let now = r.resources.now_ms;
        if self.last == Some(k) {
            return Ok(());
        }
        if self.last.replace(k).is_some() {
            let s = &r.skills.skills[&ELEMENTAL_BURN];
            self.expiry[k] = Some(now.wrapping_add(GetLevelData(s, 1, s.level, Some(env))));
            for i in [k, 4].into_iter().take(if k == 2 { 2 } else { 1 }) {
                self.mark(fx, i, "activate", now)?;
            }
        }
        self.hide(fx, "elementalchain/lastelement");
        for j in 0..2 {
            self.play(
                fx,
                &format!("elementalchain/lastelement{k}{j}"),
                [0, -r.height],
                now,
            )?;
        }
        self.advance(r, env, fx)
    }
    /// 72BBD0 只在有效标记数变化时替换智力行。护盾正常关闭或被驱散后执行 5D5240 的结束回调。
    pub fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        self.candy.advance(r, fx)?;
        self.premonition(r, fx)?;
        if self.show && !r.common_skills.active(skill_id::MAGICAL_TEMPO_UP) {
            self.show = false;
            r.resources.stop_sound_group(6);
            for (_, timer) in &mut self.particles {
                *timer = None;
            }
        }
        if self.shield && !r.common_skills.active(skill_id::SHIELD) {
            self.shield = false;
            self.struck = false;
            self.hide(fx, "aurashield/");
            r.resources.stop_sound_group(5);
            r.common_skills.held_effect = None;
            if GetSkillLevel(&r.skills, SHIELD) > 0 {
                r.skills.start_cool_time(
                    skill_id::SHIELD,
                    CoolTimeRequest::standard(-1, now),
                    Some(&mut env.owner()),
                )?;
            }
        }
        if std::mem::take(&mut self.struck) && self.shield {
            for n in 1..=2 {
                self.play(fx, &format!("aurashield/hit{n}"), [0, -r.height / 2], now)?;
            }
        }
        if !r.common_skills.active(skill_id::ELEMENTAL_BURN) {
            if std::mem::take(&mut self.chain) {
                self.hide(fx, "elementalchain/");
                self.last = None;
                self.count = 0;
                self.expiry = [None; 4];
            }
            return Ok(());
        }
        let mut count = 0;
        for k in 0..4 {
            let active = self.expiry[k].is_some_and(|end| now.wrapping_sub(end) < 0);
            count += usize::from(active);
            for j in 0..=usize::from(k == 2) {
                let index = if j == 1 { 4 } else { k };
                let [appear, stay, light] = self.marks[index];
                if active {
                    fx.animations[appear].attached = false;
                    fx.animations[stay].attached = false;
                } else {
                    fx.animations[light].attached = false;
                    if (!fx.animations[appear].attached || IsEnd(&fx.animations[appear].animation))
                        && !fx.animations[stay].attached
                    {
                        fx.animations[appear].attached = false;
                        self.mark(fx, index, "stay", now)?;
                    }
                }
            }
        }
        if count != self.count {
            self.count = count;
            let s = &r.skills.skills[&ELEMENTAL_BURN];
            let mut changes = vec![];
            if count > 0 {
                changes.push(crate::global::status::CreateChangeStatus(
                    stat::INTELLIGENCE,
                    false,
                    GetLevelData(s, count as i32 + 1, s.level, Some(env)) as f32,
                ));
            }
            r.common_skills.replace_changes(skill_id::ELEMENTAL_BURN, changes);
        }
        Ok(())
    }

    /// 72FC60..72FEF5 使用成功预感自己的时钟。普通层开头五百毫秒变淡，两层共用三百毫秒收尾。
    fn premonition(&self, r: &CharacterRuntime, fx: &mut PlayerEffects) -> Result<()> {
        let now = r.resources.now_ms;
        let Some((age, duration)) = r.common_skills.effect_clock(skill_id::SUCCESS_PREMONITION, now) else {
            self.hide(fx, "successpremonition/");
            return Ok(());
        };
        for (i, name) in [
            "successpremonition/success_premonition_normal",
            "successpremonition/success_premonition_dodge",
        ]
        .into_iter()
        .enumerate()
        {
            let Some(&slot) = self.layers.get(name) else {
                continue;
            };
            if !fx.animations[slot].attached {
                self.play(fx, name, [-35, -80], now)?;
            }
            let layer = &mut fx.animations[slot];
            layer.alpha = if duration - age <= 300 {
                Some(crate::random::interpolate_range(255., 0., age - duration + 300, 300) as u8)
            } else if i == 0 {
                Some(crate::random::interpolate_range(255., 0., age.min(500), 500) as u8)
            } else {
                None
            };
        }
        Ok(())
    }
    /// 72C921..72CA48 先算吸收量和 MP 消耗。余额不足时按实际 MP 反推剩余百分比。
    pub fn absorb(
        &mut self,
        r: &CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        mp: &mut crate::combat::mp::MpState,
        damage: i32,
    ) -> Result<Option<i32>> {
        if damage <= 0 || !IsMyControlObject(r) || !self.shield {
            return Ok(None);
        }
        let Some([percent, cost]) = r.common_skills.parameters(SHIELD) else {
            return Ok(None);
        };
        let scale = r
            .attributes
            .pvp
            .map_or(r.regeneration_scene.hp_scale as f32, |values| values[2]);
        let ratio = (cost as f32 * 0.01) / scale;
        let absorbed = (damage as f32 * percent as f32 * 0.01).round() as i32;
        let mut amount = (absorbed as f32 * ratio).round() as i32;
        if let Some(s) = GetSkill(&r.skills, AURA_SHIELD_MASTERY).filter(|s| s.level > 0) {
            amount = amount.wrapping_mul(1000 - GetIntData(s, 0, Some(env))) / 1000;
        }
        let remaining = if amount > mp.value {
            amount = mp.value.max(0);
            (100. - (amount as f32 / ratio).round() * 100. / damage as f32).round() as i32
        } else {
            100 - percent
        };
        if amount > 0 {
            mp.sendSetMpPacket(mp.value - amount, true, env)?;
            self.struck = true;
        }
        Ok(Some(remaining))
    }
}
