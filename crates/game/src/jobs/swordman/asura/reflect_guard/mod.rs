//! 79031D、79AFC1、78B6F4 鬼印珠从已有印取得数量，出手后独立飞行。
use crate::jobs::constants::swordman as skill_id;
use crate::global::effects::StartDrawCastGauge;
use crate::global::effects::EndDrawCastGauge;
use crate::global::skill::GetSkillLevel;
use crate::character::movement_control::RateSource;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::GetCastTime;
use super::*;
use crate::passive_object::{StationaryCreation, reflect_guard::Explosion};
use dnf_protocol::peer::{PassiveObjectPacket, StraightParticle};
use dnf_pvf::particle::ParticleDocument;

#[derive(Default)]
pub(super) struct ReflectGuard {
    source: Option<Arc<ParticleDocument>>,
    count: i32,
    until: Option<i32>,
    slash: bool,
    sound: bool,
    emitted: bool,
    expected: Option<[u8; 4]>,
}

impl Techniques {
    /// 动作 46、两个附层和 20032 发射器都沿用原资源入口。
    pub(super) fn load_reflect_guard(
        &mut self,
        a: &Archive,
        names: &mut Vec<String>,
    ) -> Result<()> {
        self.bead.source = Some(crate::passive_object::load_motion(
            a,
            "character/swordman/particle/reflectguardbead.ptl",
        )?);
        for index in [20032, 20048] {
            self.objects
                .insert(index, ObjectDefinition::load(a, index.into())?.into());
        }
        names.extend(["reflectguard/charge", "reflectguard/slash"].map(String::from));
        Ok(())
    }

    /// 79B036..79B17F 主体第一帧等待独立施法时间。模式 4 把刻印引向手部。
    pub(super) fn enter_bead(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        request: &StateRequest,
    ) -> Result<()> {
        let count = r.common_skills.wave_mark_count();
        ensure!(
            request.arguments.is_empty()
                && self.loaded.contains(&skill_id::REFLECT_GUARD)
                // 79031D 是本地发动门。79AFC1 接收动作不重查未广播的装备刻印数。
                && (count > 0 || !r.controlling)
                && GetSkillLevel(&r.skills, super::asura::WAVE_MARK) > 0
                && r.skills.skills[&skill_id::REFLECT_GUARD].level > 0
                && !r.hp.dead
                && request.state != r.action.state,
            "invalid reflect guard"
        );
        let now = r.resources.now_ms;
        let ms = GetCastTime(&r.skills.skills[&skill_id::REFLECT_GUARD], modifier);
        basic::begin_extra(r, 46, None)?;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        r.movement
            .SetStaticSpeedInfo([RateSource::Cast as i32; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        basic::directions(r, [Direction::Stopped; 2])?;
        basic::finish_motion(
            r,
            ActionEntryRequest {
                state: request.state,
                arguments: vec![],
                reset_body_motion: true,
                reset_state_timer: true,
            },
        )?;
        r.action.current_attack_skill = skill_id::REFLECT_GUARD;
        r.resources.motions.seek_frame(0, now)?;
        r.resources.motions.set_paused(true, now)?;
        self.bead.count = count;
        self.bead.until = Some(now.wrapping_add(ms));
        self.bead.slash = false;
        self.bead.emitted = false;
        self.bead.sound = false;
        StartDrawCastGauge(r, ms * r.movement.animation_rate / 1000, true);
        super::asura::begin_pull(r, now, ms);
        self.attach(&r.resources, fx, "reflectguard/charge", 1, [-35, -68])
    }

    /// 79357B、5CB5E0 提前打断恢复环绕，读条完成才清除转化的印。
    pub(super) fn leave_bead(&mut self, r: &mut CharacterRuntime) -> Result<()> {
        let now = r.resources.now_ms;
        super::asura::end_pull(r, self.bead.until.is_some_and(|end| now.wrapping_sub(end) >= 0));
        self.bead.until = None;
        EndDrawCastGauge(r);
        r.resources.motions.set_paused(false, now)?;
        Ok(())
    }

    /// 78B728 第 1 帧追加挥剑，第 4 帧本地、远端各播放一次音效，只有控制端创建。
    pub(crate) fn advance_bead(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        objects: &mut ObjectWorld,
    ) -> Result<()> {
        if GetState(&r.action).job::<State>() != Some(State::ReflectGuard) {
            return Ok(());
        }
        let now = r.resources.now_ms;
        if let Some(end) = self.bead.until {
            if now.wrapping_sub(end) < 0 {
                return Ok(());
            }
            self.bead.until = None;
            super::asura::end_pull(r, true);
            r.resources.motions.set_paused(false, now)?;
        }
        let frame = r
            .resources
            .motions
            .motion_snapshot()
            .context("reflect guard body")?
            .frame;
        if frame >= 1 && !self.bead.slash {
            self.attach(&r.resources, fx, "reflectguard/slash", 2, [0; 2])?;
            self.bead.slash = true;
        }
        if frame >= 4 && !self.bead.sound {
            self.bead.sound = true;
            r.resources.play("GHOST_BALL");
            r.resources.play("SM_RETURN_DISK");
            if IsMyControlObject(r) {
                self.bead
                    .spawn(r, objects, &self.objects, modifier, None, now)?;
            }
        }
        Ok(())
    }
}

impl ReflectGuard {
    /// 78B7C3..78BA11 每个额外的印独立修正五个等级列，4F2E70 按 WORD 顺序写入创建数据。
    pub(super) fn spawn(
        &mut self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        defs: &BTreeMap<u16, Arc<ObjectDefinition>>,
        modifier: &mut SkillModifierChain,
        peer: Option<(PassiveObjectPacket, u8)>,
        now: i32,
    ) -> Result<bool> {
        if self.emitted
            || (peer.is_none() && self.count <= 0)
            || GetState(&r.action).job::<State>() != Some(State::ReflectGuard)
        {
            return Ok(false);
        }
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        let doc = self.source.as_ref().context("missing reflect guard PTL")?;
        let base_life = v.level(skill_id::REFLECT_GUARD, 0) + 300;
        let extra_life = v.level(skill_id::REFLECT_GUARD, 4);
        // 4E9D00 的装备回调仅发生在控制方。944CEE 按 15h 的运动块加载寿命，
        // 从本技能允许的刻印数还原参数，不用接收者看到的印数否决正确的报文。
        let n = if let Some((packet, _)) = &peer {
            let max = v.fixed(skill_id::WAVE_MARK, 2);
            let Some(extra) = (0..max).find(|&n| base_life + n * extra_life == packet.motion.life) else {
                return Ok(false);
            };
            extra
        } else {
            self.count - 1
        };
        let damage = v.percent(skill_id::REFLECT_GUARD, 1) - 100 + n * v.percent(skill_id::REFLECT_GUARD, 3);
        let life = base_life + n * extra_life;
        let scale = v.level(skill_id::REFLECT_GUARD, 2) + n * v.level(skill_id::REFLECT_GUARD, 6);
        let values = [
            v.fixed(skill_id::REFLECT_GUARD, 1),
            scale,
            v.fixed(skill_id::REFLECT_GUARD, 2) + n * v.level(skill_id::REFLECT_GUARD, 5),
            v.percent(skill_id::REFLECT_GUARD, 7) - 100 + n * v.percent(skill_id::REFLECT_GUARD, 8),
            v.fixed(skill_id::REFLECT_GUARD, 3) * scale / 1000,
        ];
        let data = values.map(|x| (x as u16).to_le_bytes()).concat();
        let right = GetDirection(&r.resources) == Direction::Right;
        let mut position = r.position();
        position[0] += if right { 150 } else { -150 };
        position[2] += 68;
        let motion = StraightParticle {
            position,
            right,
            straight_x: true,
            speed: doc.axes[0].first,
            yaw: doc.rotation[0].try_into()?,
            pitch: doc.rotation[1].try_into()?,
            roll: doc.rotation[2].try_into()?,
            life,
            alpha: doc.transparency.unwrap_or([100; 2]).map(|x| x as u8),
        };
        let identity = if let Some((p, seat)) = peer {
            if IsMyControlObject(r)
                || Some(p.owner) != r.network_identity
                || p.secondary != [u16::MAX, 0]
                || p.identity[0] != passive_network(seat)
                || p.identity[1] == u16::MAX
                || p.index != 20032
                || p.parameter != damage
                || p.motion != motion
                || p.data != data
                || world
                    .instances
                    .iter()
                    .any(|o| o.local_identity() == p.identity)
            {
                return Ok(false);
            }
            Some(p.identity)
        } else {
            None
        };
        let obj =
            world.skill_particle(defs[&20032].clone(), doc, &motion, damage, now, identity)?;
        obj.reflect_guard_bead(values, now)?;
        if identity.is_some() {
            self.expected = Some([data[8], data[9], data[6], data[7]]);
        }
        if identity.is_none()
            && let Some(owner) = r.network_identity
        {
            obj.register_creation(owner, [u16::MAX, 0], motion, damage, data)?;
        }
        self.emitted = true;
        Ok(true)
    }
}

impl Techniques {
    /// 5FCEB3..5FCF58 由施法者创建原位爆炸，比例、百分比加成按 6B8AE0 公共爆炸参数安装。
    pub(super) fn create_bead_explosion(
        &self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        e: Explosion,
        remote: Option<[u16; 2]>,
        now: i32,
    ) -> Result<()> {
        let def = self.objects[&20048].clone();
        let id = if let Some([network, uid]) = remote {
            world.create_stationary(def, e.position, e.right, 0, now, (network, Some(uid)))?
        } else {
            world.create_at_level(def, e.position.map(|v| v as f32), e.right, now, 0)?
        };
        let o = world
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing reflect guard explosion")?;
        o.apply_creation_data(&e.data)?;
        if remote.is_none()
            && let Some(owner) = r.network_identity
        {
            o.stationary_creation = Some(Box::new(StationaryCreation::Explosion(
                StationaryObjectPacket {
                    owner: Some(owner),
                    identity: o.local_identity(),
                    index: 20048,
                    parameter: 0,
                    direction: e.right.into(),
                    position: e.position.map(|v| v as i16),
                    data: e.data,
                },
            )));
        }
        Ok(())
    }

    /// 944CEE 接收者只接受已核对过的 20032 中的两个爆炸参数，且不能自行再发射。
    pub(super) fn receive_bead_explosion(
        &mut self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        body: &[u8],
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        let p = StationaryObjectPacket::<4>::decode_body(body)?;
        if IsMyControlObject(r)
            || p.owner != r.network_identity
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || !p.direction.horizontal()
            || p.index != 20048
            || p.parameter != 0
            || self.bead.expected != Some(p.data)
            || world
                .instances
                .iter()
                .any(|o| o.local_identity() == p.identity)
        {
            return Ok(false);
        }
        self.create_bead_explosion(
            r,
            world,
            Explosion {
                position: p.position.map(i32::from),
                right: p.direction.initial_right(),
                data: p.data,
            },
            Some(p.identity),
            now,
        )?;
        self.bead.expected = None;
        Ok(true)
    }
}
