//! CNFighter 6EF128、6E6917、6DEB00。动作负责投种，怪物负责受击开花，施放者负责爆炸物件。
use crate::character::movement_control::RateSource;
use crate::global::animation::{GetCurrentFrameIndex, SetfRotateAngle};
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetIntData, GetLevelData, GetPower, GetSkillLevel};
use crate::global::state::AddSetStatePacketActiveObject;
use super::FighterState;
use crate::{
    character::{
        StateRequestQueue,
        action_entry::{ActionEntryRequest, CommonActionState},
        movement::MovementDirection,
        runtime::CharacterRuntime,
        skill_control::PlayerSkillInput,
        state::{CharacterState, PauseKind},
    },
    jobs::{
        basic,
        player::{EffectAnimation, PlayerCharacter, PlayerEffects},
    },
    numeric::truncate_i32,
    passive_object::{EffectClip, ObjectDefinition, ObjectSpawn, ObjectWorld, StationaryCreation},
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::{
    nudp::PeerMessage,
    peer::{
        SkillEffectPacket, StationaryObjectPacket, SummonMonster, SummonPacket, SummonParameters,
    },
};
use dnf_pvf::Archive;
use std::{cell::Cell, sync::Arc};
mod shield;

/// 6DECEF 未成长时只退场；成长后可引爆，满级不再按阶段读取减伤与缩放。
pub(crate) const SEED: i32 = 0;
pub(crate) const FIRST_BLOOM: i32 = 1;
pub(crate) const FULL_BLOOM: i32 = 3;

pub(crate) const MONSTER: u16 = 60012;
pub(crate) const BLAST: u16 = 21021;
pub(crate) use crate::jobs::constants::fighter::NEN_FLOWER as SKILL;

#[derive(Clone, Copy)]
struct Distances {
    create: i32,
    height: i32,
    land: i32,
    term: i32,
}

#[derive(Clone, Copy)]
pub(crate) struct Cast {
    pub(crate) quality: usize,
    origin: [i32; 3],
    right: bool,
    count: i32,
    skill_level: u8,
    level: u8,
    distances: Distances,
    pub(crate) duration: i32,
    pub(crate) thresholds: [i32; 3],
    pub(crate) next: i32,
    created: i32,
}

/// 6D8FC0 先整除角步长，再从角色面向展开；纵深投影直到加上脚底坐标后才截断。
fn project(origin: [i32; 3], right: bool, count: i32, index: i32, radius: i32, z: i32) -> [i32; 3] {
    let degree = 90 - 360 / count * (index + 2);
    let (sin, cos) = crate::global::math::ToRadian(f64::from(degree)).sin_cos();
    let dx = truncate_i32(f64::from(cos as f32) * f64::from(radius));
    let y = truncate_i32(
        f64::from(sin as f32) * 29. * f64::from(radius) * f64::from(0.01_f32)
            + f64::from(origin[1]),
    );
    [origin[0] + if right { dx } else { -dx }, y, z]
}

impl Cast {
    /// 分别取 SD 的创建半径、高度与落地半径。出生方向仍用 6E69E4 的 X 比较。
    pub(crate) fn point(self, index: i32, land: bool) -> [i32; 3] {
        let d = self.distances;
        project(
            self.origin,
            self.right,
            self.count,
            index,
            if land { d.land } else { d.create },
            if land { 0 } else { d.height },
        )
    }
    /// 7D699E 以本次编排的批次乘 SD 爆炸间隔。
    pub(crate) fn term(self) -> i32 {
        self.distances.term
    }
    /// 6E69B9 的七字节与种子序号分别交给 16h 的参数和工厂参数，沿用召唤工厂的地图边界。
    pub(crate) fn next_packet(
        &mut self,
        source: [u16; 2],
        team: u16,
        identity: [u16; 2],
        map: &crate::world::CNRDMap,
        replica: bool,
    ) -> Option<SummonPacket> {
        while self.next < if replica { self.count } else { self.created } {
            let i = self.next;
            self.next += 1;
            let position = self.point(i, false);
            if !(0..map.columns() as i32 * 16).contains(&position[0])
                || !(0..map.rows() as i32 * 12).contains(&position[1])
            {
                continue;
            }
            return Some(SummonPacket {
                channel: false,
                source,
                inherited: 0,
                team,
                monsters: vec![SummonMonster {
                    index: MONSTER,
                    identity,
                    level: self.level,
                    direction: u8::from(self.right ^ (position[0] < self.origin[0])),
                    position: position.map(|v| v as i16),
                    action: 0,
                    data: vec![],
                    parameters: Some(SummonParameters {
                        link: 0,
                        on_source_lost: 2,
                        skill_level: self.skill_level,
                        lifetime: 0,
                    }),
                    factory_argument: i as u32,
                    field_2d50: 0,
                }],
            });
        }
        None
    }
}

pub(in crate::jobs) struct NenFlower {
    start: usize,
    throw: EffectClip,
    blast: Arc<ObjectDefinition>,
    distances: Distances,
    cast: Cell<Option<Cast>>,
    detonate: bool,
    pub(in crate::jobs) shield: shield::Shield,
    notifications: Vec<PeerMessage>,
    replicas: Vec<([i32; 3], bool)>,
    flash: Option<i32>,
    flash_origin: [i32; 3],
    last_group: i32,
}

/// 6EF349 与 6D94E4 的两个独立前后层共用角色附层缓存，不改 CHR 主体。
fn load_pair(
    pvf: &Archive,
    effects: &mut Vec<EffectAnimation>,
    paths: [&'static str; 2],
    now: i32,
) -> Result<()> {
    for (path, layer) in paths.into_iter().zip([-1, 1]) {
        effects.push(EffectAnimation::cached(pvf, path, layer, now)?);
    }
    Ok(())
}

impl NenFlower {
    /// 6EF1A4 选 CHR 附加动作 43。四个场景参数从本版 fighter.sd 取值。
    pub(super) fn load(
        pvf: &Archive,
        r: &mut CharacterRuntime,
        effects: &mut Vec<EffectAnimation>,
        melee_start: usize,
    ) -> Result<Self> {
        let now = r.resources.now_ms;
        r.resources.motions.load_extra(pvf, 43, now)?;
        let start = effects.len() - melee_start;
        load_pair(
            pvf,
            effects,
            [
                "character/fighter/effect/animation/nenflower/start1.ani",
                "character/fighter/effect/animation/nenflower/start2.ani",
            ],
            now,
        )?;
        let sd = dnf_pvf::sd::Document::parse(&pvf.read("data/skill/fighter.sd")?)?;
        Ok(Self {
            start,
            throw: EffectClip::load(
                pvf,
                "character/fighter/effect/animation/nenflower/throw.ani",
            )?,
            blast: Arc::new(ObjectDefinition::load(pvf, BLAST.into())?),
            distances: Distances {
                create: sd.int("nf create distance")?,
                height: sd.int("nf create height")?,
                land: sd.int("nf land distance")?,
                term: sd.int("nf blast term")?,
            },
            cast: Cell::new(None),
            detonate: false,
            shield: shield::Shield::load(pvf, effects, melee_start, now)?,
            notifications: Vec::new(),
            replicas: Vec::new(),
            flash: None,
            flash_origin: [0; 3],
            last_group: -1,
        })
    }

    /// 6E983F 投种后保留本次施放记录，末个种子或花朵消失后才恢复首次发动。
    pub(super) fn planted(&self) -> bool {
        self.cast.get().is_some()
    }

    /// 6E983F 先匹配同一指令；已放种子交 6DEB00 查场上花朵，不重复扣除 MP 与材料。
    pub(super) fn request(
        &mut self,
        input: &mut impl PlayerSkillInput,
        queue: &mut StateRequestQueue,
    ) -> Result<bool> {
        if input.match_skill(SKILL)?.is_none() {
            return Ok(false);
        }
        if self.planted() {
            self.detonate = true;
            return Ok(true);
        }
        basic::request_matched_skill(
            input,
            queue,
            SKILL,
            CharacterState::for_job(FighterState::NenFlower),
            &[],
        )
    }

    /// 6EF128 进入前保存朝向与位置，停双轴并按施放速度推进，技能消费只发生在输入端。
    pub(super) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        quality: usize,
    ) -> Result<()> {
        ensure!(
            entry.arguments.is_empty() && GetSkillLevel(&r.skills, SKILL) > 0,
            "invalid NenFlower"
        );
        basic::begin_extra(r, 43, None)?;
        r.action.current_attack_skill = SKILL;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        basic::directions(r, [MovementDirection::Stopped; 2])?;
        r.movement
            .SetStaticSpeedInfo([RateSource::Cast as i32, RateSource::Cast as i32], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        let s = &r.skills.skills[&SKILL];
        let count = GetIntData(s, 1, Some(m));
        ensure!(count > 0, "invalid NenFlower count");
        let power = truncate_i32(
            f64::from(GetLevelData(s, 1, s.level, Some(m))) * f64::from(r.attack_damage_rate),
        );
        self.cast.set(Some(Cast {
            quality,
            origin: r.position(),
            right: GetDirection(&r.resources) == MovementDirection::Right,
            count,
            skill_level: s.level.try_into()?,
            level: GetLevelData(s, 0, s.level, Some(m)).try_into()?,
            duration: GetIntData(s, 2, Some(m)),
            thresholds: [
                power * GetIntData(s, 3, Some(m)) / 100,
                power * GetIntData(s, 4, Some(m)) / 100,
                power,
            ],
            distances: self.distances,
            next: 0,
            created: 0,
        }));
        self.detonate = false;
        self.replicas.clear();
        self.last_group = -1;
        self.release_flash(fx, r.resources.now_ms);
        let [x, y, z] = r.position();
        self.flash_origin = [x, y + 300, 0];
        fx.flashes
            .push(crate::character::action_effects::FlashScreen {
                origin: [x, y + 50, z],
                start: r.resources.now_ms,
                spans: [200, 60000, 100],
                rgba: [0, 0, 0, 50],
                effect: 0,
                layer: dnf_pvf::town::Layer::Bottom,
            });
        self.flash = Some(r.resources.now_ms);
        r.resources.play("FT_NENKA");
        if quality > 1 {
            fx.attach_melee_range(r, 1., [0; 2], self.start..self.start + 2)?;
        }
        basic::finish_motion(r, entry)
    }

    /// 6D8F60 转到暗幕第三帧，使用原淡出时长，不移除场上其他来源的闪屏。
    fn release_flash(&mut self, fx: &mut PlayerEffects, now: i32) {
        if let Some(start) = self.flash.take()
            && let Some(layer) = fx.flashes.iter_mut().find(|l| {
                l.start == start && l.spans == [200, 60000, 100] && l.rgba == [0, 0, 0, 50]
            })
        {
            layer.start = now;
            layer.spans = [0, 0, 100];
        }
    }

    /// 6E6930 按当前帧补发所有跨过的槽。投种图形按 51F090 独立播放，离开动作后不再补种。
    fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        self.shield.advance(r, m, fx, &mut self.notifications)?;
        let Some(mut cast) = self.cast.get() else {
            return Ok(());
        };
        if r.hp.dead {
            self.cast.set(None);
            self.detonate = false;
            self.release_flash(fx, r.resources.now_ms);
            return Ok(());
        }
        if GetState(&r.action).job::<FighterState>() != Some(FighterState::NenFlower) {
            if IsMyControlObject(r) && cast.created == 0 {
                self.cast.set(None);
                self.release_flash(fx, r.resources.now_ms);
            }
            return Ok(());
        }
        if crate::global::state::GetPauseType(&r.movement) == PauseKind::Full {
            return Ok(());
        }
        let Some(body) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        while cast.created < cast.count && cast.created <= GetCurrentFrameIndex(&body) - 2 {
            let p = cast.point(cast.created, false);
            let mut effect = self.throw.CreateDrawOnlyObject(r.resources.now_ms, p, cast.right)?;
            SetfRotateAngle(
                &mut effect.animation,
                (r.damage.random_value() % 100) as f32 * 6.28 / 99.,
            );
            w.effects.push(effect);
            cast.created += 1;
        }
        self.cast.set(Some(cast));
        if IsMyControlObject(r) && body.finished {
            AddSetStatePacketActiveObject(&mut r.queue, CharacterState::Standing, vec![], 0, true);
        }
        Ok(())
    }
}

impl PlayerCharacter {
    /// 6D9320 和 6E6917 按同一角色时钟推进。
    pub(in crate::jobs) fn advance_nen_flower(&mut self) -> Result<()> {
        if let Some(f) = self.profession.fighter_mut() {
            f.flower.advance(
                &mut self.runtime,
                &mut self.skill_environment.modifier,
                &mut self.effects,
                &mut self.objects,
            )?;
        }
        Ok(())
    }
    /// 召唤入口和接收验证都只提交已核销的进度，不持有场景对象引用。
    pub(crate) fn nen_cast(&self) -> Option<&Cell<Option<Cast>>> {
        Some(&self.profession.fighter()?.flower.cast)
    }
    /// 尚有本帧新种子或场内存活的对象时由召唤调度继续处理。
    pub(crate) fn has_nen_flowers(&self) -> bool {
        self.profession.fighter().is_some_and(|f| f.flower.planted())
    }
    /// 跨帧保留投种尚未完成的状态，中断且已无对象时撤销二次发动。
    pub(crate) fn finish_nen_cast(&mut self, live: bool) -> bool {
        let Some(f) = self.profession.fighter_mut() else {
            return false;
        };
        f.flower.finish_cast(&self.runtime, &mut self.effects, live)
    }
    /// 6DEDAB 只在有能引爆的花朵时发送空正文 1A。
    pub(crate) fn announce_nen_blast(&mut self) {
        if let Some(f) = self.profession.fighter_mut() {
            f.flower.announce_blast(&mut self.runtime, &mut self.effects);
        }
    }
    /// 原 6E2431 空正文来自当前施放者。观察端从已核销的位置建立后续 15 的一次性验证列表。
    pub fn receive_nen_blast(&mut self, p: SkillEffectPacket<0>) -> bool {
        let Some(f) = self.profession.fighter_mut() else { return false };
        f.flower.receive_blast(&mut self.runtime, &mut self.effects, p)
    }
    /// 与公共 05/15 同一批次发送，保留 67 零字节与 72 单字节的实际长度。
    pub(crate) fn take_nen_notifications(&mut self) -> Vec<PeerMessage> {
        self.profession.fighter_mut()
            .map_or_else(Vec::new, |f| std::mem::take(&mut f.flower.notifications))
    }
}

/// 6F8DE1…6F8E53 三级用足额伤害与百分百尺寸，前两级逐列读取百分比。
fn blast_parameters(
    r: &CharacterRuntime,
    m: &mut SkillModifierChain,
    stage: i32,
) -> (i32, [u8; 3]) {
    let s = &r.skills.skills[&SKILL];
    let mut damage = GetPower(s, 2, Some(m));
    let mut scale = 100;
    if stage < FULL_BLOOM {
        damage = damage.wrapping_mul(GetIntData(s, stage + 4, Some(m))) / 100;
        scale = GetIntData(s, stage + 6, Some(m));
    }
    let [lo, hi] = (GetLevelData(s, 3, s.level, Some(m)) as u16).to_le_bytes();
    (damage, [lo, hi, scale as u8])
}

impl NenFlower {
    /// 4FA3A0 由角色世界创建定点物件，怪物退场并不销毁已经出手的 21021。
    fn create_blast(
        &self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        p: StationaryObjectPacket<3>,
    ) -> Result<()> {
        let binding = (!IsMyControlObject(r)).then_some((p.identity[0], Some(p.identity[1])));
        let id = w.stationary_with_binding(
            ObjectSpawn {
                definition: self.blast.clone(),
                level: p.parameter,
                master: p.owner.map(crate::action::Key::Character),
            },
            p.position.map(i32::from),
            p.direction.initial_right(),
            r.resources.now_ms,
            binding,
        )?;
        let o = w
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing CNNenFlowerBlast")?;
        o.apply_creation_data(&p.data)?;
        if IsMyControlObject(r) && p.owner.is_some() {
            o.stationary_creation = Some(Box::new(StationaryCreation::Additional(
                StationaryObjectPacket {
                    owner: p.owner,
                    identity: p.identity,
                    index: p.index,
                    direction: p.direction,
                    position: p.position,
                    parameter: p.parameter,
                    data: [],
                },
                p.data.to_vec(),
            )));
        }
        Ok(())
    }

    /// 15h 必须对应施放者已发出的某朵花，参数只接受完整的同一档技能值。
    pub(in crate::jobs) fn receive<const N: usize>(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        p: StationaryObjectPacket<N>,
    ) -> Result<bool> {
        if IsMyControlObject(r)
            || r.hp.dead
            || p.owner.is_none()
            || p.owner != r.network_identity
            || p.index != BLAST
            || !p.direction.horizontal()
            || GetSkillLevel(&r.skills, SKILL) <= 0
        {
            return Ok(false);
        }
        let Some(index) = self.replicas.iter().position(|(point, right)| {
            *point == p.position.map(i32::from) && *right == p.direction.initial_right()
        }) else {
            return Ok(false);
        };
        let Ok(data) = <[u8; 3]>::try_from(p.data.as_slice()) else {
            return Ok(false);
        };
        if !(FIRST_BLOOM..=FULL_BLOOM).any(|stage| blast_parameters(r, m, stage) == (p.parameter, data)) {
            return Ok(false);
        }
        self.create_blast(
            r,
            w,
            StationaryObjectPacket {
                owner: p.owner,
                identity: p.identity,
                index: p.index,
                direction: p.direction,
                position: p.position,
                parameter: p.parameter,
                data,
            },
        )?;
        self.replicas.swap_remove(index);
        Ok(true)
    }
}

impl PlayerCharacter {
    /// 7D59D0 → 6F8CD0 每一批只提交一次震屏，最后一批延长至九百毫秒。
    pub(crate) fn nen_blast(
        &mut self,
        stage: i32,
        group: i32,
        last: i32,
        position: [i32; 3],
        right: bool,
    ) -> Result<()> {
        let Some(f) = self.profession.fighter_mut() else {
            return Ok(());
        };
        f.flower.blast(&self.runtime, &mut self.skill_environment.modifier, &mut self.objects,
            &mut self.effects, stage, group, last, position, right)
    }
}

impl NenFlower {
    /// 清掉旧场景创建资格与未发通知，不改护盾恢复的原时间基准。
    pub(super) fn reset(&mut self, effects: &mut PlayerEffects, now: i32) {
        self.cast.set(None);
        self.detonate = false;
        self.notifications.clear();
        self.replicas.clear();
        self.release_flash(effects, now);
        self.shield.reset();
    }

    /// 跨帧等待投种，中断且无存活对象时解除本次创建资格。
    fn finish_cast(&mut self, r: &CharacterRuntime, effects: &mut PlayerEffects, live: bool) -> bool {
        let pressed = std::mem::take(&mut self.detonate);
        if !live && GetState(&r.action).job::<FighterState>() != Some(FighterState::NenFlower) {
            self.cast.set(None);
            self.release_flash(effects, r.resources.now_ms);
        }
        pressed
    }

    /// 双方只在已确认的引爆时撤下投种闪光，并以同一音效结束该次施放。
    fn start_blast(&mut self, r: &mut CharacterRuntime, effects: &mut PlayerEffects) {
        self.cast.set(None);
        self.release_flash(effects, r.resources.now_ms);
        r.resources.play("FT_NEN_FLOWER_EXPLOSION");
    }

    /// 6DEDAB 只在有能引爆的花朵时发送空正文 1A。
    fn announce_blast(&mut self, r: &mut CharacterRuntime, effects: &mut PlayerEffects) {
        self.start_blast(r, effects);
        if IsMyControlObject(r) && let Some(identity) = r.network_identity {
            self.notifications.push(SkillEffectPacket {
                identity, skill: SKILL as u8, data: [],
            }.message());
        }
    }

    /// 原 6E2431 依据已核销的投种位置建立后续 15 的一次性验证列表。
    fn receive_blast(&mut self, r: &mut CharacterRuntime, effects: &mut PlayerEffects, p: SkillEffectPacket<0>) -> bool {
        if IsMyControlObject(r)
            || r.hp.dead
            || Some(p.identity) != r.network_identity
            || i32::from(p.skill) != SKILL
        {
            return false;
        }
        let Some(cast) = self.cast.get().filter(|c| c.next > 0) else {
            return false;
        };
        self.replicas = (0..cast.next)
            .map(|i| {
                (
                    cast.point(i, true),
                    cast.right ^ (cast.point(i, false)[0] < cast.origin[0]),
                )
            })
            .collect();
        self.start_blast(r, effects);
        true
    }

    /// 7D59D0 → 6F8CD0 每批只触发一次震屏，末批延长，实际创建限于施放者控制端。
    fn blast(
        &mut self, r: &CharacterRuntime, modifier: &mut SkillModifierChain,
        world: &mut ObjectWorld, effects: &mut PlayerEffects,
        stage: i32, group: i32, last: i32, position: [i32; 3], right: bool,
    ) -> Result<()> {
        if GetSkillLevel(&r.skills, SKILL) <= 0 || r.hp.dead {
            return Ok(());
        }
        if group > self.last_group {
            self.last_group = group;
            world.outputs.push((
                0,
                position,
                right,
                crate::action::Command::Shake([4, if group == last { 900 } else { 300 }]),
            ));
            effects
                .flashes
                .push(crate::character::action_effects::FlashScreen {
                    origin: self.flash_origin,
                    start: r.resources.now_ms,
                    spans: [0, 0, self.distances.term],
                    rgba: [0, 0, 0, 200],
                    effect: 0,
                    layer: dnf_pvf::town::Layer::Bottom,
                });
        }
        if IsMyControlObject(r) {
            let (parameter, data) =
                blast_parameters(r, modifier, stage);
            self.create_blast(
                r,
                world,
                StationaryObjectPacket {
                    owner: r.network_identity,
                    identity: [u16::MAX; 2],
                    index: BLAST,
                    parameter,
                    position: position.map(|v| v as i16),
                    direction: right.into(),
                    data,
                },
            )?;
        }
        Ok(())
    }
}
