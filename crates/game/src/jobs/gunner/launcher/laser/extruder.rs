//! 711CDA 与 7245A3。准备完成时创建球，发射时仅向原物件提交一次状态三。
use crate::global::animation::{GetAnimationFrameIndex, IsEnd};
use crate::global::effects::flashScreen;
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetDirection, IsMyControlObject};
use crate::global::skill::{GetIntData, GetPower, GetSkill};
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;
use super::EXTRUDER as SKILL;
const BALL: u16 = 22237;

/// 711CDA 的三组 05 参数，发射附带实际蓄力时长。
pub(in crate::jobs::gunner) const EXTRUDER_READY: i32 = 0;
const CHARGE: i32 = 1;
const SHOOT: i32 = 2;

#[derive(PartialEq, Eq)]
enum Phase {
    Idle,
    Ready,
    Charge,
    Shoot,
}

pub(super) struct Extruder {
    layers: Layers,
    layer_base: i32,
    definition: Arc<ObjectDefinition>,
    phase: Phase,
    object: Option<u32>,
    lit: bool,
    limit: i32,
    extension: i32,
    quality: usize,
    local_owner: bool,
    view_center: Option<i32>,
}

/// 724684…724708 依次序列化球体最小及最大尺寸、半径、高度和各轴速度。
fn creation(r: &CharacterRuntime, m: &mut SkillModifierChain) -> Result<(i32, Vec<u8>)> {
    let s = GetSkill(&r.skills, SKILL)
        .filter(|s| s.level > 0)
        .context("missing Extruder")?;
    let limit = GetIntData(s, 0, Some(m));
    ChargeTime::fixed(limit)?;
    let mut data = Vec::with_capacity(12);
    for index in [6, 7, 10, 11, 12, 13] {
        let v = GetIntData(s, index, Some(m));
        data.extend_from_slice(&u16::try_from(if index == 10 { v / 2 } else { v })?.to_le_bytes());
    }
    Ok((limit, data))
}

/// 7124F3…7126DB 状态三重新查询蓄力上限和伤害，方向仅在发射这一刻取值。
fn fire(r: &CharacterRuntime, m: &mut SkillModifierChain, elapsed: i32) -> Result<Vec<i32>> {
    let s = &r.skills.skills[&SKILL];
    let time = ChargeTime::fixed(GetIntData(s, 0, Some(m)))?;
    let (power, full) = time.resolve(elapsed, GetPower(s, 0, Some(m)), GetPower(s, 1, Some(m)))?;
    let damage = truncate_i32(f64::from(power) * launcher::attack_rate(r, m, SKILL));
    let mut range = |i| {
        time.resolve(
            elapsed,
            GetIntData(s, i, Some(m)),
            GetIntData(s, i + 1, Some(m)),
        )
        .map(|v| v.0)
    };
    let (ball, explosion, speed) = (range(6)?, range(8)?, range(3)?);
    let angle = match r.resources.input_directions[1] {
        MovementDirection::Up => -GetIntData(s, 5, Some(m)),
        MovementDirection::Down => GetIntData(s, 5, Some(m)),
        _ => 0,
    };
    let mut args = vec![
        ball,
        explosion,
        GetIntData(s, 2, Some(m)),
        damage,
        speed,
        angle,
        i32::from(full),
    ];
    let aim = launcher::accuracy(r);
    if aim != 0. {
        args.push(truncate_i32(f64::from(aim) * -10.));
    }
    Ok(args)
}

impl Extruder {
    /// 711DD0、712084 与 71224D 将准备、蓄力和发射层分别放到原插槽。
    pub(super) fn load(a: &Archive, r: &mut CharacterRuntime, female: bool) -> Result<Self> {
        for i in 37..=39 {
            r.resources.motions.load_extra(a, i, r.resources.now_ms)?;
        }
        macro_rules! ani {
            ($p:literal) => {
                concat!("character/gunner/effect/animation/extruder/", $p, ".ani")
            };
        }
        Ok(Self {
            // 711D53…711D66 按 +2414 计算 +39F8，后续只改变 +104 的层序。
            layer_base: if female { 0 } else { -10 },
            layers: Layers::load(
                a,
                &[
                    ani!("bodyready1"),
                    ani!("bodyready2"),
                    ani!("glowready"),
                    ani!("ballready1"),
                    ani!("ballready2"),
                    ani!("ballready3"),
                    ani!("ballready4"),
                    ani!("ballready5"),
                    ani!("bodycharge"),
                    ani!("glowcharge"),
                    ani!("bodyfullcharge"),
                    ani!("glowfullcharge"),
                    ani!("bodyshoot1"),
                    ani!("bodyshoot2"),
                    ani!("glowshoot1"),
                    ani!("glowshoot2"),
                    ani!("glowshoot3"),
                    ani!("glowshoot4"),
                    ani!("glowshoot5"),
                    ani!("glowshoot6"),
                ],
            )?,
            definition: Arc::new(ObjectDefinition::load(a, BALL.into())?),
            phase: Phase::Idle,
            object: None,
            lit: false,
            limit: 0,
            extension: 0,
            quality: 0,
            local_owner: false,
            view_center: None,
        })
    }

    /// 71F299…71F2E6 对主视角取 48F660 的中心，宽屏左右扩展量在视口投影中抵消。
    pub(super) fn set_view(&mut self, frame: crate::particle_quality::EffectFrame) {
        self.quality = frame.grade;
        self.local_owner = frame.local_owner;
        self.view_center = frame.origins.map(|origins| frame.view_width / 2 - origins[0][0]);
    }

    /// 7126F0…71274B 只在主视角叠加两次闪光，600F60 的层号分别为 6 和 2。
    fn fire_feedback(&self, r: &CharacterRuntime, e: &mut PlayerEffects) {
        use dnf_pvf::town::Layer;
        for (spans, rgba, effect, layer) in [
            ([0, 30, 0], [255, 255, 255, 50], 2, Layer::Cover),
            ([30, 30, 80], [0, 0, 0, 100], 0, Layer::Bottom),
        ] {
            flashScreen(
                e,
                false,
                crate::character::action_effects::FlashScreen {
                    origin: r.position(),
                    start: r.resources.now_ms,
                    spans,
                    rgba,
                    effect,
                    layer,
                },
            );
        }
    }

    /// 就绪前也要保留指令或触屏快捷键的按住关系。
    pub(super) fn hold(&self, r: &CharacterRuntime) -> SkillHold {
        match self.phase {
            Phase::Ready => SkillHold::active(0, self.limit),
            Phase::Charge => SkillHold::active(ChargeTime::elapsed(&r.resources), self.limit),
            _ => SkillHold::default(),
        }
    }

    /// 不与普通重火器的 26 状态共享生命周期。
    pub(super) fn active(&self) -> bool {
        self.phase != Phase::Idle
    }

    /// 72475B、72481D。准备段松手发零时长，蓄力期达到第二个期限会自动发射。
    pub(super) fn process(
        &self,
        keys: &ChargeInput,
        input: &PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        held: &BTreeSet<i32>,
        res: &CharacterResources,
    ) -> Result<bool> {
        let down = keys.held(input, held, res);
        let args = match self.phase {
            Phase::Ready if self.object.is_some() => {
                if down {
                    vec![CHARGE]
                } else {
                    vec![SHOOT, 0]
                }
            }
            Phase::Charge => {
                let Some(t) = ChargeTime::fixed(
                    self.limit
                        .checked_add(self.extension)
                        .context("Extruder hold overflow")?,
                )?
                .release_at_limit(res, down) else {
                    return Ok(false);
                };
                vec![SHOOT, t]
            }
            _ => return Ok(false),
        };
        Ok(AddSetStatePacketActiveObject(
            queue,
            CharacterState::for_job(GunnerState::Extruder),
            args,
            1,
            true,
        ))
    }

    /// 70C6EE 未发射的球与角色动作一起终止；已经离枪的球由自己的物件状态推进。
    pub(super) fn leave(
        &mut self,
        next: &StateRequest,
        e: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        self.layers.clear(e);
        if next.state.job::<GunnerState>() == Some(GunnerState::Extruder) {
            return Ok(());
        }
        if let Some(id) = self.object.take()
            && self.phase != Phase::Shoot
            && let Some(o) = w
                .instances
                .iter_mut()
                .find(|o| o.id == id && !o.dead && o.native_controls())
        {
            o.destroy()?;
        }
        self.phase = Phase::Idle;
        Ok(())
    }

    /// 711EF4、712333 对当前 ANI 实例所有帧覆写翻转，避免重复绘制与重复判交。
    fn attach(
        &mut self,
        r: &CharacterRuntime,
        e: &mut PlayerEffects,
        i: usize,
        order: i32,
        offset: [i32; 2],
    ) -> Result<()> {
        // 711F31、71F198、71219E、71F268 保留末帧。准备第二层、球一与发射层自动卸下。
        let detach = matches!(i, 1 | 3 | 12..=19);
        self.layers.attach_effect(r, e, i, self.layer_base + order, offset, detach)?;
        if matches!(i, 6 | 7 | 18 | 19) {
            e.animations[self.layers.slots.as_ref().unwrap().start + i]
                .animation
                .set_flip_type(3);
        }
        Ok(())
    }

    /// 71217B 和 71F217 在同一个层序上更换两张蓄力动画。
    fn charge(&mut self, r: &CharacterRuntime, e: &mut PlayerEffects, i: usize) -> Result<()> {
        self.layers.clear(e);
        self.attach(r, e, i, 1, [0; 2])?;
        self.attach(r, e, i + 1, 2, [0; 2])
    }

    /// 711D53、711FF1、712218 三个主体的倍率来源分别为 3、0、3。
    pub(super) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        m: &mut SkillModifierChain,
        e: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        let s = GetSkill(&r.skills, SKILL)
            .filter(|s| s.level > 0)
            .context("unlearned Extruder")?;
        match entry.arguments.as_slice() {
            [EXTRUDER_READY] if self.phase == Phase::Idle => {
                self.phase = Phase::Ready;
                self.object = None;
                self.lit = false;
                self.limit = GetIntData(s, 0, Some(m));
                ChargeTime::fixed(self.limit)?;
                motion(r, entry, 37, 1000, 3)?;
                self.attach(r, e, 0, 1, [0; 2])?;
                if self.quality == 2 {
                    self.attach(r, e, 1, 2, [0; 2])?;
                }
                self.attach(r, e, 3, 3, [0; 2])?;
            }
            [CHARGE] if self.phase == Phase::Ready => {
                self.limit = GetIntData(s, 0, Some(m));
                self.extension = GetIntData(s, 1, Some(m));
                ensure!(
                    self.limit > 0 && self.extension >= 0,
                    "invalid Extruder charge"
                );
                self.phase = Phase::Charge;
                self.lit = false;
                motion(r, entry, 38, 1000, 0)?;
                self.charge(r, e, 8)?;
            }
            &[SHOOT, t]
                if t >= 0
                    && (self.phase == Phase::Charge || self.phase == Phase::Ready && t == 0) =>
            {
                let shake = self.local_owner.then(|| s.shake_screen(-1)).flatten();
                self.phase = Phase::Shoot;
                motion(r, entry, 39, 1000, 3)?;
                for (i, q, layer) in [
                    (12, 0, 1),
                    (13, 2, 2),
                    (14, 1, 3),
                    (15, 1, 4),
                    (16, 1, 4),
                    (17, 2, 4),
                    (18, 1, 5),
                    (19, 1, 6),
                ] {
                    if self.quality >= q {
                        self.attach(
                            r,
                            e,
                            i,
                            layer,
                            match i {
                                18 => [97, -69],
                                19 => [117, -69],
                                _ => [0; 2],
                            },
                        )?;
                    }
                }
                if IsMyControlObject(r)
                    && let Some(o) = w
                        .instances
                        .iter_mut()
                        .find(|o| Some(o.id) == self.object && !o.dead)
                {
                    o.extruder_state(crate::passive_object::PassiveObject::EXTRUDER_FLY, &fire(r, m, t)?, r.resources.now_ms)?;
                    if self.local_owner {
                        self.fire_feedback(r, e);
                    }
                    if let Some(shake) = shake {
                        w.outputs.push((
                            0,
                            r.position(),
                            GetDirection(&r.resources) == MovementDirection::Right,
                            Command::Shake(shake),
                        ));
                    }
                }
            }
            _ => anyhow::bail!("invalid Extruder phase"),
        }
        Ok(())
    }

    /// 72470D 创建包和接收端 94500B 复用相同的构造与附加区解释。
    fn create(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        p: StationaryObjectPacket<0>,
        data: Vec<u8>,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        let id =
            crate::global::projectile::SendCreatePassiveObjectPacketPos(w, self.definition.clone(), p, data, now, IsMyControlObject(r))?;
        let o = w
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing CNExtruder")?;
        o.start_extruder(now, self.quality, self.local_owner)?;
        self.object = Some(id);
        Ok(())
    }

    /// 角色状态尚未发射，来源、定点身份、参数和六项附加列均须一致。
    pub(super) fn receive<const N: usize>(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        p: &StationaryObjectPacket<N>,
        seat: u8,
    ) -> Result<bool> {
        let (_, right) = muzzle(r, 188, 71);
        if N != 12
            || IsMyControlObject(r)
            || !matches!(self.phase, Phase::Ready | Phase::Charge)
            || self.object.is_some()
            || p.index != BALL
            || p.owner.is_none()
            || p.owner != r.network_identity
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || p.direction != right.into()
            || w.instances
                .iter()
                .any(|o| o.network_identity() == Some(p.identity))
        {
            return Ok(false);
        }
        let (limit, data) = creation(r, m)?;
        if p.parameter != limit || p.data.as_slice() != data {
            return Ok(false);
        }
        let head = StationaryObjectPacket {
            owner: p.owner,
            identity: p.identity,
            index: BALL,
            parameter: limit,
            direction: p.direction,
            position: p.position,
            data: [],
        };
        self.create(r, w, head, data)?;
        Ok(true)
    }

    /// 71F121、71F217 与 71F3BA 的附层变更按当前动画帧、状态时钟分别判断。
    pub(super) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        e: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        self.layers.inherit_speed(r, e)?;
        let base = self
            .layers
            .slots
            .as_ref()
            .context("missing Extruder layers")?
            .start;
        let elapsed = ChargeTime::elapsed(&r.resources);
        let body = r
            .resources
            .motions
            .motion_snapshot()
            .context("missing Extruder action")?;
        match self.phase {
            Phase::Ready => {
                if !self.lit
                    && GetAnimationFrameIndex(&e.animations[base + 3].animation)
                        .is_some_and(|f| f >= 7)
                {
                    for i in 4..if self.quality == 0 { 6 } else { 8 } {
                        self.attach(r, e, i, i as i32, [188, -71])?;
                    }
                    self.attach(r, e, 2, 2, [0; 2])?;
                    r.resources.play("EXTRUDER_BLACK_READY");
                    self.lit = true;
                }
                if IsMyControlObject(r) && body.finished && self.object.is_none() {
                    if !w.permits_creation(r.network_identity.map(Key::Character), BALL.into()) {
                        AddSetStatePacketActiveObject(
                            &mut r.queue,
                            CharacterState::Standing,
                            vec![],
                            0,
                            true,
                        );
                        return Ok(());
                    }
                    let (limit, data) = creation(r, m)?;
                    let (pos, right) = muzzle(r, 188, 71);
                    let head = StationaryObjectPacket {
                        owner: r.network_identity,
                        identity: [u16::MAX; 2],
                        index: BALL,
                        parameter: limit,
                        direction: right.into(),
                        position: pos.map(|v| v as i16),
                        data: [],
                    };
                    self.create(r, w, head, data)?;
                }
            }
            Phase::Charge => {
                if !self.lit && elapsed >= self.limit {
                    self.charge(r, e, 10)?;
                    if self.local_owner && let Some(x) = self.view_center {
                        let [_, y, z] = r.position();
                        e.zoom(r.resources.now_ms, 1.03, 30, 0, [x, y, z + 71], [true, true, false]);
                    }
                    self.lit = true;
                } else if self.lit
                    && e.animations[base + 10].attached
                    && IsEnd(&e.animations[base + 10].animation)
                {
                    self.charge(r, e, 8)?;
                }
            }
            Phase::Shoot => {
                if e.animations[base + 19].attached {
                    let clock = &mut e.animations[base + 19];
                    clock.offset[0] = 117
                        + GetUniformVelocity(0., 30., elapsed, clock.animation.clip.duration_ms());
                }
                if body.finished && IsMyControlObject(r) {
                    AddSetStatePacketActiveObject(
                        &mut r.queue,
                        CharacterState::Standing,
                        vec![],
                        0,
                        true,
                    );
                }
            }
            Phase::Idle => {}
        }
        Ok(())
    }
}
