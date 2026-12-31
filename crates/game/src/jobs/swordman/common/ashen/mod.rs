//! 银光落刃复用跳跃攻击末帧。下落中按高度修正本击，着地后单独创建冲击波。
use crate::jobs::constants::swordman as skill_id;
use crate::jobs::constants::swordman::ASHEN_FORK;

use crate::global::skill::GetSkillLevel;
use crate::character::movement_control::RateSource;
use crate::global::animation::{GetAniFrameNumber, GetCurrentAnimation};
use crate::global::attack::{SetCurrentAttackBonusRate, SetCustomDamageType};
use crate::global::motion::SetZVelocity;
use crate::global::object::{GetDirection, GetState, GetZPos, IsMyControlObject};
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;
use crate::passive_object::StationaryCreation;

#[derive(Default)]
pub(super) struct Ashen {
    height: i32,
    falling: bool,
    interval: i32,
    remaining: i32,
    next: i32,
    percent: i32,
}
impl Techniques {
    /// 795EE0..79616B 暂停在跳跃攻击末帧，巨剑精通使用自己的重击次数和间隔。
    pub(super) fn enter_ashen(
        &mut self,
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
        kind: SwordmanWeapon,
        request: &StateRequest,
    ) -> Result<()> {
        ensure!(
            request.arguments.is_empty()
                && self.loaded.contains(&skill_id::ASHEN_FORK)
                && GetSkillLevel(&r.skills, ASHEN_FORK) > 0,
            "invalid ashen fork"
        );
        let height = GetZPos(r);
        let res = &mut r.resources;
        r.character.begin_common_entry(GetState(&r.action), res);
        r.action.begin_common_entry(res);
        let body = res
            .motions
            .body_motion(ActionMotion::JumpAttack, 0)
            .context("missing jump attack")?;
        res.motions.setCurrentAnimation(Some(body))?;
        let last = GetAniFrameNumber(
            GetCurrentAnimation(&res.motions)
                .context("missing jump motion")?
                .1,
        ) - 1;
        let attack = *self.attacks.get(&10).context("missing ashen attack")?;
        use crate::character::action_entry::ActionEntryEnvironment;
        res.install_attack_info(Some(attack))?;
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        let percent = v.percent(skill_id::ASHEN_FORK, 0);
        self.ashen = Ashen {
            height,
            percent,
            ..Default::default()
        };
        if v.unlocked(kind, &[(GreatSword, 1)]) {
            self.armored = true;
            self.ashen.interval = v.fixed(skill_id::HEAVY_SWORD_MASTERY, 3);
            self.ashen.remaining = v.fixed(skill_id::HEAVY_SWORD_MASTERY, 4);
        }
        SetCurrentAttackBonusRate(&mut res.motions.attack, percent - 100);
        res.weapon_attack(1, 3);
        res.play("SKYRADE_SWING");
        r.action.jump_attack_count += 1;
        r.action.current_attack_skill = skill_id::ASHEN_FORK;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        r.movement
            .SetStaticSpeedInfo([RateSource::Attack as i32, RateSource::Fixed as i32], [1000; 2], [1.; 2], &mut r.physics, res)?;
        r.action.ZStop(&mut r.physics, res)?;
        basic::directions(r, [GetDirection(&r.resources), Direction::Stopped])?;
        basic::finish_motion(
            r,
            ActionEntryRequest {
                state: request.state,
                arguments: vec![],
                reset_state_timer: true,
                reset_body_motion: true,
            },
        )?;
        let res = &mut r.resources;
        res.motions.seek_frame(last as i32, res.now_ms)?;
        res.motions.set_paused(true, res.now_ms)?;
        if self.armored {
            SetCustomDamageType(&mut res.motions, Some(1), res.now_ms)?;
        }
        Ok(())
    }

    /// 78AA0A 的下落速度和 B2FAA0 定时重置。780D40、780E60 的高度修正不累加到下一击。
    pub(crate) fn advance_ashen(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        objects: &mut ObjectWorld,
    ) -> Result<()> {
        if GetState(&r.action).job::<State>() != Some(State::AshenFork) {
            return Ok(());
        }
        let now = r.resources.now_ms;
        if !self.ashen.falling {
            if r.resources.GetStateTimer() < 200 {
                return Ok(());
            }
            self.ashen.falling = true;
            self.ashen.next = now.wrapping_add(self.ashen.interval);
            basic::decelerate(r, 0, 470, 0)?;
            basic::directions(r, [GetDirection(&r.resources), Direction::Stopped])?;
            SetZVelocity(&mut r.physics, r.movement.movement_rate as f32 * -0.9)?;
            self.attach(&r.resources, fx, "jumpattackhold", 1, [0; 2])?;
        }
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        if self.ashen.remaining > 0 && now.wrapping_sub(self.ashen.next) >= 0 {
            self.ashen.next = self.ashen.next.wrapping_add(self.ashen.interval);
            self.ashen.remaining -= 1;
            self.ashen.percent = v.percent(skill_id::HEAVY_SWORD_MASTERY, 7);
            r.resources.motions.hit_history = Default::default();
        }
        let position = r.position();
        let fall = self.ashen.height - position[2] - v.fixed(skill_id::ASHEN_FORK, 0);
        let extra = if fall >= 0 {
            (fall * v.fixed(skill_id::ASHEN_FORK, 1) / 100).min(v.fixed(skill_id::ASHEN_FORK, 2))
        } else {
            0
        };
        SetCurrentAttackBonusRate(
            &mut r.resources.motions.attack,
            self.ashen.percent - 100 + self.ashen.percent * extra / 100,
        );
        if r.vertical_motion == crate::physics::AxisMotionState::Blocked && IsMyControlObject(r) {
            if self.ashen.height >= v.fixed(skill_id::ASHEN_FORK, 3) {
                let data = (v.level(skill_id::ASHEN_FORK, 2) as u16).to_le_bytes();
                let parameter = v.damage(skill_id::ASHEN_FORK, 1);
                let right = GetDirection(&r.resources) == Direction::Right;
                let def = self
                    .objects
                    .get(&20016)
                    .context("missing ashen wave")?
                    .clone();
                let id = objects.create_at_level(
                    def,
                    position.map(|v| v as f32),
                    right,
                    now,
                    parameter,
                )?;
                let o = objects
                    .instances
                    .iter_mut()
                    .find(|o| o.id == id)
                    .context("missing wave instance")?;
                o.apply_creation_data(&data)?;
                if let Some(owner) = r.network_identity {
                    o.stationary_creation = Some(Box::new(StationaryCreation::Scaled(
                        StationaryObjectPacket {
                            owner: Some(owner),
                            identity: o.local_identity(),
                            index: 20016,
                            parameter,
                            direction: if right {
                                ObjectDirection::Right
                            } else {
                                ObjectDirection::Left
                            },
                            position: position.map(|v| v as i16),
                            data,
                        },
                    )));
                }
            }
            AddSetStatePacketActiveObject(&mut r.queue, Action::SittingMotion, vec![], 0, true);
        }
        Ok(())
    }
}
