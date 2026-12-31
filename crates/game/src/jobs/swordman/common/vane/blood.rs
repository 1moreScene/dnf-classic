//! 785647、796170、78AB89。嗜魂之手与裂波斩共用抓取身份、目标绑定和受击通知。
use dnf_pvf::equipment::change_status as stat;
use crate::jobs::constants::swordman as skill_id;
use crate::character::movement_control::RateSource;
use crate::global::attack::SetCurrentAttackPower;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use super::*;

pub(super) use crate::jobs::constants::swordman::GRAB_BLAST_BLOOD as ID;

/// 79FC50 仅在血之狂暴附加对象有效时增加技能 76 的等级列九。
fn power(v: &mut Values<'_>, active: bool, column: i32, bleeding: bool) -> i32 {
    let rate = if active && v.rank(skill_id::FRENZY) > 0 {
        100 + v.level(skill_id::FRENZY, 9)
    } else {
        100
    };
    let mut value = v.damage(ID, column);
    if bleeding {
        value += v.damage(ID, 4);
    }
    value * rate / 100
}

impl SwordmanGrab {
    /// 78AC66、78AE85 的两个攻击分别在同一手部位置和 Y 加一的邻层执行。
    fn hand(&self, r: &CharacterRuntime) -> [i32; 3] {
        let [x, y, z] = r.position();
        [
            x + if GetDirection(&r.resources) == Direction::Right {
                43
            } else {
                -43
            },
            y,
            z + 90,
        ]
    }
    /// 6417CC 按网络域和实例号的顺序各写两字节，和状态内的组合整数顺序不同。
    fn target_bytes(&self) -> Result<[u8; 4]> {
        let key = self.selected.context("missing blood target")?;
        let [a, b] = ((key >> 16) as u16).to_le_bytes();
        let [c, d] = (key as u16).to_le_bytes();
        Ok([a, b, c, d])
    }
}

impl Techniques {
    /// 7961E5 从 Grab 第三帧试探，命中确认后切至第十六帧和第十三号攻击。
    pub(in crate::jobs::swordman::techniques) fn enter_blood(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        request: &StateRequest,
    ) -> Result<()> {
        ensure!(
            self.loaded.contains(&ID) && self.grab.accepts(r, request),
            "invalid blood grab"
        );
        let caught = request.arguments[0] == CAUGHT;
        if caught {
            self.grab.previous = Some([r.attack_enabled, r.hit_enabled]);
            r.attack_enabled = false;
            r.hit_enabled = false;
        } else {
            self.grab.reset();
            self.grab.blood = true;
        }
        basic::begin_motion(r, 10, self.attacks[&if caught { 13 } else { 12 }])?;
        r.action.current_attack_skill = ID;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        r.movement
            .SetStaticSpeedInfo([RateSource::Movement as i32, RateSource::JumpAttack as i32], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        basic::directions(r, [Direction::Stopped; 2])?;
        basic::finish_motion(
            r,
            ActionEntryRequest::from(request),
        )?;
        r.resources
            .motions
            .seek_frame(if caught { 16 } else { 3 }, r.resources.now_ms)?;
        if caught {
            let mut v = Values {
                skills: &r.skills,
                modifier,
            };
            self.grab.rest = v.fixed(ID, 0);
            SetCurrentAttackPower(
                &mut r.resources.motions.attack,
                power(&mut v, r.common_skills.active(skill_id::FRENZY), 0, false) as f32,
            );
            self.attach(&r.resources, fx, "grabblastblood", 1, [43, -90])?;
            r.resources.play("BLOODR_GET");
        }
        Ok(())
    }

    /// 78AC16、78AD06 两个时刻只触发一次。目标控制端处理直击，角色保留限时力量。
    pub(crate) fn advance_blood(
        &mut self,
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        if GetState(&r.action).job::<State>() != Some(State::BloodLust)
            || self.grab.previous.is_none()
            || self.grab.release.is_some()
            || crate::global::state::GetPauseType(&r.movement) == PauseKind::Full
        {
            return Ok(());
        }
        let now = r.resources.now_ms;
        let elapsed = r.resources.GetStateTimer();
        let [x, y, z] = self.grab.hand(r);
        if !self.grab.struck {
            if elapsed >= 100 {
                self.grab.pending = Some([x, z]);
                self.grab.struck = true;
                r.resources.play("BLOOD_SUCK");
            }
            return Ok(());
        }
        if elapsed < 750 {
            return Ok(());
        }
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        let bleeding = self.grab.bleeding;
        if IsMyControlObject(r) {
            let index = if bleeding { 20049 } else { 20017 };
            let parameter = power(&mut v, r.common_skills.active(skill_id::FRENZY), 1, bleeding);
            let position = [x, y + 1, z];
            let right = GetDirection(&r.resources) == Direction::Right;
            let data = self.grab.target_bytes()?;
            let id = world.create_at_level(
                self.objects[&index].clone(),
                position.map(|n| n as f32),
                right,
                now,
                parameter,
            )?;
            let obj = world
                .instances
                .iter_mut()
                .find(|o| o.id == id)
                .context("missing blood blast")?;
            obj.install_blast_target(data);
            if let Some(owner) = r.network_identity {
                obj.stationary_creation = Some(Box::new(
                    crate::passive_object::StationaryCreation::Target(StationaryObjectPacket {
                        owner: Some(owner),
                        identity: obj.local_identity(),
                        index,
                        parameter,
                        direction: if right {
                            ObjectDirection::Right
                        } else {
                            ObjectDirection::Left
                        },
                        position: position.map(|n| n as i16),
                        data,
                    }),
                ));
            }
        }
        // 78AF39 以第九类挂接，允许驱散。
        r.common_skills.personal_changes(
            9,
            ID,
            now,
            v.level(ID, if bleeding { 5 } else { 2 }),
            vec![crate::global::status::CreateChangeStatus(stat::STRENGTH, false, v.level(ID, 3) as f32)],
            true,
        );
        self.grab.release = Some(now);
        r.resources.play("BLOODR_FIRE");
        Ok(())
    }

    /// 6417A0 远端只接受本次抓取的身份和唯一一次喷发，出血结果由施放端的对象类型携带。
    pub(in crate::jobs::swordman::techniques) fn receive_blood(
        &mut self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        body: &[u8],
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        let p = StationaryObjectPacket::<4>::decode_body(body)?;
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        let bleeding = p.index == 20049;
        let [x, y, z] = self.grab.hand(r);
        if IsMyControlObject(r)
            || self.grab.received
            || GetState(&r.action).job::<State>() != Some(State::BloodLust)
            || self.grab.previous.is_none()
            || v.rank(ID) <= 0
            || p.owner != r.network_identity
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || world
                .instances
                .iter()
                .any(|o| o.local_identity() == p.identity)
            || !p.direction.horizontal()
            || p.direction.initial_right() != (GetDirection(&r.resources) == Direction::Right)
            || p.position.map(i32::from) != [x, y + 1, z]
            || self.grab.target_bytes().ok() != Some(p.data)
            || p.parameter != power(&mut v, r.common_skills.active(skill_id::FRENZY), 1, bleeding)
        {
            return Ok(false);
        }
        let id = world.create_stationary(
            self.objects[&p.index].clone(),
            p.position.map(i32::from),
            p.direction.initial_right(),
            p.parameter,
            now,
            (p.identity[0], Some(p.identity[1])),
        )?;
        world
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing blood replica")?
            .install_blast_target(p.data);
        self.grab.received = true;
        self.grab.bleeding = bleeding;
        Ok(true)
    }
}
