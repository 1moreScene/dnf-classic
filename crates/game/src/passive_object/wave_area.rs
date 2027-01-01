//! CNShockWaveArea 和 CNWaveSpinArea 的附加参数、状态与命中时钟。
use crate::global::animation::{
    CreateAnimation, GetAniFrameNumber, IsEnd, ProcAnimation, SetAnimationCurrentTimeByFrame,
};
use crate::global::attack::{SetCurrentAttackPower, SetCurrentAttackeDamageAct};
use crate::global::object::GetZPos;
use super::*;
use crate::{physics::RelativePosition, random::interpolate_range};
use factory::Class;

/// 4EA230 选敌和 64B98D 瞄准共用活动对象的主体高度。受击与抓取资格独立保存。
#[derive(Clone, Copy)]
pub struct HoldTarget {
    pub key: Key,
    pub height: i32,
    pub hittable: bool,
    pub grabbable: bool,
    /// 6DFC14 的 +30C(0) 忽略怪物 +1F58，不改变其他技能的标准资格。
    pub grabbable_without_flag: bool,
}
impl HoldTarget {
    /// 7A6FB0 → 4F91C0 以当前帧检查受击资格，+F0 始终读主体保存的高度。
    pub fn character(r: &crate::character::runtime::CharacterRuntime) -> Option<Self> {
        if !r.live_on_field() {
            return None;
        }
        let hittable = r.scene_allows_hit() && r.can_receive_checked_hit();
        let grabbable = r.scene_allows_hit() && crate::character::grab::Grab::eligible(r);
        Some(Self {
            key: Key::Character(r.network_identity?),
            height: crate::global::object::GetObjectHeight(r),
            hittable,
            grabbable,
            grabbable_without_flag: grabbable,
        })
    }
}

/// 6480E8、64D609 切换攻击时必须同时替换 ANI、ATK 和实例命中历史。
pub(super) struct Resources {
    clips: Vec<AttachedClip>,
    final_attack: AttackInfo,
    radius: [i32; 2],
    period: [i32; 2],
}

impl Resources {
    /// 按 OBJ 的附层顺序预载，64D652 的三个终结动作通过原格式串登记。
    pub(super) fn load(
        a: &Archive,
        owner: &str,
        d: &PassiveObjectDocument,
        spin: bool,
    ) -> Result<Box<Self>> {
        let mut clips = Vec::new();
        for (i, name) in d.motions.iter().enumerate() {
            clips.push(AttachedClip::load(a, owner, name, 0, (i % 4 + 1) as i32)?);
        }
        ensure!(
            clips.len() == if spin { 7 } else { 2 },
            "bad wave area action table"
        );
        let final_attack = ResourceCheck::default()
            .attack(
                a,
                &relative(owner, d.attacks.first().context("missing area ATK")?)?,
            )?
            .context("empty area ATK")?;
        let mut out = Self {
            clips,
            final_attack,
            radius: [0; 2],
            period: [0; 2],
        };
        if spin {
            let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/swordman.sd")?)?;
            out.radius = [sd.int("wsa min radius")?, sd.int("wsa max radius")?];
            out.period = [
                sd.int("wsa radius change min term")?,
                sd.int("wsa radius change max term")?,
            ];
            for n in 1..=3 {
                out.clips.push(AttachedClip::load(
                    a,
                    owner,
                    &format!("Animation/WaveSpinAreaBomb{n}.ani"),
                    0,
                    0,
                )?);
            }
        }
        Ok(Box::new(out))
    }
}

pub(super) enum Instance {
    Shock {
        target: Identity,
        offset: RelativePosition,
        bonus: i32,
        duration: i32,
        hits: i32,
        next: i32,
        explode: bool,
        tail: bool,
        end: bool,
    },
    Spin {
        final_damage: i32,
        angle: f32,
        speed: f32,
        period: i32,
        remaining: i32,
        last: i32,
        from: i32,
        to: i32,
        start: i32,
        until: i32,
        reset: i32,
        sound: i32,
        hit: bool,
        end: bool,
        facing: bool,
    },
}

impl EffectClip {
    /// 读取整段效果持续时间。
    pub(crate) fn duration(&self) -> i32 {
        self.clip.duration_ms()
    }
    /// 读取指定帧开始前经过的时间。
    pub(crate) fn frame_time(&self, n: usize) -> i32 {
        self.clip.frames.iter().take(n).map(|f| f.delay_ms).sum()
    }
}

/// 4EA520 只恢复报文指向的对象。按原名单取用，禁止按当前距离或场景次序重新选人。
pub(crate) struct AreaRecipients<'a> {
    pub(crate) team: Option<i32>,
    single: Option<&'a Candidate>,
    multiple: BTreeMap<Identity, Option<&'a Candidate>>,
}

impl<'a> AreaRecipients<'a> {
    /// 已离场的双标识找不到对象。是否跳过缺项由对应的技能决定。
    pub(crate) fn get(&self, id: Identity) -> Option<&'a Candidate> {
        self.single.filter(|c| c.network == Some(id)).or_else(|| self.multiple.get(&id).copied().flatten())
    }
}

impl ObjectWorld {
    /// 整表校验重复身份和物件，场景最多遍历一次。单目标无需分配索引，空名单不查场景。
    pub(crate) fn area_recipients(
        &self,
        packet: &dnf_protocol::peer::SkillTargetPacket,
    ) -> Option<AreaRecipients<'_>> {
        let mut result = AreaRecipients { team: None, single: None, multiple: BTreeMap::new() };
        let single = match packet.targets.as_slice() {
            [] => return Some(result),
            [target] => Some(*target),
            targets => {
                for &id in targets {
                    if result.multiple.insert(id, None).is_some() {
                        return None;
                    }
                }
                None
            }
        };
        for candidate in self.action_scene() {
            let Some(id) = candidate.network else { continue };
            if id == packet.identity {
                result.team = candidate.team;
            }
            let slot = if Some(id) == single {
                &mut result.single
            } else if let Some(slot) = result.multiple.get_mut(&id) {
                slot
            } else {
                continue;
            };
            if matches!(candidate.kind, Kind::Passive(_)) {
                return None;
            }
            *slot = Some(candidate);
        }
        Some(result)
    }

    /// 6E2976、7866C4、7609E1 先检查技能允许的阵营和类型，失效受体跳过。自身是否应列入由技能检查。
    pub(crate) fn live_area_targets(
        &self,
        packet: &dnf_protocol::peer::SkillTargetPacket,
        accept: impl Fn(&Candidate, Option<i32>) -> bool,
    ) -> Option<Vec<Identity>> {
        let recipients = self.area_recipients(packet)?;
        let mut live = Vec::with_capacity(packet.targets.len());
        for &id in &packet.targets {
            if id != packet.identity {
                let Some(c) = recipients.get(id) else { continue };
                if !accept(c, recipients.team) {
                    return None;
                }
                if !c.alive {
                    continue;
                }
            }
            live.push(id);
        }
        Some(live)
    }

    /// 4086E0 返回本帧的主体高度。即使受击框暂时消失，仍能取得瞄准点。
    pub(crate) fn target_body_height(&self, key: Key) -> Option<i32> {
        self.hold_targets
            .iter()
            .find(|b| b.key == key)
            .map(|b| b.height)
    }
    /// 4EA230 和 7838A1 共用 4FB700、4A6CE0。选敌另查 +308，抓取时追加 +30C。
    pub(crate) fn wave_targets(
        &self,
        owner: Identity,
        center: [i32; 3],
        radius: i32,
        height: i32,
        grab: bool,
    ) -> Vec<(Candidate, i32)> {
        self.collect_area(owner, center, radius, false, |c, _| {
            if c.position[2] > height {
                return None;
            }
            let body = self
                .hold_targets
                .iter()
                .find(|b| b.key == c.key && b.hittable && (!grab || b.grabbable))?;
            Some((*c, body.height))
        })
    }
    /// 4EA230 共用活动对象、阵营、平面距离和双标识。高度及抓取门由调用方按本次参数决定。
    pub(crate) fn collect_area<T>(
        &self,
        owner: Identity,
        center: [i32; 3],
        radius: i32,
        include_allies: bool,
        mut take: impl FnMut(&Candidate, bool) -> Option<T>,
    ) -> Vec<T> {
        let Some(&me) = self.scene.iter().find(|c| c.network == Some(owner)) else {
            return vec![];
        };
        let subject = crate::action::Subject {
            frame: 0,
            me,
            objects: &self.scene,
            master: None,
            hit: None,
            attacker: None,
            removed: None,
        };
        subject
            .active_targets(include_allies)
            .filter_map(|c| {
                if c.network.is_none()
                    || crate::global::motion::GetDistanceObject(center, c.position, false)
                        > radius
                {
                    return None;
                }
                take(
                    c,
                    c.key == me.key || c.team.is_some_and(|t| Some(t) == me.team),
                )
            })
            .collect()
    }
}

impl PassiveObject {
    /// 64D55E 只在换动作时摘掉焰珠附层。没有全局循环的附层停在末帧。
    fn spin_layers(clips: &[AttachedClip], now: i32) -> Result<Vec<AttachedAnimation>> {
        clips
            .iter()
            .map(|clip| {
                let mut layer = clip.start(now, 0.)?;
                if !layer.clock.clip.looping {
                    layer.clock.phase_end = GetAniFrameNumber(&layer.clock).checked_sub(1);
                }
                Ok(layer)
            })
            .collect()
    }
    /// 648350 目标、两项百分比、次数、寿命、缩放和末击标志。首击在首次检查时发生。
    pub(crate) fn install_shock_area(&mut self, data: [u8; 13], origin: [i32; 3]) -> Result<()> {
        let target = [
            u16::from_le_bytes([data[0], data[1]]),
            u16::from_le_bytes([data[2], data[3]]),
        ];
        let attacks = i32::from(data[6]);
        let duration = i32::from(u16::from_le_bytes([data[9], data[10]]));
        ensure!(
            attacks > 0 && duration >= attacks,
            "invalid shock area time"
        );
        self.attack
            .as_mut()
            .context("missing shock area ATK")?
            .damage_bonus = i32::from(i16::from_le_bytes([data[4], data[5]]));
        let bonus = i32::from(i16::from_le_bytes([data[7], data[8]]));
        self.scale_motion(f32::from(data[11]) * 0.01)?;
        // 13 可能和 15 同一轮抵达。副本通过当前轮的命中历史去重，不要求发送端和接收端同帧。
        self.attack_enabled = self.remote;
        self.wave_area = Some(Box::new(Instance::Shock {
            target,
            offset: crate::global::motion::moveWithParent(self.position(), origin),
            bonus,
            duration,
            hits: attacks,
            next: 0,
            explode: data[12] != 0,
            tail: false,
            end: false,
        }));
        self.class_sound("BUDD_LIGHTBALL");
        Ok(())
    }

    /// 64D310 以角度而非毫秒为单位设置重置周期和音效周期。初始方向相对施法者。
    pub(crate) fn install_spin_area(&mut self, data: [u8; 14], facing: bool) -> Result<()> {
        let Class::WaveSpinArea(src) = &self.definition.class else {
            anyhow::bail!("bad spin object")
        };
        self.attack
            .as_mut()
            .context("missing wave spin ATK")?
            .damage = self.level as f32;
        self.random.seed = u32::from_le_bytes(data[4..8].try_into()?);
        let angle = i32::from(u16::from_le_bytes([data[8], data[9]]));
        let period = i32::from(u16::from_le_bytes([data[10], data[11]]));
        let remaining = i32::from(u16::from_le_bytes([data[12], data[13]]));
        ensure!(
            angle < 360 && period > 0 && remaining > 0,
            "invalid spin time"
        );
        let now = self.motion.spawn.at;
        self.attached = Self::spin_layers(&src.clips[..3], now)?;
        self.wave_area = Some(Box::new(Instance::Spin {
            final_damage: i32::from_le_bytes(data[..4].try_into()?),
            angle: angle as f32,
            speed: 1.,
            period,
            remaining,
            last: 0,
            from: 0,
            to: 0,
            start: 0,
            until: 0,
            reset: angle + 360,
            sound: 80,
            hit: false,
            end: false,
            facing,
        }));
        Ok(())
    }

    /// 7869D6 每颗焰珠按当前速度与新值的平均值更新，不改变已经转过的角度。
    pub(crate) fn spin_speed(&mut self, rate: f32) {
        if let Some(Instance::Spin {
            speed, end: false, ..
        }) = self.wave_area.as_deref_mut()
        {
            *speed = (*speed + rate) * 0.5;
        }
    }

    /// 64D4A0 仅第 3 附层在旋转后半段淡入。
    pub fn spin_alpha(&self, order: i32, now: i32) -> Option<u8> {
        if order != 3 {
            return None;
        }
        let Some(Instance::Spin {
            remaining,
            end: false,
            ..
        }) = self.wave_area.as_deref()
        else {
            return None;
        };
        let half = *remaining / 2;
        Some(interpolate_range(
            0.,
            255.,
            now.wrapping_sub(self.motion.spawn.at) - half,
            half,
        ) as u8)
    }

    /// 64D120 焰珠击中时替换主体与全部附层，已爆炸的对象不再换回旋转动作。
    pub(super) fn wave_spin_hit(&mut self) -> Result<()> {
        let Some(Instance::Spin {
            hit, end: false, ..
        }) = self.wave_area.as_deref_mut()
        else {
            return Ok(());
        };
        let Class::WaveSpinArea(src) = &self.definition.class else {
            return Ok(());
        };
        *hit = true;
        let now = self.last;
        let main = src.clips[3].start(now, 0.)?;
        self.motion_path = Some(main.path);
        self.animation = Some(main.clock);
        self.attached = Self::spin_layers(&src.clips[4..7], now)?;
        Ok(())
    }

    /// 78892E 创建的焰珠在收招第六帧同时爆炸，按对象编号轮换图像。施放中断则直接注销。
    pub(crate) fn finish_spin(&mut self, now: i32, bomb: bool) -> Result<()> {
        let Some(Instance::Spin {
            end, final_damage, ..
        }) = self.wave_area.as_deref_mut()
        else {
            return Ok(());
        };
        if *end || self.dead {
            return Ok(());
        }
        if !bomb {
            return self.destroy();
        }
        *end = true;
        let Class::WaveSpinArea(src) = &self.definition.class else {
            anyhow::bail!("missing spin resources")
        };
        let damage = *final_damage;
        let main = src.clips[7 + usize::from(self.local_identity()[1]) % 3].start(now, 0.)?;
        self.attached.clear();
        self.motion_path = Some(main.path);
        self.animation = Some(main.clock);
        self.attack = Some(src.final_attack.clone());
        self.attack.as_mut().unwrap().damage = damage as f32;
        self.history.reset_for_attack();
        self.attack_enabled = true;
        self.class_sound("BOODONG_EXPLOSION");
        Ok(())
    }

    /// 647EF9 定点攻击只接触指定目标，648188 终结后该目标不能再吃第二次扩散伤害。
    pub fn shock_contact(
        &self,
        id: Identity,
        at: [i32; 3],
        height: i32,
    ) -> Option<crate::collision::CollisionBox> {
        if self.gravity_direct() {
            return (self.attack_enabled && self.device_contact(at)).then(||self.gravity_point(at[0]));
        }
        if self.attack_enabled && self.extruder_direct(id) {
            let z = GetZPos(self).clamp(at[2], at[2] + height.max(0));
            return Some(crate::collision::CollisionBox::from_bounds([
                at[0], at[1], z, 0, 0, 0,
            ]));
        }
        if self.attack_enabled && self.typhoon_direct(id) {
            return Some(crate::global::attack::GetBoundRect(at[0],at[1],at[2]+height/2));
        }
        let Some(Instance::Shock { target, .. }) = self.wave_area.as_deref() else {
            return None;
        };
        (self.attack_enabled && *target == id).then(|| {
            crate::global::attack::GetBoundRect(at[0], at[1], at[2] + height / 2)
        })
    }

    /// 6486D0 对绑定目标沿用第一组武器百分比，其他目标取第二组固定伤害。
    pub(crate) fn shock_attack(&self, id: Identity) -> Option<AttackInfo> {
        self.attack_by_hit_count(id).or_else(|| self.attack_by_phase(id))
    }

    /// 首击与各受体次数上限依赖先前已处理的命中，延迟交付时仍须按原顺序判断。
    pub(crate) fn attack_by_hit_count(&self, id: Identity) -> Option<AttackInfo> {
        // 653720 → 652B80、697180 → 697200 只在当前受体回调期间清零固伤和反应。
        // 使用单次 ATK 副本，保留 13h、声音、STUCK 及原始武器和绝对伤害字段。
        if self.additional.fighter_hits.as_ref().is_some_and(|g| g.at_damage_limit(id)) {
            let mut attack=self.attack.clone()?;
            SetCurrentAttackPower(&mut attack, 0.);
            SetCurrentAttackeDamageAct(&mut attack, 0);
            return Some(attack)
        }
        if self.fluore_first(id) {
            let mut attack=self.attack.clone()?;
            attack.active_status[0].probability=100.;
            return Some(attack);
        }
        None
    }

    /// 命中时的动作阶段和指定受体决定本段攻击，排队期间施放者可能已收招或切到末击。
    pub(crate) fn attack_by_phase(&self, id: Identity) -> Option<AttackInfo> {
        if self.mage_device.is_some() {return self.attack.clone();}
        if self.additional.typhoon.is_some() {return self.typhoon_attack(id);}
        if self.additional.spike.is_some() {return self.spike_attack(id);}
        let Some(Instance::Shock { target, .. }) = self.wave_area.as_deref() else {
            return None;
        };
        if *target == id {
            return self.attack.clone();
        }
        let Class::ShockWaveArea(src) = &self.definition.class else {
            return None;
        };
        let mut attack = src.final_attack.clone();
        SetCurrentAttackPower(&mut attack, self.level as f32);
        Some(attack)
    }

    /// 6485A0 持续期间依附目标，爆炸开始前解除控制。
    pub(crate) fn shock_hold(&self, id: Identity) -> bool {
        !self.dead
            && matches!(self.wave_area.as_deref(),Some(Instance::Shock{target,end:false,..}) if id==*target)
    }

    /// 648188 扩散前只接受绑定目标的直接接触。
    pub(super) fn shock_excludes(&self, id: Identity) -> bool {
        matches!(self.wave_area.as_deref(),Some(Instance::Shock{target,end:false,..}) if id!=*target)
    }

    /// 647E90、64CD90 先推进运动和时钟。每次调用最多触发一次周期，不用帧率决定次数。
    pub(super) fn advance_wave_area(
        &mut self,
        now: i32,
        parent: [i32; 3],
        alive: bool,
    ) -> Result<()> {
        let age = now.wrapping_sub(self.motion.spawn.at);
        let finished = self.animation.as_ref().is_some_and(|a| IsEnd(a));
        match (self.wave_area.as_deref_mut(), &self.definition.class) {
            (
                Some(Instance::Shock {
                    target,
                    offset,
                    bonus,
                    duration,
                    hits,
                    next,
                    explode,
                    tail,
                    end,
                }),
                Class::ShockWaveArea(src),
            ) => {
                if *end {
                    if finished {
                        self.destroy()?;
                    }
                    return Ok(());
                }
                let Some(host) = self
                    .scene
                    .iter()
                    .find(|c| c.network == Some(*target) && c.alive)
                else {
                    return self.destroy();
                };
                // 944FEC、522D96 保持绑定时的偏移；648162 起爆后留在解绑点。
                self.motion.position = offset.resolve(host.position);
                self.attack_enabled = self.remote;
                if *next < *hits && age >= *next * (*duration / *hits) {
                    if *next > 0 {
                        self.history.reset_for_attack();
                    }
                    self.attack_enabled = true;
                    *next += 1;
                }
                if age >= *duration && *next >= *hits {
                    if !*explode {
                        return self.destroy();
                    }
                    *end = true;
                    let main = src.clips[1].start(now, 0.)?;
                    self.motion_path = Some(main.path);
                    self.animation = Some(main.clock);
                    self.attack
                        .as_mut()
                        .context("shock attack missing")?
                        .damage_bonus = *bonus;
                    self.history.reset_for_attack();
                    self.attack_enabled = true;
                    self.scale_motion(self.body_scale())?;
                    self.class_sound("R_GHOSTRUN_HIT");
                } else if !*tail && age >= *duration - src.clips[0].clip.duration_ms() {
                    *tail = true;
                    let main = src.clips[0].start(now, 0.)?;
                    self.motion_path = Some(main.path);
                    self.animation = Some(main.clock);
                    self.scale_motion(self.body_scale())?;
                } else if !*tail && finished {
                    SetAnimationCurrentTimeByFrame(self.animation.as_mut().unwrap(), 2, now)?;
                    ProcAnimation(self.animation.as_mut().unwrap(), now)?;
                }
            }
            (
                Some(Instance::Spin {
                    angle,
                    speed,
                    period,
                    remaining: _,
                    last,
                    from,
                    to,
                    start,
                    until,
                    reset,
                    sound,
                    hit,
                    end,
                    facing,
                    ..
                }),
                Class::WaveSpinArea(src),
            ) => {
                if *end {
                    if finished {
                        self.destroy()?;
                    }
                    return Ok(());
                }
                if !alive {
                    return self.destroy();
                }
                *angle += (age - *last) as f32 * *speed * 360. / *period as f32;
                *last = age;
                if *angle as i32 >= *reset {
                    self.history.reset_for_attack();
                    *reset += 360;
                }
                let play = *angle as i32 >= *sound;
                if play {
                    *sound += 360;
                }
                if age >= *until {
                    *start = *until;
                    *from = *to;
                    *to = if *to == src.radius[1] {
                        src.radius[0]
                    } else {
                        src.radius[1]
                    };
                    let term = interpolate_range(
                        src.period[0] as f32,
                        src.period[1] as f32,
                        (self.random.next_value() % 100) as i32,
                        99,
                    ) as i32;
                    *until = *start + (term as f32 * *speed) as i32;
                }
                let radius =
                    interpolate_range(*from as f32, *to as f32, age - *start, *until - *start)
                        as i32;
                let (sin, cos) = crate::global::math::ToRadian((*angle as i32) as f32).sin_cos();
                let dx = (cos * radius as f32) as i32;
                self.motion.position[0] = (parent[0] + if *facing { dx } else { -dx }) as f32;
                self.motion.position[1] = (parent[1] + (sin * radius as f32 * 0.29) as i32) as f32;
                if *hit && finished {
                    *hit = false;
                    self.motion_path = None;
                    self.animation = Some(CreateAnimation(
                        self.definition
                            .basic
                            .clip
                            .clone()
                            .context("missing spin clip")?,
                        now)?);
                    ProcAnimation(self.animation.as_mut().unwrap(), now)?;
                    self.attached = Self::spin_layers(&src.clips[..3], now)?;
                    SetAnimationCurrentTimeByFrame(&mut self.attached[0].clock, 2, now)?;
                    ProcAnimation(&mut self.attached[0].clock, now)?;
                }
                if play {
                    self.class_sound("BOODONG_BALL");
                }
            }
            _ => {}
        }
        Ok(())
    }
}
