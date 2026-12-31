//! 77CF60、5C6660、781F20、79B184、78BE6B。魔狱血刹从施法到血气之刃。
use dnf_pvf::equipment::change_status as stat;
use crate::jobs::constants::swordman as skill_id;
use crate::character::movement_control::RateSource;
use crate::global::animation::{GetAnimationFrameIndex, IsEnd, ProcAnimation, Rewind};
use crate::global::attack::SetCurrentAttackPower;
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::combat::target_kind::TargetKind;
use super::*;
use crate::jobs::common::{CommonSkills, SkillMeter};
use dnf_protocol::peer::SkillEffectPacket;

#[derive(Default)]
pub(crate) struct Hellbenter {
    pub(super) offset: i32,
    pub(super) emitted: bool,
    pub(super) marked: BTreeMap<[u16; 2], i32>,
    scan: Option<i32>,
    drawn: Option<(i32, i32)>,
    pub(super) finish: Option<(i32, [u8; 12])>,
}

/// 43F720 经 BC7400 做端点钳制，最后由 C5C294 截断。
fn interpolate(a: i32, b: i32, m: &SkillMeter) -> i32 {
    GetUniformVelocity(a as f32, b as f32, m.amount, m.limit)
}

/// 781F80 按整数蓄血量重算两项速度，不在上一次速度上累加。
pub(super) fn speeds(m: &mut SkillMeter, v: &mut Values<'_>) {
    m.changes.clear();
    for (kind, col) in [(stat::ATTACK_SPEED, 6), (stat::MOVE_SPEED, 8)] {
        m.changes.push(crate::global::status::CreateChangeStatus(
            kind,
            false,
            interpolate(v.damage(skill_id::HELLBENTER, col), v.damage(skill_id::HELLBENTER, col + 1), m) as f32,
        ));
    }
}

impl Hellbenter {
    /// 79F6BF 仅在第二段施法建立蓄血对象。
    pub(super) fn start(
        &mut self,
        c: &mut CommonSkills,
        now: i32,
        v: &mut Values<'_>,
    ) -> Result<()> {
        let mut m = SkillMeter {
            skill: skill_id::HELLBENTER,
            start: now,
            duration: v.fixed(skill_id::HELLBENTER, 2),
            limit: v.fixed(skill_id::HELLBENTER, 3),
            amount: 0,
            fraction: 0.,
            changes: Vec::new(),
        };
        ensure!(
            m.duration > 0 && m.limit > 0,
            "invalid hellbenter parameters"
        );
        speeds(&mut m, v);
        c.meter = Some(m);
        self.finish = None;
        self.marked.clear();
        self.drawn = None;
        self.scan = None;
        Ok(())
    }

    /// 5C6660 伤害命中后按怪物类别累积。422DC0 查询首领，4A9920 查询精英。
    pub(crate) fn hit(
        &mut self,
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
        kind: TargetKind,
        pos: [i32; 3],
        balls: &mut blood_ball::BloodBalls,
    ) {
        if !IsMyControlObject(r) || r.hp.dead || self.finish.is_some() {
            return;
        }
        let Some(m) = r
            .common_skills
            .meter
            .as_mut()
            .filter(|m| m.skill == skill_id::HELLBENTER && m.amount < m.limit)
        else {
            return;
        };
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        if v.rank(skill_id::HELLBENTER) <= 0 {
            return;
        }
        let col = match kind {
            TargetKind::Normal => 4,
            TargetKind::Champion => 5,
            TargetKind::Special => 6,
            TargetKind::Boss => 7,
            TargetKind::Hell => 8,
            TargetKind::HumanArmor => 9,
        };
        m.fraction += v.fixed(skill_id::HELLBENTER, col) as f32 * 0.01;
        let whole = m.fraction as i32;
        m.fraction -= whole as f32;
        if whole < 1 {
            return;
        }
        let mut data = [0; 6];
        for (dst, value) in data.chunks_exact_mut(2).zip(pos) {
            dst.copy_from_slice(&(value as i16).to_le_bytes());
        }
        for _ in 0..whole.min(m.limit - m.amount - balls.pending()) {
            if let Some(identity) = r.network_identity {
                balls.coordinates.push(SkillEffectPacket {
                    identity,
                    skill: skill_id::HELLBENTER as u8,
                    data,
                });
            }
            balls.charge(r.resources.now_ms, pos);
        }
    }

    /// 786C26 每条消息只增加一点，拒绝跨角色、超限和已终结的消息。
    pub(crate) fn receive(
        &self,
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
        p: SkillEffectPacket<6>,
        balls: &mut blood_ball::BloodBalls,
    ) -> bool {
        if IsMyControlObject(r)
            || r.hp.dead
            || r.network_identity != Some(p.identity)
            || p.skill != skill_id::HELLBENTER as u8
            || self.finish.is_some()
        {
            return false;
        }
        let Some(m) = r
            .common_skills
            .meter
            .as_mut()
            .filter(|m| m.skill == skill_id::HELLBENTER && m.amount < m.limit)
        else {
            return false;
        };
        let v = Values {
            skills: &r.skills,
            modifier,
        };
        if v.rank(skill_id::HELLBENTER) <= 0 || m.amount + balls.pending() >= m.limit {
            return false;
        }
        balls.charge(r.resources.now_ms, blood_ball::position(&p.data));
        true
    }
}

impl Techniques {
    /// 79B184 在状态 46 进入时锁定蓄血量。三组攻击分别读取等级列零到五。
    pub(super) fn enter_hell(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        request: &StateRequest,
    ) -> Result<()> {
        ensure!(
            self.loaded.contains(&skill_id::HELLBENTER) && request.arguments.is_empty() && !r.hp.dead,
            "invalid hellbenter finish"
        );
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        let m = r
            .common_skills
            .meter
            .as_ref()
            .filter(|m| m.skill == skill_id::HELLBENTER && v.rank(skill_id::HELLBENTER) > 0)
            .context("missing hellbenter")?;
        let mut power = |col| interpolate(v.damage(skill_id::HELLBENTER, col), v.damage(skill_id::HELLBENTER, col + 1), m);
        let (blade, repeat, last) = (power(0), power(2), power(4));
        let size = interpolate(v.fixed(skill_id::HELLBENTER, 13), v.fixed(skill_id::HELLBENTER, 14), m);
        let mut data = [0; 12];
        data[..4].copy_from_slice(&last.to_le_bytes());
        data[4..8].copy_from_slice(&v.fixed(skill_id::HELLBENTER, 15).to_le_bytes());
        data[8] = v.fixed(skill_id::HELLBENTER, 16).try_into()?;
        data[9] = size.try_into()?;
        data[10..].copy_from_slice(&u16::try_from(v.fixed(skill_id::HELLBENTER, 17) / 2 * size / 100)?.to_le_bytes());
        basic::begin_motion(r, 74, self.attacks[&61])?;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        r.movement
            .SetStaticSpeedInfo([RateSource::JumpAttack as i32; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        basic::directions(r, [Direction::Stopped; 2])?;
        r.action.current_attack_skill = skill_id::HELLBENTER;
        SetCurrentAttackPower(&mut r.resources.motions.attack, blade as f32);
        basic::finish_motion(
            r,
            ActionEntryRequest {
                state: request.state,
                arguments: vec![],
                reset_state_timer: true,
                reset_body_motion: true,
            },
        )?;
        for i in 1..=3 {
            self.attach(
                &r.resources,
                fx,
                &format!("hellbenter/finish{i}"),
                i,
                [0; 2],
            )?;
        }
        self.hell.finish = Some((repeat, data));
        self.hell.emitted = false;
        Ok(())
    }

    /// 78BEC1 由 SD 决定角色面向上的偏移。
    fn column_position(&self, r: &CharacterRuntime) -> [i32; 3] {
        let mut p = r.position();
        p[0] += if GetDirection(&r.resources) == Direction::Right {
            self.hell.offset
        } else {
            -self.hell.offset
        };
        p
    }

    /// 78C048 只在控制端分配身份，接收端使用线上编号。
    pub(super) fn create_column(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        identity: Option<[u16; 2]>,
        now: i32,
    ) -> Result<()> {
        let pos = self.column_position(r);
        let (parameter, data) = self.hell.finish.context("missing hellbenter finish")?;
        let def = self.objects[&20052].clone();
        let id = if let Some([net, obj]) = identity {
            w.create_stationary(def, pos, true, parameter, now, (net, Some(obj)))?
        } else {
            w.create_at_level(def, pos.map(|v| v as f32), true, now, parameter)?
        };
        let o = w
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing column")?;
        o.install_column(data, now)?;
        if identity.is_none()
            && let Some(owner) = r.network_identity
        {
            let p = StationaryObjectPacket {
                owner: Some(owner),
                identity: o.local_identity(),
                index: 20052,
                parameter,
                position: pos.map(|v| v as i16),
                direction: ObjectDirection::Neutral,
                data,
            };
            o.stationary_creation = Some(Box::new(
                crate::passive_object::StationaryCreation::Hellbenter(p),
            ));
        }
        self.hell.emitted = true;
        Ok(())
    }

    /// 创建消息的伤害、次数、大小和时间均须匹配本次终结斩。
    pub(super) fn receive_column(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        body: &[u8],
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        let p = StationaryObjectPacket::<12>::decode_body(body)?;
        if IsMyControlObject(r)
            || self.hell.emitted
            || GetState(&r.action).job::<State>() != Some(State::HellbenterFinish)
            || p.owner != r.network_identity
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || p.direction != ObjectDirection::Neutral
            || p.position.map(i32::from) != self.column_position(r)
            || self.hell.finish != Some((p.parameter, p.data))
            || w.instances.iter().any(|o| o.local_identity() == p.identity)
        {
            return Ok(false);
        }
        self.create_column(r, w, Some(p.identity), now)?;
        Ok(true)
    }
}

/// 5C5CE0 按编号建立剑柄、五段刃身、吸收、完成和角色标记。
pub(super) fn layers() -> Vec<String> {
    let mut names = vec!["hellbenter/absorb".into(), "hellbenter/blade".into()];
    for (base, n) in [
        ("buffmark", 3),
        ("sword", 2),
        ("completesword", 3),
        ("completeflash", 2),
    ] {
        names.extend((1..=n).map(|i| format!("hellbenter/{base}{i}")));
    }
    names
}

impl Hellbenter {
    /// 5C5D06 每 250 毫秒检查出血标记。5C5FB0 单独设置各目标间隔，5C6D55 在发送时检查距离。
    pub(crate) fn observe(
        &mut self,
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
        now: i32,
        casters: &[([u16; 2], [i32; 3])],
        targets: impl Iterator<Item = ([u16; 2], [i32; 3])>,
        balls: &mut blood_ball::BloodBalls,
    ) {
        let Some(m) = r
            .common_skills
            .meter
            .as_ref()
            .filter(|m| m.skill == skill_id::HELLBENTER && m.amount < m.limit)
        else {
            return;
        };
        if r.hp.dead
            || !IsMyControlObject(r)
            || self.finish.is_some()
            || self.scan.is_some_and(|at| now.wrapping_sub(at) < 250)
        {
            return;
        }
        self.scan = Some(now);
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        if v.rank(skill_id::HELLBENTER) == 0 {
            return;
        }
        let interval = v.fixed(skill_id::HELLBENTER, 10);
        let radius = v.fixed(skill_id::HELLBENTER, 11);
        let maximum = v.fixed(skill_id::HELLBENTER, 12);
        let mut seen = BTreeSet::new();
        for (id, pos) in targets {
            seen.insert(id);
            let previous = self.marked.entry(id).or_insert(now);
            if now.wrapping_sub(*previous) < interval {
                continue;
            }
            *previous = previous.wrapping_add(interval);

            let distance = crate::global::motion::GetDistanceObject(r.position(), pos, false);
            if m.amount + balls.pending() >= m.limit || distance > radius {
                continue;
            }
            // 5C6CC0 按距离升序插入，相等时新项在前。只统计排在自己之前的角色，避免逐怪排序。
            let mut ahead = 0;
            let mut after_self = false;
            for &(identity, at) in casters {
                if Some(identity) == r.network_identity {
                    after_self = true;
                    continue;
                }
                let d = crate::global::motion::GetDistanceObject(at, pos, false);
                if d < distance || (d == distance && after_self) {
                    ahead += 1;
                }
            }
            if ahead >= maximum {
                continue;
            }
            let mut data = [0; 6];
            for (dst, x) in data.chunks_exact_mut(2).zip(pos) {
                dst.copy_from_slice(&(x as i16).to_le_bytes());
            }
            if let Some(identity) = r.network_identity {
                balls.coordinates.push(SkillEffectPacket {
                    identity,
                    skill: skill_id::HELLBENTER as u8,
                    data,
                });
            }
            balls.charge(now, pos);
        }
        self.marked.retain(|id, _| seen.contains(id));
    }
}

/// 4A2510 在两端点之间按半周期往复。
fn pulse(a: i32, b: i32, t: i32, half: i32) -> i32 {
    let n = t.rem_euclid(half * 2);
    GetUniformVelocity(
        a as f32,
        b as f32,
        if n < half { n } else { half * 2 - n },
        half)
}

impl Techniques {
    /// 5C73C0、5C6ED0 在角色身后绘制蓄血剑，状态 46 由终结动作自身接管。
    pub(crate) fn draw_hell(&mut self, r: &mut CharacterRuntime, fx: &mut PlayerEffects) -> Result<()> {
        let Some(m) = r.common_skills.meter.as_ref().filter(|m| m.skill == skill_id::HELLBENTER) else {
            return Ok(());
        };
        if self.hell.finish.is_some() || r.hp.dead {
            return Ok(());
        }
        let now = r.resources.now_ms;
        let age = now.wrapping_sub(m.start);
        let left = GetDirection(&r.resources) == Direction::Left;
        let [x, y, z] = r.position();
        let sword = [
            x + if left { 60 } else { -60 },
            y,
            z + crate::global::object::GetObjectHeight(r) - pulse(-5, 5, age, 700),
        ];
        // 5C7427、5C746B 给 AD9230 的镜像参数固定传 0。血剑和施法另传角色朝向。
        let mark = (
            [x, y, z + crate::global::object::GetObjectHeight(r)],
            false,
            false,
        );
        let sword = (sword, left, true);
        let casting = ([x, y, z + 70], left, false);
        let start = self.hell.drawn.is_none();
        let changed = self.hell.drawn.is_some_and(|(_, n)| n != m.amount);
        let full = m.amount >= m.limit;
        self.hell.drawn = Some((m.start, m.amount));
        let time = m.duration - age;
        let alpha = match time {
            ..2000 => pulse(150, 255, time, 100),
            2000..3000 => pulse(130, 255, time - 2000, 167),
            3000..4000 => pulse(110, 255, time - 3000, 250),
            4000..5600 => pulse(90, 255, time - 4000, 400),
            5600..7600 => pulse(60, 255, time - 5600, 500),
            _ => 255,
        } as u8;
        let mark_finished = IsEnd(&fx.animations[self.layers["hellbenter/buffmark1"]].animation);
        let mut draw = |name: &str,
                        (position, mirrored, behind_body): ([i32; 3], bool, bool),
                        restart: bool,
                        alpha: u8,
                        hide_finished: bool|
         -> Result<usize> {
            let e = &mut fx.animations[self.layers[name]];
            if restart {
                Rewind(&mut e.animation, now)?;
            }
            ProcAnimation(&mut e.animation, now)?;
            if !hide_finished || !IsEnd(&e.animation) {
                // 5C74C2..5C74E4、5C7106..5C7159 在绘制附层前调用 AD8290，声音归施法者。
                if let Some(tag) = e.animation.take_frame_sound() {
                    r.resources.play(tag);
                }
                fx.flying.push((
                    crate::jobs::player::StationaryEffect {
                        behind_body,
                        slot: None,
                        clip_ground: false,
                        variation: [0; 2],
                        path: e.path.clone(),
                        animation: e.animation.clone(),
                        mirrored,
                        position,
                    },
                    alpha,
                ));
            }
            Ok(GetAnimationFrameIndex(&e.animation).unwrap_or_default())
        };
        let cast = draw("hellbenter/cast1", casting, false, 255, true)?;
        draw("hellbenter/cast2", casting, false, 255, true)?;
        if cast > 3 {
            draw("hellbenter/buffmark1", mark, start, 255, true)?;
            if mark_finished && !start {
                for n in 2..=3 {
                    draw(&format!("hellbenter/buffmark{n}"), mark, start, 255, false)?;
                }
            }
        }
        if full {
            draw("hellbenter/completesword1", sword, changed, alpha, false)?;
            let frame = draw("hellbenter/completesword2", sword, changed, 255, false)?;
            if frame > 3 {
                draw("hellbenter/completesword3", sword, changed, 255, false)?;
            }
            for i in 1..=2 {
                draw(
                    &format!("hellbenter/completeflash{i}"),
                    sword,
                    changed,
                    255,
                    true,
                )?;
            }
        } else if cast > 3 {
            let frame = draw("hellbenter/sword1", sword, start, alpha, false)?;
            draw("hellbenter/sword2", sword, start, 255, false)?;
            if frame > 2 {
                let size = m.amount * 88 / m.limit;
                for i in (0..=4.min((size + 21) / 22)).rev() {
                    let mut at = sword.0;
                    at[2] -= (size - 22 * i).max(0);
                    draw("hellbenter/blade", (at, left, true), start, alpha, false)?;
                }
                if m.amount > 0 {
                    draw("hellbenter/absorb", sword, changed, 255, true)?;
                }
            }
        }
        Ok(())
    }
}

impl Hellbenter {
    /// 77EAF0 终结动作以及死亡期间不再计入吸收者。
    pub(in crate::jobs) fn absorbing_blood(r: &CharacterRuntime) -> bool {
        !r.hp.dead && r.common_skills.meter.as_ref().is_some_and(|m| m.skill == skill_id::HELLBENTER)
            && GetState(&r.action).job::<State>() != Some(State::HellbenterFinish)
    }
}

impl Techniques {
    /// 786C26、786CF6 两种技能使用同一组三个短坐标，仍由原物件核对时段与技能号。
    pub(in crate::jobs) fn receive_absorption(
        &mut self,r:&mut CharacterRuntime,modifier:&mut SkillModifierChain,p:SkillEffectPacket<6>,
    ) -> bool {
        if p.skill == skill_id::BLACHE as u8 { return self.balls.receive_soul(r,p); }
        self.hell.receive(r,modifier,p,&mut self.balls)
    }
}
