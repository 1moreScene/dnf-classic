//! 铁山靠与寸拳。CHR 主体与攻击表独立索引，命中按真实受体的位置修正。
use super::{FighterState as State, strikes::layers};
use crate::{
    action::Command,
    character::{
        StateRequestQueue,
        action_entry::{ActionEntryRequest, CommonActionState},
        actions::CommonActionControl,
        equipment_effects::object_distance,
        motion_player::AttackSelection,
        movement::MovementDirection as Direction,
        runtime::CharacterRuntime,
        skill_control::PlayerSkillInput,
        state::{CharacterState, GravityMode},
    },
    collision::CollisionBox,
    jobs::{
        basic,
        player::{EffectAnimation, PlayerCharacter, PlayerEffects},
    },
    numeric::truncate_i32,
    passive_object::{BodyContact, EffectClip, ObjectDefinition, ObjectWorld},
    random::interpolate_range,
    skill::SkillModifierChain,
    world::{CNRDMap, PassiveObjectCollision},
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::StationaryObjectPacket;
use dnf_pvf::Archive;
use std::sync::Arc;

pub(in crate::jobs) const SUB: u16 = 21009;
const SHOULDER: i32 = 1;
const CLOSE: i32 = 19;

/// 5609F0 → 548E20，读取发动技能的震屏声明，不由动作名指定强度。
pub(super) fn shake(r: &CharacterRuntime, w: &mut ObjectWorld, id: i32) {
    if let Some(s) = r.skills.skills.get(&id).and_then(|s| s.shake_screen(-1)) {
        w.outputs.push((
            0,
            r.position(),
            r.resources.facing == Direction::Right,
            Command::Shake(s),
        ));
    }
}

#[derive(Default)]
struct Punch {
    first_ms: Option<i32>,
    next_negative: bool,
    moved_at: i32,
    targets: Vec<[u16; 2]>,
    deadlines: Vec<i32>,
    registration: Option<BodyContact>,
}

pub(in crate::jobs) struct Striker {
    shoulder: u32,
    close: u32,
    layers: usize,
    sub: Arc<ObjectDefinition>,
    front: EffectClip,
    pause: i32,
    punch: Punch,
    distance: i32,
    damage: [i32; 2],
    swung: bool,
}

impl Striker {
    /// 6F0040、6F2399 分别装入两份 CHR 数据。前景为独立动画，不能装在 OBJ 上重复绘制。
    pub(super) fn load(
        pvf: &Archive,
        r: &mut CharacterRuntime,
        fx: &mut Vec<EffectAnimation>,
        base: usize,
    ) -> Result<Self> {
        let now = r.resources.now_ms;
        for i in [15, 41] {
            r.resources.motions.load_extra(pvf, i, now)?;
        }
        let pause = r
            .resources
            .motions
            .attack_resource(pvf, AttackSelection::Extra(10))?
            .context("missing ClosePunch")?
            .hit_integer;
        let layers = layers(
            pvf,
            fx,
            &[
                "character/fighter/effect/animation/shouldercharge/up.ani",
                "character/fighter/effect/animation/shouldercharge/down.ani",
                "character/fighter/effect/animation/closepunchexecute.ani",
            ],
            now,
            base,
        )?;
        fx[base + layers + 1].layer = -1;
        Ok(Self {
            shoulder: r
                .resources
                .load_attack(pvf, AttackSelection::Extra(11))?
                .context("missing ShoulderCharge")?,
            close: r
                .resources
                .load_attack(pvf, AttackSelection::Extra(10))?
                .context("missing ClosePunch")?,
            sub: Arc::new(ObjectDefinition::load(pvf, SUB.into())?),
            front: EffectClip::load(
                pvf,
                "passiveobject/character/fighter/animation/closepunchsubfront.ani",
            )?,
            layers,
            pause,
            punch: Punch::default(),
            distance: 0,
            damage: [0; 2],
            swung: false,
        })
    }
    /// 6E8E19 与 6EAAC3 的共同来源，是否真的可取消仍由 +760 允许位判定。
    fn ground(state: CharacterState) -> bool {
        matches!(
            state,
            CharacterState::Standing
                | CharacterState::Running
                | CharacterState::NormalAttack
                | CharacterState::DashAttack
        ) || state.job::<State>() == Some(State::DashAfterDash)
            || super::striker_status::shift_state(state)
    }
    /// 6E8E30 允许从蹲伏施展铁山靠。
    pub(super) fn shoulder_input(
        c: &CommonActionControl,
        input: &mut impl PlayerSkillInput,
        q: &mut StateRequestQueue,
    ) -> Result<bool> {
        if !Self::ground(c.state) && c.state.job::<State>() != Some(State::Crouch) {
            return Ok(false);
        }
        basic::request_skill(
            input,
            q,
            SHOULDER,
            CharacterState::for_job(State::ShoulderCharge),
            &[],
        )
    }
    /// 6EAB11 寸拳只发无参数状态 29。
    pub(super) fn close_input(
        c: &CommonActionControl,
        input: &mut impl PlayerSkillInput,
        q: &mut StateRequestQueue,
    ) -> Result<bool> {
        if !Self::ground(c.state) {
            return Ok(false);
        }
        basic::request_skill(
            input,
            q,
            CLOSE,
            CharacterState::for_job(State::ClosePunch),
            &[],
        )
    }
    /// 6F8890 按职业状态表定位两个入口。
    pub(super) fn handles(state: CharacterState) -> bool {
        matches!(
            state.job::<State>(),
            Some(State::ShoulderCharge | State::ClosePunch)
        )
    }
    /// 6F0022 与 6F2319。铁山靠先保存两端百分数，实际碰撞时才插值。
    pub(super) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        req: ActionEntryRequest,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        ensure!(
            req.arguments.is_empty() && Self::handles(req.state),
            "invalid striker arguments"
        );
        let shoulder = req.state.job::<State>() == Some(State::ShoulderCharge);
        let id = if shoulder { SHOULDER } else { CLOSE };
        let s = r
            .skills
            .skills
            .get(&id)
            .filter(|s| s.level > 0)
            .context("unlearned striker skill")?;
        let percent = s.attack_percent(0, Some(m));
        let stopped = Direction::Stopped;
        let layer = self.layers;
        if shoulder {
            self.distance = s.static_data(0, Some(m));
            let boost = s.static_data(1, Some(m));
            self.damage = [percent.wrapping_mul(100 + boost) / 100 - 100, percent - 100];
            let speed = s.static_data(2, Some(m));
            let accel = s.static_data(3, Some(m));
            self.swung = false;
            basic::begin_motion(r, 41, self.shoulder)?;
            r.resources.motions.attack.damage_bonus = self.damage[1];
            CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
            basic::decelerate(r, 0, speed, accel)?;
            r.movement
                .set_rates([1, 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
            basic::directions(r, [r.resources.facing, stopped])?;
            r.action.set_gravity(
                GravityMode::WeightAdjusted,
                0,
                &mut r.physics,
                &mut r.resources,
            )?;
            basic::finish_motion(r, req)?;
            fx.attach_melee_range(r, 1., [0; 2], layer..layer + 2)?;
            r.resources.play(super::TABLE.sounds.dash_attack);
        } else {
            let mult =
                (1. + f64::from(s.level_data(1, s.level, Some(m))) * f64::from(0.01_f32)) as f32;
            let fixed =
                truncate_i32(f64::from(r.resources.attributes.attack_speed) * f64::from(mult));
            self.punch = Punch::default();
            basic::begin_motion(r, 15, self.close)?;
            r.resources.motions.attack.damage_bonus = percent - 100;
            CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
            r.movement.set_rates(
                [0; 2],
                [1000, fixed],
                [1.; 2],
                &mut r.physics,
                &mut r.resources,
            )?;
            basic::directions(r, [stopped; 2])?;
            basic::finish_motion(r, req)?;
            fx.attach_melee_range(r, 1., [0; 2], layer + 2..layer + 3)?;
            r.resources.play("FT_ONEINCH");
            r.resources.play("ONE_INCH_PUNCH");
        }
        Ok(())
    }
    /// 6E2CEF 首个非零帧和 6E8261 帧 1、2 的交替一像素横移。位移须通过地图阻挡。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        w: &mut ObjectWorld,
        map: Option<&CNRDMap>,
        objects: &[PassiveObjectCollision],
    ) -> Result<()> {
        // 同席在第一次回调即装入物件，进入下一帧后不再修改这一批次的直击名单。
        if matches!(self.punch.registration, Some(BodyContact::Local(_))) {
            self.punch.registration = None;
        }
        if !Self::handles(r.action.state) {
            return Ok(());
        }
        let Some(body) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        if r.action.state.job::<State>() == Some(State::ShoulderCharge) {
            if !self.swung && body.frame >= 1 {
                self.swung = true;
                r.resources.play("G_SHOULDER");
                shake(r, w, SHOULDER);
            }
        } else if matches!(body.frame, 1 | 2) {
            let elapsed = r
                .resources
                .now_ms
                .wrapping_sub(r.resources.state_started_ms);
            if elapsed >= self.punch.moved_at + 50 {
                let step = if (r.resources.facing == Direction::Right) ^ self.punch.next_negative {
                    1
                } else {
                    -1
                };
                r.physics.axes[0].position =
                    r.reachable_axis(0, r.position()[0] + step, map, objects) as f32;
                self.punch.moved_at = elapsed;
                self.punch.next_negative = !self.punch.next_negative;
            }
        }
        if r.controlling && body.finished {
            r.queue
                .request(CharacterState::Standing, vec![], 0, true, false);
        }
        Ok(())
    }
    /// 6DF147 +264 用原 ATK 的停顿减去首个目标以来的时差。
    pub(in crate::jobs) fn before(&mut self, r: &mut CharacterRuntime) {
        if r.action.state.job::<State>() == Some(State::ClosePunch) {
            let now = r.resources.now_ms;
            let first = *self.punch.first_ms.get_or_insert(now);
            r.resources.motions.attack.hit_integer =
                self.pause.wrapping_sub(now.wrapping_sub(first)).max(50);
        }
    }
    /// 6DFAB2 +268 按 +8 的纵深修正距离取倍率。
    pub(in crate::jobs) fn adjust_distance(&self, r: &mut CharacterRuntime, pos: [i32; 3]) {
        if r.action.state.job::<State>() == Some(State::ShoulderCharge) {
            let d = object_distance(r.position(), pos);
            r.resources.motions.attack.damage_bonus = truncate_i32(interpolate_range(
                self.damage[0] as f32,
                self.damage[1] as f32,
                d,
                self.distance,
            ));
        }
    }
    /// 6E0675..6E085A 每次直击登记受体，只有首次有效命中生成前景和一次 15h。
    pub(in crate::jobs) fn contact(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        id: [u16; 2],
        y: i32,
        bounds: CollisionBox,
        controller: Option<u16>,
        local: bool,
    ) -> Result<()> {
        if r.action.state.job::<State>() != Some(State::ClosePunch)
            || self.punch.targets.contains(&id)
        {
            return Ok(());
        }
        self.punch.targets.push(id);
        self.punch.deadlines.push(
            r.resources
                .now_ms
                .wrapping_add(r.resources.motions.attack.hit_integer),
        );
        if self.punch.targets.len() == 1 {
            let [x, _, z] = bounds.center();
            let right = r.resources.facing == Direction::Right;
            let packet = StationaryObjectPacket {
                owner: r.network_identity,
                identity: [u16::MAX, 0],
                index: SUB,
                parameter: r.skills.skills[&CLOSE]
                    .attack_percent(2, Some(m))
                    .wrapping_sub(100),
                position: [x as i16, (y - 1) as i16, (z - 1) as i16],
                direction: right.into(),
                data: [],
            };
            self.punch.registration = w.body_contact_creation(
                self.sub.clone(),
                packet,
                &self.punch.targets,
                controller,
                local,
                r.resources.now_ms,
            )?;
            w.effects.push(
                self.front
                    .independent(r.resources.now_ms, [x, y, z], right)?,
            );
        } else if let Some(registration) = &mut self.punch.registration {
            w.extend_body_contact(registration, &self.punch.targets);
        }
        shake(r, w, CLOSE);
        Ok(())
    }
    /// 6ED580 清除角色命中表，已生成的独立物件继续按自身动画推进。
    pub(super) fn leave(&mut self) {
        self.punch = Punch::default();
    }
}

impl PlayerCharacter {
    /// 6E81D0..6E825F 由攻击者逐帧提交 AD7F30。ABGR 低字节为红，最后 50ms 降低透明度。
    pub fn body_contact_overlays(&self) -> impl Iterator<Item = ([u16; 2], [u8; 4])> + '_ {
        let now = self.runtime.resources.now_ms;
        self.fighter.as_ref().into_iter().flat_map(move |f| {
            let p = &f.striker.punch;
            p.targets
                .iter()
                .zip(&p.deadlines)
                .filter_map(move |(&id, &end)| {
                    let elapsed = now.wrapping_sub(end);
                    (elapsed < 50)
                        .then_some((id, [200, 100, 0, if elapsed < 0 { 255 } else { 150 }]))
                })
        })
    }
}

#[cfg(test)]
mod tests;
