//! 786B41、786C26 以三项短坐标创建移动物件。血球抵达后才交付能力变化或恢复量。
use dnf_pvf::equipment::change_status as stat;
use crate::jobs::constants::swordman as skill_id;
use crate::global::animation::{CreateAnimation, IsEnd, ProcAnimation, SetfRotateAngle};
use crate::global::motion::{GetAccel, GetUniformVelocity};
use crate::global::object::IsMyControlObject;
use super::*;
use crate::{
    character::equipment_effects::Restore,
    jobs::player::StationaryEffect,
    numeric::truncate_i32,
    random::next_time_random,
};
use dnf_protocol::peer::SkillEffectPacket;

#[derive(Default)]
pub(crate) struct BloodBalls {
    remaining_souls: i32,
    pub(crate) coordinates: Vec<SkillEffectPacket<6>>,
    last_scan: Option<i32>,
    bleeding: BTreeSet<[u16; 2]>,
    moving: Vec<Ball>,
    pub(crate) messages: Vec<SkillEffectPacket<10>>,
}

struct Ball {
    start: i32,
    origin: [i32; 3],
    pivot: Option<[i32; 2]>,
    reward: Reward,
    tail: Option<crate::character::action_effects::CNDrawTail>,
    launched: bool,
    effects: Vec<StationaryEffect>,
}

#[derive(PartialEq)]
enum Reward {
    Heal(i32),
    Charge,
    Soul,
}

/// 4FF050、4FF080、4FF0B0 传输有符号的短坐标。
pub(super) fn position(data: &[u8]) -> [i32; 3] {
    std::array::from_fn(|i| i16::from_le_bytes([data[i * 2], data[i * 2 + 1]]) as i32)
}

impl BloodBalls {
    /// 79C164 按本次沼泽的静态列 3 重置余量。跨房间随世界坐标物件一起清除。
    pub(crate) fn begin_souls(&mut self, count: i32) {
        self.remaining_souls = count.max(0);
    }
    /// 639FF0、63A0C0 由物件控制端写入目标死亡一刻的三个短坐标。
    pub(in crate::jobs) fn object_defeated_target(
        &mut self, r: &CharacterRuntime, index: u32, [x, y, z]: [i32; 3], height: i32,
    ) {
        if index != u32::from(BLACHE_BODY) {
            return;
        }
        if !IsMyControlObject(r) || r.hp.dead || self.remaining_souls <= 0 {
            return;
        }
        let mut data = [0; 6];
        for (dst, n) in data.chunks_exact_mut(2).zip([x, y + 1, z + height / 2]) {
            dst.copy_from_slice(&(n as i16).to_le_bytes());
        }
        if let Some(identity) = r.network_identity {
            self.coordinates.push(SkillEffectPacket {
                identity,
                skill: skill_id::BLACHE as u8,
                data,
            });
        }
        self.soul(r.resources.now_ms, position(&data));
    }

    /// 786CF6..786DBD 的余量在创建时扣减，不等待回收。消息不得替别的施法者发球。
    pub(crate) fn receive_soul(&mut self, r: &CharacterRuntime, p: SkillEffectPacket<6>) -> bool {
        if IsMyControlObject(r)
            || r.hp.dead
            || self.remaining_souls <= 0
            || p.skill != skill_id::BLACHE as u8
            || r.network_identity != Some(p.identity)
        {
            return false;
        }
        self.soul(r.resources.now_ms, position(&p.data));
        true
    }

    /// 63C4E0 头部动画在死亡位置开始，轨迹和图像保留自己的时钟。
    fn soul(&mut self, start: i32, origin: [i32; 3]) {
        self.remaining_souls -= 1;
        self.moving.push(Ball {
            start,
            origin,
            reward: Reward::Soul,
            tail: None,
            launched: false,
            pivot: None,
            effects: vec![],
        });
    }

    /// 5C39A1 的定时器只控制扫描频率，已死亡对象在本次命中当场移除。
    pub(crate) fn observe(
        &mut self,
        r: &CharacterRuntime,
        now: i32,
        list: impl Iterator<Item = [u16; 2]>,
    ) {
        if !IsMyControlObject(r) || !r.common_skills.active(skill_id::FRENZY) || r.hp.dead {
            self.last_scan = None;
            self.bleeding.clear();
            return;
        }
        if self.last_scan.is_none_or(|at| now.wrapping_sub(at) >= 100) {
            self.last_scan = Some(now);
            self.bleeding.clear();
            self.bleeding.extend(list);
        }
    }

    /// 5C3D9D 对怪物生命上限施加比例，79F555 的第十五列按房间倍率限制最大回复量。
    pub(crate) fn kill(
        &mut self,
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
        id: [u16; 2],
        pos: [i32; 3],
        max_hp: i32,
    ) {
        if !IsMyControlObject(r) || !r.common_skills.active(skill_id::FRENZY) || !self.bleeding.remove(&id) {
            return;
        }
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        if v.rank(skill_id::FRENZY) <= 0 {
            return;
        }
        let cap = truncate_i32(f64::from(v.level(skill_id::FRENZY, 15)) * r.regeneration_scene.hp_scale);
        let value =
            truncate_i32(f64::from(max_hp as f32) * f64::from(v.level(skill_id::FRENZY, 2) as f32 * 0.0001))
                .min(cap);
        if value <= 0 {
            return;
        }
        let mut data = [0; 10];
        for (dst, x) in data[..6].chunks_exact_mut(2).zip(pos) {
            dst.copy_from_slice(&(x as i16).to_le_bytes());
        }
        data[6..].copy_from_slice(&value.to_le_bytes());
        if let Some(identity) = r.network_identity {
            self.messages.push(SkillEffectPacket {
                identity,
                skill: skill_id::FRENZY as u8,
                data,
            });
        }
        self.moving.push(Ball {
            start: r.resources.now_ms,
            origin: pos,
            reward: Reward::Heal(value),
            tail: None,
            launched: false,
            pivot: None,
            effects: vec![],
        });
    }

    /// 786B41 非控制端不能借技能消息写入本地 HP。
    pub(crate) fn receive_heal(&mut self, r: &CharacterRuntime, p: SkillEffectPacket<10>) -> bool {
        if IsMyControlObject(r)
            || r.hp.dead
            || p.skill != skill_id::FRENZY as u8
            || r.network_identity != Some(p.identity)
            || !r.common_skills.active(skill_id::FRENZY)
        {
            return false;
        }
        let hp = i32::from_le_bytes(p.data[6..].try_into().unwrap());
        if hp <= 0 {
            return false;
        }
        self.moving.push(Ball {
            start: r.resources.now_ms,
            origin: position(&p.data),
            reward: Reward::Heal(hp),
            tail: None,
            launched: false,
            pivot: None,
            effects: vec![],
        });
        true
    }

    /// 蓄血上限还要扣除本次已发送但未抵达的物件。
    pub(super) fn pending(&self) -> i32 {
        self.moving
            .iter()
            .filter(|b| b.reward == Reward::Charge)
            .count() as i32
    }

    /// 7A1BD0 建立独立飞行时钟。
    pub(super) fn charge(&mut self, start: i32, origin: [i32; 3]) {
        self.moving.push(Ball {
            start,
            origin,
            reward: Reward::Charge,
            tail: None,
            launched: false,
            pivot: None,
            effects: vec![],
        });
    }
}

/// 43F720 的整数坐标插值。
fn linear(a: i32, b: i32, t: i32, d: i32) -> i32 {
    GetUniformVelocity(a as f32, b as f32, t, d)
}
/// 4D9B30 的加速或减速曲线。
fn curve(a: i32, b: i32, t: i32, d: i32, slow: bool) -> i32 {
    GetAccel(a as f32, b as f32, t, d, slow)
}

impl Techniques {
    /// 7A1770 的三段恢复球与 7A2010 的蓄血球共用世界坐标绘制器。死亡时取消尚未到达的交付。
    pub(crate) fn advance_balls(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        quality: usize,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        let mut dest = r.position();
        dest[2] += r.height / 2;
        fx.flying.clear();
        fx.flying_objects.clear();
        if r.hp.dead {
            self.balls.moving.clear();
            self.balls.remaining_souls = 0;
            return Ok(());
        }
        let mut i = 0;
        while i < self.balls.moving.len() {
            let b = &mut self.balls.moving[i];
            let mut t = now.wrapping_sub(b.start).max(0);
            if b.reward == Reward::Charge
                && (r.common_skills.meter.is_none() || self.hell.finish.is_some())
            {
                self.balls.moving.remove(i);
                continue;
            }
            if b.pivot.is_none() {
                let names: &[&str] = if matches!(b.reward, Reward::Heal(_)) {
                    r.resources.play("FLENSE_SUCK");
                    b.pivot = Some([0; 2]);
                    &["frenzy/createball", "frenzy/ball", "frenzy/balllayer"]
                } else {
                    let mut sample = || {
                        next_time_random(
                            None,
                            &mut r.damage.random.borrow_mut(),
                            &mut r.damage.clock,
                        )
                    };
                    let dx = linear(150, 250, (sample() % 100) as i32, 99);
                    let dy = linear(40, 80, (sample() % 100) as i32, 99);
                    b.pivot = Some([
                        b.origin[0] + if b.origin[0] <= dest[0] { -dx } else { dx },
                        if sample() % 2 == 0 {
                            b.origin[1].min(dest[1]) - dy
                        } else {
                            b.origin[1].max(dest[1]) + dy
                        },
                    ]);
                    if b.reward == Reward::Soul {
                        let count = [3, 8, 15][quality.min(2)];
                        let layers = (0..count)
                            .map(|i| {
                                let slot = linear(1, 5, i, count).min(4);
                                let alpha = linear(255, 50, i, count - 1) as u8;
                                (self.layers[&format!("blache/balltail{slot}")], alpha)
                            })
                            .collect();
                        b.tail = Some(crate::character::action_effects::CNDrawTail::new(
                            layers, 10, false,
                        ));
                        &["blache/ballhead"]
                    } else {
                        r.resources.play("FLENSE_GET");
                        &["hellbenter/ballhead"]
                    }
                };
                for &name in names {
                    let e = &fx.animations[self.layers[name]];
                    b.effects.push(StationaryEffect {
                        behind_body: false,
                        slot: None,
                        clip_ground: false,
                        variation: [0; 2],
                        path: e.path.clone(),
                        animation: CreateAnimation(e.animation.clip.clone(), b.start)?,
                        mirrored: false,
                        position: b.origin,
                    });
                }
            }
            let [x, y, z] = b.origin;
            if b.reward == Reward::Soul {
                // 63A1ED 以首段动画结束标志为准，跨帧时扣掉 AD8720 的原长。
                let head = &mut b.effects[0].animation;
                ProcAnimation(head, now)?;
                t = if IsEnd(head) {
                    if !b.launched {
                        b.launched = true;
                        r.resources.play("FLENSE_GET");
                    }
                    t.saturating_sub(head.clip.duration_ms()).max(0)
                } else {
                    0
                };
            }
            let (pos, alpha) = if let Reward::Heal(hp) = b.reward {
                if t >= 1030 {
                    if IsMyControlObject(r) {
                        r.damage
                            .delayed
                            .push(Restore::new(true, false, hp, 0, 500, now));
                    }
                    r.resources.play("FLENSE_FLASH");
                    self.balls.moving.remove(i);
                    continue;
                } else if t < 180 {
                    (b.origin, 0)
                } else if t < 630 {
                    (
                        [
                            x + linear(-11, -14, t - 180, 450),
                            y,
                            z + linear(62, 71, t - 180, 450),
                        ],
                        linear(100, 255, t - 180, 450) as u8,
                    )
                } else {
                    (
                        [
                            curve(x - 14, dest[0], t - 630, 400, false),
                            linear(y, dest[1], t - 630, 400),
                            linear(z + 71, dest[2], t - 630, 400),
                        ],
                        255,
                    )
                }
            } else {
                if t >= 600 {
                    if b.reward == Reward::Soul {
                        let mut v = Values {
                            skills: &r.skills,
                            modifier,
                        };
                        if v.rank(skill_id::BLACHE) > 0 {
                            let duration = v.fixed(skill_id::BLACHE, 1);
                            let change = crate::global::status::CreateChangeStatus(
                                stat::INTELLIGENCE,
                                false,
                                v.level(skill_id::BLACHE, 2) as f32,
                            );
                            // 783D08 和 578F40 的图像参数为零，回收仅叠加能力和独立期限。
                            r.common_skills
                                .append_projection(skill_id::BLACHE, now, duration, vec![change])
                                .register_skill(0);
                        }
                    } else if let Some(m) = r.common_skills.meter.as_mut() {
                        let mut v = Values {
                            skills: &r.skills,
                            modifier,
                        };
                        if v.rank(skill_id::HELLBENTER) > 0 {
                            m.amount = (m.amount + 1).min(m.limit);
                            hellbenter::speeds(m, &mut v);
                        }
                    }
                    self.balls.moving.remove(i);
                    continue;
                }
                let [px, py] = b.pivot.unwrap();
                (
                    [
                        if t < 150 {
                            curve(x, px, t, 150, true)
                        } else {
                            curve(px, dest[0], t - 150, 450, false)
                        },
                        if t < 400 {
                            curve(y, py, t, 400, true)
                        } else {
                            curve(py, dest[1], t - 400, 200, false)
                        },
                        linear(z, dest[2], t, 600),
                    ],
                    255,
                )
            };
            let first = fx.flying.len();
            for (n, e) in b.effects.iter_mut().enumerate() {
                ProcAnimation(&mut e.animation, now)?;
                let creation = n == 0 && matches!(b.reward, Reward::Heal(_));
                if creation && IsEnd(&e.animation) {
                    continue;
                }
                if !creation {
                    e.position = pos;
                }
                fx.flying.push((
                    StationaryEffect {
                        behind_body: false,
                        slot: None,
                        clip_ground: false,
                        variation: e.variation,
                        path: e.path.clone(),
                        animation: e.animation.clone(),
                        mirrored: false,
                        position: e.position,
                    },
                    if creation { 255 } else { alpha },
                ));
            }
            // 63A370 先提交头部，再由 CNDrawTail 以 +9 的反序、+8 的旋转绘制尾层。
            if b.launched
                && let Some(tail) = &mut b.tail
            {
                tail.advance(pos);
                for (slot, opacity, point, angle) in tail.rotated_samples() {
                    let e = &fx.animations[slot];
                    let mut animation = CreateAnimation(e.animation.clip.clone(), b.start)?;
                    ProcAnimation(&mut animation, now)?;
                    SetfRotateAngle(&mut animation, angle);
                    fx.flying.push((
                        StationaryEffect {
                            behind_body: false,
                            slot: None,
                            clip_ground: false,
                            variation: [0; 2],
                            path: e.path.clone(),
                            animation,
                            mirrored: false,
                            position: point,
                        },
                        opacity,
                    ));
                }
            }
            if b.reward == Reward::Soul {
                fx.flying_objects.push(first..fx.flying.len());
            }
            i += 1;
        }
        Ok(())
    }
}
