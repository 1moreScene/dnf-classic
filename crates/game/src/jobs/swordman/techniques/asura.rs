//! CNSwordman 的波动印生成器、印队列、挫折意志和杀意波动。动作退出只撤掉施法层。
use crate::global::animation::{
    CreateAnimation, GetAnimationFrameIndex, GetFrameStartTime, IsEnd, ProcAnimation, Rewind,
    SetAnimationCurrentTimeByFrame,
};
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetCastTime, GetIntData, GetLevelData, GetSkillLevel};
use super::*;
use crate::{
    character::{
        casting::Casting,
        equipment_effects::{AuraActor, AuraChanges, CNRDAuraModule},
        runtime_resources::ActionOutput,
        state::CastingPhase,
    },
    jobs::{common::CommonSkills, player::FollowingEffect},
    numeric::truncate_i32,
    particle::Emitter,
    particle_scene::{GraphicSource, ParticleParent, ParticleScene},
};
use dnf_pvf::equipment::{ChangeStatus, ItemAura};
use std::collections::VecDeque;

const WAVE_MARK: i32 = 47;
const MIND_FLASH: i32 = 53;
use super::super::buff::DOT_AREA;

/// 78D2FF、790DD8 已经生效时，波动刻印还要达到关闭等待时间，杀意波动可直接关闭。
pub(super) fn can_stop(v: &mut Values<'_>, id: i32, age: i32) -> bool {
    id != WAVE_MARK || age >= v.fixed(id, 3)
}

/// 每个印按获得时刻单独计时，后续触发不改旧层的数值。
struct Stack {
    start: i32,
    duration: i32,
    changes: Vec<ChangeStatus>,
}

#[derive(Default)]
pub(crate) struct WaveEffects {
    marks: VecDeque<Stack>,
    pull: Option<(i32, i32)>,
    loop_playing: bool,
    replay_loops: bool,
    generated: Option<i32>,
    first: usize,
    remove: Vec<(usize, [i32; 2], i32)>,
    add: Option<(i32, bool)>,
    dot: Option<DotArea>,
}

struct DotArea {
    /// 792633 敌方伤害父对象的附加次序。清空后等待受体统一结束维持和冷却。
    order: Option<u64>,
    friendly: CNRDAuraModule,
    enemy: CNRDAuraModule,
    critical: [ChangeStatus; 2],
    damage: [f32; 2],
    height: i32,
    radius: i32,
    enemies: bool,
    targets: BTreeMap<[u16; 2], DamageTarget>,
}

impl WaveEffects {
    /// 7926DC 的友方对象不能单独驱散，两个范围共用伤害父对象的驱散顺序。
    pub(crate) fn dispellable_order(&self) -> Option<u64> {
        self.dot.as_ref()?.order
    }

    /// 7FD610 每次只撤销一份，下一次查找应当跳过已经失效的杀意波动。
    pub(crate) fn disenchant(&mut self) {
        if let Some(area) = &mut self.dot {
            area.order = None;
        }
    }

    /// 5C2AC0 从父对象失效进入注销，仍需保留本次退出的声音和冷却结算。
    pub(crate) fn dispelled(&self) -> bool {
        self.dot.as_ref().is_some_and(|area| area.order.is_none())
    }

    /// 5CB604 结束模式 4，已转为珠子的印不播放自然到期动画。
    fn finish_pull(&mut self) {
        self.marks.clear();
        self.pull = None;
        self.add = None;
        self.remove.clear();
        self.first = 0;
    }

    /// 5CB090 直接投影刻印的智力和施放速度，不经过 5B5FC0。
    pub(crate) fn changes(&self) -> impl Iterator<Item = &ChangeStatus> {
        self.marks.iter().flat_map(|s| &s.changes)
    }

    /// 5CA470 以两秒一圈的整数角度布置印，投影使用原场景纵轴比例。
    fn offset(index: usize, total: usize, time: i32) -> [i32; 2] {
        let degrees = (index % total) * 360 / total;
        let angle = crate::global::math::ToRadian((degrees as i32 + (time % 2000) * 360 / 2000) as f64);
        [
            truncate_i32(crate::global::math::Cos(angle) * 30.),
            -130 - truncate_i32(crate::global::math::Sin(angle) * 29. * f64::from(0.3f32)),
        ]
    }

    /// 5CB130 移除最早获得的一批，后续印继续循环使用原字形序号。
    fn remove_front(&mut self, count: usize, now: i32) {
        let total = self.marks.len();
        let elapsed = now.wrapping_sub(self.marks[0].start);
        for _ in 0..count {
            self.remove
                .push((self.first, Self::offset(self.first, total, elapsed), now));
            self.first = (self.first + 1) % 5;
            self.marks.pop_front();
        }
        self.add = None;
        if self.marks.is_empty() {
            self.first = 0;
        }
    }
}

/// 5CB426..5CB47B 仅在进入或离开模式 1、2、3 的集合时切换第 14 组。
fn mark_loop(r: &mut CharacterRuntime, active: bool) {
    let playing = &mut r.common_skills.waves.loop_playing;
    if *playing != active {
        *playing = active;
        r.resources.outputs.push(if active {
            ActionOutput::StatusLoop("WAVE_CARVING_LOOP".into(), 14)
        } else {
            ActionOutput::StopSoundGroup(14)
        });
    }
}

/// 77D599 模式四开始吸印即离开环绕，印仍留到吸收完成。
pub(super) fn begin_pull(r: &mut CharacterRuntime, now: i32, duration: i32) {
    r.common_skills.waves.pull = Some((now, duration));
    mark_loop(r, false);
}

/// 5CB5E0 读条中断返回模式一，正常完成则撤销附加对象。二者都没有模式三的消失声。
pub(super) fn end_pull(r: &mut CharacterRuntime, completed: bool) {
    if r.common_skills.waves.pull.take().is_some() {
        if completed {
            r.common_skills.waves.finish_pull();
        } else if !r.hp.dead && r.common_skills.wave_mark_count() > 0 {
            mark_loop(r, true);
        }
    }
}

/// 77D604 模式六将原刻印直接交给 Create，替代自然消失动画。
pub(super) fn begin_spin(r: &mut CharacterRuntime) -> i32 {
    let count = r.common_skills.wave_mark_count();
    mark_loop(r, false);
    r.common_skills.waves.finish_pull();
    count
}

impl CommonSkills {
    /// 77D540 → 5CACD0，已经进入消失阶段的印不再可供其他技能使用。
    pub(crate) fn wave_mark_count(&self) -> i32 {
        self.waves.marks.len() as i32
    }

    /// 7819B0 只数类别 10h 的智力层，MP 恢复层不计入无双波门槛。
    pub(crate) fn mind_flash_count(&self) -> i32 {
        self.category_clocks(0x10).count() as i32
    }
}

/// 4770B0 的非百分数能力项。
fn change(kind: i32, value: f32) -> ChangeStatus {
    crate::global::status::CreateChangeStatus(kind, false, value)
}

/// 7829C0 不要求生成器开启，修罗邪光斩满蓄出手或其他技能也可独立生成。
pub(crate) fn grant_mark(
    r: &mut CharacterRuntime,
    modifier: &mut SkillModifierChain,
    now: i32,
) -> Result<()> {
    add_mark(r, modifier, now, false, true)?;
    Ok(())
}

/// 5CB4C0 和定时消退共用的模式四、六。鬼印珠吸入和不动明王阵持印时也禁止外部追加。
fn marks_locked(r: &CharacterRuntime) -> bool {
    r.common_skills.waves.pull.is_some()
        || r.casting.is_some_and(|s| s.skill == 74)
        || GetState(&r.action) == Action::JobSpecific(41)
}

/// 5CB4C0 在写入之前限制有效数量，5CB1E7 独立记录每次追加的时间。
fn add_mark(
    r: &mut CharacterRuntime,
    modifier: &mut SkillModifierChain,
    now: i32,
    first_cast: bool,
    notify_full: bool,
) -> Result<bool> {
    let mut v = Values {
        skills: &r.skills,
        modifier,
    };
    if marks_locked(r) || v.rank(WAVE_MARK) <= 0 {
        return Ok(false);
    }
    if r.common_skills.wave_mark_count() >= v.fixed(WAVE_MARK, 2) {
        // 5CB546..5CB57D 仅在第三参数允许且角色由本机控制时显示满印提示。5CADD4 自动生成传零。
        if notify_full && IsMyControlObject(r) {
            r.resources.local_notices.push((16, 0xdf1, 0xff9bc8e6));
        }
        return Ok(false);
    }
    let w = &mut r.common_skills.waves;
    w.marks.push_back(Stack {
        start: now,
        duration: v.fixed(WAVE_MARK, 1),
        changes: vec![
            change(1, v.level(WAVE_MARK, 0) as f32),
            change(12, v.level(WAVE_MARK, 1) as f32),
        ],
    });
    w.add = Some((now, first_cast));
    r.resources.play("WAVE_CARVING");
    mark_loop(r, true);
    Ok(true)
}

/// 792599..7926D8 伤害与暴击是两个独立的范围对象，技能列提供直径。
pub(crate) fn start_dot_area(
    r: &mut CharacterRuntime,
    env: &mut PlayerSkillEnvironment,
) -> Result<()> {
    let mut v = Values {
        skills: &r.skills,
        modifier: &mut env.modifier,
    };
    let radius = v.level(DOT_AREA, 1) / 2;
    let height = v.fixed(DOT_AREA, 0);
    let critical = [
        change(15, v.level(DOT_AREA, 2) as f32 * 0.1),
        change(16, v.level(DOT_AREA, 3) as f32 * 0.1),
    ];
    let base = v.damage(DOT_AREA, 0) as f32 * 0.1;
    let human = base * v.fixed(DOT_AREA, 1) as f32 * 0.01;
    let field = || {
        CNRDAuraModule::new(
            ItemAura {
                radius,
                change: critical[0].clone(),
            },
            None,
            None,
        )
    };
    r.common_skills.waves.dot = Some(DotArea {
        order: Some(crate::character::appendage_order()),
        friendly: field(),
        enemy: field(),
        critical,
        damage: [base, human],
        height,
        radius,
        enemies: false,
        targets: Default::default(),
    });
    r.common_skills.maintain_mp(DOT_AREA, r.resources.now_ms);
    r.resources
        .outputs
        .push(ActionOutput::StatusLoop("KILL_WAVE_LOOP".into(), 7));
    Ok(())
}

/// 77DA8D、5C2AC0 关闭时停止两组声音。停止自动刻印不移除独立持有的印。
pub(crate) fn stop(r: &mut CharacterRuntime, id: i32) {
    if id == DOT_AREA && r.common_skills.waves.dot.take().is_some() {
        for group in [7, 8] {
            r.resources
                .outputs
                .push(ActionOutput::StopSoundGroup(group));
        }
        if IsMyControlObject(r) && !r.hp.dead {
            r.resources.play("SM_GHOSTSTEP");
        }
    } else if id == WAVE_MARK {
        r.common_skills.waves.generated = None;
    }
}

#[derive(Default)]
pub(crate) struct WaveResources {
    clips: BTreeMap<String, Arc<AnimationClip>>,
    sources: Vec<Arc<GraphicSource>>,
    emitters: Vec<Emitter>,
    damage: Option<Arc<GraphicSource>>,
    parent: ParticleParent,
    mind_hit: bool,
    radius: i32,
}

impl Techniques {
    /// 5CA6E0、781B10、5C3380 只预载已学技能引用的动画及三个粒子源。
    pub(super) fn load_asura(
        &mut self,
        a: &Archive,
        r: &mut CharacterRuntime,
        id: i32,
        names: &mut Vec<String>,
    ) -> Result<()> {
        let mut clips = Vec::new();
        match id {
            WAVE_MARK => {
                Casting::load_pair(a, r, 1)?;
                names.push("wavemark/cast".into());
                for action in ["add", "remove"] {
                    clips.push(format!("wavemark/{action}"));
                    for i in 1..=5 {
                        clips.push(format!("wavemark/{action}mark{i}"));
                    }
                }
            }
            MIND_FLASH => {
                clips.extend(["mindflashunder", "mindflashover", "mindflashhead"].map(String::from))
            }
            DOT_AREA => {
                self.asura.damage = Some(crate::global::particle::CreateParticleCreater(
                    a,
                    "character/swordman/effect/particle/dotareadamage.ptl",
                )?);
                for name in ["quake", "rock", "dust"] {
                    self.asura.sources.push(crate::global::particle::CreateParticleCreater(
                        a,
                        &format!("character/swordman/effect/particle/dotarea{name}.ptl"),
                    )?);
                }
            }
            _ => unreachable!(),
        }
        for name in clips {
            let path = format!("character/swordman/effect/animation/{name}.ani");
            let ani = Animation::parse_for_playback(&a.read(&path)?)?;
            self.asura
                .clips
                .insert(name, Arc::new(AnimationClip::from_animation(&ani)?));
        }
        Ok(())
    }

    /// 78D2FF、790DD8 再次使用只通知关闭。刻印另有静态列 3 的关闭等待时间。
    pub(super) fn request_wave_toggle(
        &self,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        common: &CommonSkills,
        now: i32,
    ) -> Result<bool> {
        for id in [WAVE_MARK, DOT_AREA] {
            if !self.loaded.contains(&id) || input.match_skill(id)?.is_none() {
                continue;
            }
            let skill = &input.skills.skills[&id];
            if let Some(age) = common.sustained_for(id, now) {
                let mut v = Values { skills: input.skills, modifier: &mut input.environment.modifier };
                if !can_stop(&mut v, id, age) {
                    return Ok(false);
                }
                return input.use_skill(id, SkillUseOptions::NO_COST);
            }
            if id == DOT_AREA {
                return basic::request_matched_skill(input, queue, id, Action::Buff, &[id]);
            }
            let ms = GetCastTime(skill, input.environment);
            let release = GetIntData(skill, 0, Some(input.environment));
            return basic::request_matched_skill(
                input,
                queue,
                id,
                Action::Casting,
                &[0, 0, id, ms, release, 1, 4, 4],
            );
        }
        Ok(false)
    }

    /// 79E94A 准备时只挂施法层。79EA60 在释放时启动独立的刻印生成器。
    pub(super) fn enter_wave_mark(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        request: &StateRequest,
    ) -> Result<()> {
        let skill = &r.skills.skills[&WAVE_MARK];
        let ms = GetCastTime(skill, modifier);
        let release = GetIntData(skill, 0, Some(modifier));
        ensure!(
            self.loaded.contains(&WAVE_MARK)
                && skill.level > 0
                && !r.hp.dead
                && !r.common_skills.active(WAVE_MARK)
                && (request.arguments == [1]
                    || request.arguments == [0, 0, WAVE_MARK, ms, release, 1, 4, 4]),
            "invalid wave mark"
        );
        let cast = Casting::enter_with_rate(
            r,
            ActionEntryRequest {
                state: request.state,
                arguments: request.arguments.clone(),
                reset_state_timer: true,
                reset_body_motion: true,
            },
            4,
            1,
        )?;
        let now = r.resources.now_ms;
        if cast.phase == CastingPhase::Preparing {
            self.attach(&r.resources, fx, "wavemark/cast", 1, [0; 2])?;
            let animation = &mut fx.animations[self.layers["wavemark/cast"]].animation;
            let clip = Arc::make_mut(&mut animation.clip);
            let delay = ms / i32::try_from(clip.frames.len())?;
            for frame in &mut clip.frames {
                crate::global::animation::SetFrameDelayTime(frame, delay);
            }
            Rewind(animation, now)?;
            ProcAnimation(animation, now)?;
            r.resources.play("SM_WAVE_CARVING");
            r.resources.play("WAVE_CARVING_GET");
        } else {
            r.common_skills.maintain_mp(WAVE_MARK, now);
            let interval = GetLevelData(
                &r.skills.skills[&WAVE_MARK],
                2,
                r.skills.skills[&WAVE_MARK].level,
                Some(&mut *modifier),
            );
            let delay = if add_mark(r, modifier, now, true, false)? {
                interval
            } else {
                100
            };
            r.common_skills.waves.generated = Some(now.wrapping_add(delay));
        }
        Ok(())
    }
}

impl WaveResources {
    /// 7863A3、4700D0 过滤成功格挡和纯辅助碰撞，命中后的回调再排除同队。
    pub(crate) fn check_mind_flash(
        &mut self,
        r: &CharacterRuntime,
        hit: crate::combat::character_hit::DefenseHit<'_>,
        guarded: bool,
    ) {
        self.mind_hit = !guarded
            && !hit.stuck
            && !r.hp.dead
            && hit.attack.can_counter_attack()
            && GetSkillLevel(&r.skills, MIND_FLASH) > 0;
    }

    /// 786433..786660 按 10h、A0h 两个类别分别安装能力，头顶动画跟随受击者。
    pub(crate) fn mind_flash(
        &mut self,
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        objects: &ObjectWorld,
        attacker: [u16; 2],
    ) -> Result<()> {
        if !std::mem::take(&mut self.mind_hit)
            || r.hp.dead
            || r.network_identity
                .is_some_and(|id| objects.same_team(id, attacker))
        {
            return Ok(());
        }
        let now = r.resources.now_ms;
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        for (category, column, kind) in [(0x10, 0, 1), (0xa0, 2, 29)] {
            let limit = v.fixed(MIND_FLASH, column / 2);
            if limit <= 0 {
                continue;
            }
            r.common_skills.capped_skill_change(
                category,
                limit as usize,
                MIND_FLASH,
                now,
                v.level(MIND_FLASH, column + 1),
                change(kind, v.level(MIND_FLASH, column) as f32),
            );
        }
        let mut animation = CreateAnimation(self.clips["mindflashhead"].clone(), now)?;
        ProcAnimation(&mut animation, now)?;
        fx.following.push(FollowingEffect {
            variation: [0; 2],
            path: "character/swordman/effect/animation/mindflashhead.ani".into(),
            animation,
            mirrored: false,
            offset: [0, 1, crate::global::object::GetObjectHeight(r) + 10],
        });
        r.resources.play("HOOP_SHIELD");
        self.draw_mind(r, fx)
    }

    /// 781B10、77DFDD 各层共用已叠加次数对应的播放速度，最后五百毫秒淡出。
    fn draw_mind(&self, r: &CharacterRuntime, fx: &mut PlayerEffects) -> Result<()> {
        let now = r.resources.now_ms;
        let mut mind = r.common_skills.category_clocks(0x10);
        let Some((start, duration)) = mind.next_back() else {
            return Ok(());
        };
        let count = mind.count() + 1;
        let left = if duration == 0 { i32::MAX } else { duration - now.wrapping_sub(start) };
        let alpha = (left.clamp(0, 500) * 255 / 500) as u8;
        for (name, back) in [("mindflashunder", true), ("mindflashover", false)] {
            let layer = self.layer(
                fx,
                name,
                now,
                back,
                [0, -crate::global::object::GetObjectHeight(r) / 2],
            )?;
            layer.animation.setSpeedRate(count as f32 * 50., now)?;
            if IsEnd(&layer.animation) {
                SetAnimationCurrentTimeByFrame(&mut layer.animation, 2, now)?;
                ProcAnimation(&mut layer.animation, now)?;
            }
            layer.alpha = Some(alpha);
        }
        Ok(())
    }

    /// 5797D0 独立附加对象只在第一次显示时建立时钟，和角色当前攻击动作分开推进。
    fn layer<'a>(
        &self,
        fx: &'a mut PlayerEffects,
        name: &str,
        now: i32,
        back: bool,
        offset: [i32; 2],
    ) -> Result<&'a mut EffectAnimation> {
        self.layer_instance(fx, name, now, back, offset, 0)
    }

    /// 同一时间消耗多个印时，每枚消失动画的锚点和播放时间独立。
    fn layer_instance<'a>(
        &self,
        fx: &'a mut PlayerEffects,
        name: &str,
        now: i32,
        back: bool,
        offset: [i32; 2],
        slot: usize,
    ) -> Result<&'a mut EffectAnimation> {
        let clip = &self.clips[name];
        let layers = &mut fx.status_layers;
        let index = if let Some((i, _)) = layers
            .iter()
            .enumerate()
            .filter(|(_, e)| Arc::ptr_eq(&e.animation.clip, clip))
            .nth(slot)
        {
            i
        } else {
            let animation = CreateAnimation(clip.clone(), now)?;
            layers.push(EffectAnimation {
                animation,
                offset,
                layer: 0,
                variation: None,
                scale: 1.,
                alpha: None,
                ground: false,
                attached: false,
                path: format!("character/swordman/effect/animation/{name}.ani"),
            });
            layers.len() - 1
        };
        let e = &mut layers[index];
        e.layer = if back { -1 } else { 1 };
        e.attached = true;
        e.offset = offset;
        ProcAnimation(&mut e.animation, now)?;
        Ok(e)
    }

    /// 5CA830 前半段先画出现动画，再由第五个字形之后循环回第一个。5CA500 覆盖当前缩放和透明度。
    fn draw_marks(&mut self, r: &mut CharacterRuntime, fx: &mut PlayerEffects) -> Result<()> {
        let now = r.resources.now_ms;
        let w = &mut r.common_skills.waves;
        // 5CB314、5CB737..5CB767 模式三经过 400 + 200 毫秒且 Remove 播完才退出环绕。
        let remove_ms = self.clips["wavemark/remove"].duration_ms();
        let playing = w.pull.is_none() && (!w.marks.is_empty()
            || w.remove.last().is_some_and(|e| now.wrapping_sub(e.2) < remove_ms.max(600)));
        mark_loop(r, playing);
        let w = &mut r.common_skills.waves;
        w.remove
            .retain(|e| now.wrapping_sub(e.2) < remove_ms.max(600));
        let mut burst_slot = 0;
        for &(i, pos, start) in &w.remove {
            if now.wrapping_sub(start) >= remove_ms {
                continue;
            }
            let e = self.layer(
                fx,
                &format!("wavemark/removemark{}", i + 1),
                now,
                false,
                pos,
            )?;
            e.animation.sample_elapsed(now.wrapping_sub(start), now)?;
            if GetAnimationFrameIndex(&e.animation) >= Some(2) {
                if IsEnd(&e.animation) {
                    e.attached = false;
                }
                let burst =
                    self.layer_instance(fx, "wavemark/remove", now, false, pos, burst_slot)?;
                burst_slot += 1;
                burst.animation.sample_elapsed(now.wrapping_sub(start), now)?;
            }
        }
        let Some(first) = w.marks.front() else {
            return Ok(());
        };
        let mut count = w.marks.len();
        let mut scale = 1.;
        let mut alpha = 255;
        if let Some((start, duration)) = w.pull {
            let time = now.wrapping_sub(start);
            let end = if GetDirection(&r.resources) == Direction::Right {
                -50.
            } else {
                50.
            };
            if time < duration {
                for n in 0..count {
                    let i = w.first + n;
                    let [x, y] = WaveEffects::offset(i, count, now.wrapping_sub(first.start));
                    let lerp = |v: i32, last| {
                        GetUniformVelocity(v as f32, last, time, duration)
                    };
                    self.layer(
                        fx,
                        &format!("wavemark/addmark{}", i % 5 + 1),
                        now,
                        true,
                        [lerp(x, end), lerp(y, -70.)],
                    )?;
                }
            }
            return Ok(());
        }
        if let Some((start, full)) = w.add {
            let layer = self.layer(fx, "wavemark/add", now, false, [0, 0])?;
            let skip = if full {
                0
            } else {
                GetFrameStartTime(&layer.animation, 6)
            };
            let elapsed = now.wrapping_sub(start) + skip;
            layer.animation.sample_elapsed(elapsed, now)?;
            layer.attached = !IsEnd(&layer.animation);
            let reveal = GetAnimationFrameIndex(&layer.animation) >= Some(8);
            if (1000..1400).contains(&elapsed) {
                let progress = (elapsed - 1200).abs() as f32 / 200.;
                scale = 0.7 + 0.3 * progress;
                alpha = (255. * progress) as u8;
            }
            if elapsed < 1200 {
                count -= 1;
                if reveal {
                    let i = (w.first + count) % 5;
                    let mark = self.layer(
                        fx,
                        &format!("wavemark/addmark{}", i + 1),
                        now,
                        false,
                        [0, -130],
                    )?;
                    mark.scale = scale;
                    mark.alpha = Some(alpha);
                }
            }
            if elapsed >= 1400 {
                w.add = None;
            }
        }
        for n in 0..count {
            let i = w.first + n;
            let pos = WaveEffects::offset(i, count, now.wrapping_sub(first.start));
            let mark = self.layer(
                fx,
                &format!("wavemark/addmark{}", i % 5 + 1),
                now,
                true,
                pos,
            )?;
            mark.scale = scale;
            mark.alpha = Some(alpha);
        }
        Ok(())
    }

    /// 5C3110 根部震波跟着角色，碎石和尘土只更新发射点。5C28EB 按实际半径缩放范围。
    pub(crate) fn particles(
        &mut self,
        r: &CharacterRuntime,
        scene: &mut ParticleScene,
    ) -> Result<()> {
        let Some(area) = &r.common_skills.waves.dot else {
            self.emitters.clear();
            return Ok(());
        };
        let now = r.resources.now_ms;
        let origin = r.position();
        self.parent.set([origin[0], origin[1], 0]);
        if self.emitters.is_empty() {
            for (i, g) in self.sources.iter_mut().enumerate() {
                self.emitters.push(scene.emitter(now));
                if i > 0 && self.radius != area.radius {
                    let ratio = area.radius as f32
                        / if self.radius == 0 {
                            120.
                        } else {
                            self.radius as f32
                        };
                    let d = Arc::make_mut(g).parameters();
                    d.area = d.area.map(|x| truncate_i32(f64::from(x as f32 * ratio)));
                }
            }
            self.radius = area.radius;
        }
        for (i, (g, clock)) in self.sources.iter().zip(&mut self.emitters).enumerate() {
            if i == 0 {
                let first = scene.particles.len();
                scene.emit_attached(g, clock, self.parent.get(), now, &self.parent)?;
                let rate = area.radius as f32 / 120.;
                for p in &mut scene.particles[first..] {
                    p.scale = rate;
                }
            } else {
                scene.emit_following(
                    g,
                    clock,
                    [origin[0], origin[1], i32::from(i == 1)],
                    now,
                    None,
                )?;
            }
        }
        Ok(())
    }
}

impl Techniques {
    /// 5CADA0 首枚立即生成，已满时一百毫秒后重试。生成器和各枚刻印独立计时。
    pub(crate) fn advance_asura(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        if !self.loaded.contains(&WAVE_MARK)
            && !self.loaded.contains(&MIND_FLASH)
            && !self.loaded.contains(&DOT_AREA)
        {
            return Ok(());
        }
        let now = r.resources.now_ms;
        // 5CADA0、5CB620 分开推进生成器与每枚刻印的时钟，死亡本身不触发 +20。
        // 5C25A0、5CA5F0 进入新地图后音频设备已停止原对象组，重启仍有效的附加对象。
        if std::mem::take(&mut r.common_skills.waves.replay_loops) {
            if r.common_skills.waves.dot.is_some() {
                r.resources.outputs.push(ActionOutput::StatusLoop("KILL_WAVE_LOOP".into(), 7));
            }
            r.common_skills.waves.loop_playing = false;
        }
        let locked = marks_locked(r);
        let w = &mut r.common_skills.waves;
        if !locked {
            let expired = w
                .marks
                .iter()
                .take_while(|s| now.wrapping_sub(s.start) >= s.duration)
                .count();
            if expired > 0 {
                w.remove_front(expired, now);
                // 5CB6D5 每次切换到模式三只播一次，和本次消失的枚数无关。
                r.resources.play("WAVE_CARVING_END");
            }
            if let Some(next) = w.generated
                && now.wrapping_sub(next) >= 0
            {
                let ok = add_mark(r, modifier, now, false, false)?;
                let s = &r.skills.skills[&WAVE_MARK];
                r.common_skills.waves.generated = Some(if ok {
                    next.wrapping_add(GetLevelData(s, 2, s.level, Some(modifier)))
                } else {
                    now.wrapping_add(100)
                });
            }
        }
        for e in &mut fx.status_layers {
            e.attached = false;
        }
        self.asura.draw_mind(r, fx)?;
        if self.loaded.contains(&WAVE_MARK) {
            self.asura.draw_marks(r, fx)?;
        }
        fx.status_layers.retain(|e| e.attached);
        Ok(())
    }
}

/// 5C2540、5C32D0 敌方检查高度，友方使用另一个扫描器，同时投影两种暴击率。
pub(crate) fn scan_dot_area(
    r: &mut CharacterRuntime,
    now: i32,
    owner: AuraActor,
    actors: &[AuraActor],
    changes: &mut AuraChanges,
) {
    let Some(area) = &mut r.common_skills.waves.dot else {
        return;
    };
    area.friendly.scan(now, owner, actors, 250);
    for &id in &area.friendly.members {
        changes.insert_pair(id, 0x35, area.critical.clone(), |old, new| new <= old);
    }
    area.enemy.scan_relation(now, owner, actors, 250, true);
    for actor in actors {
        if actor.excluded || actor.position[2] > area.height {
            area.enemy.members.remove(&actor.identity);
        }
    }
    let active = !area.enemy.members.is_empty();
    if active != area.enemies {
        area.enemies = active;
        r.resources.outputs.push(if active {
            ActionOutput::StatusLoop("QUAKE_WAVE_LOOP".into(), 8)
        } else {
            ActionOutput::StopSoundGroup(8)
        });
    }
}

use crate::character::equipment_effects::{ContinuousHp, Restore};
struct DamageTarget {
    clock: ContinuousHp,
    source: Arc<GraphicSource>,
    particles: Emitter,
}

impl WaveEffects {
    /// 房间成员随地图注销。保留开关、印队列、受击层和施放时读到的参数。
    pub(crate) fn leave_room(&mut self) {
        self.replay_loops = true;
        if let Some(area) = &mut self.dot {
            area.enemies = false;
            area.targets.clear();
            area.friendly = CNRDAuraModule::new(area.friendly.aura.clone(), None, None);
            area.enemy = CNRDAuraModule::new(area.enemy.aura.clone(), None, None);
        }
    }
}

impl WaveResources {
    /// 5C2BC0 进入范围时记录智力和每秒生命变化。5AF5D8 每个敌人的 PTL 使用自己的身高。
    pub(crate) fn damage_targets(
        &self,
        r: &mut CharacterRuntime,
        scene: &mut ParticleScene,
        now: i32,
        divisor: f32,
        actors: &[AuraActor],
        sizes: &BTreeMap<[u16; 2], crate::passive_object::visibility::BodySize>,
        changes: &mut Vec<([u16; 2], Restore)>,
    ) -> Result<()> {
        let Some(area) = &mut r.common_skills.waves.dot else {
            return Ok(());
        };
        area.targets
            .retain(|id, _| area.enemy.members.contains(id) && sizes.contains_key(id));
        let Some(source) = &self.damage else {
            return Ok(());
        };
        for point in actors {
            let id = point.identity;
            if !area.enemy.members.contains(&id) {
                continue;
            }
            let Some(size) = sizes.get(&id) else {
                continue;
            };
            if let std::collections::btree_map::Entry::Vacant(entry) = area.targets.entry(id) {
                let mut graphic = source.as_ref().clone();
                // 5AF5C6..5AF650 只写本实例的 X、Z，保留 PTL 的纵深。
                let range = &mut graphic.parameters().area;
                range[2] = size.height;
                if let Some(half_width) = size.idle_half_width {
                    range[0] = half_width.wrapping_mul(2);
                }
                let intelligence = r.attributes.primary_stats()?[1];
                let scale = if r.regeneration_scene.pvp_elapsed_ms.is_some() {
                    1.
                } else {
                    r.attributes.scaling(5)
                };
                let amount = area.damage[usize::from(id[0] == 0x111)];
                let per_second = -(f64::from(amount)
                    * (1.
                        + f64::from((f64::from(intelligence) * scale) as f32) / f64::from(divisor)))
                    as f32;
                entry.insert(DamageTarget {
                    clock: ContinuousHp {
                        start: now,
                        per_second,
                        delivered: 0,
                    },
                    source: Arc::new(graphic),
                    particles: scene.emitter(now),
                });
            }
            let target = area.targets.get_mut(&id).unwrap();
            scene.emit_following(
                &target.source,
                &mut target.particles,
                point.position,
                now,
                None,
            )?;
            if let Some(row) = target.clock.advance(now) {
                changes.push((id, row));
            }
        }
        Ok(())
    }
}
