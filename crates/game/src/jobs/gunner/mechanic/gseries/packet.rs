//! 6FFCE0…700C49 与 944F0D、94500B 共用同一份创建参数计算。
use crate::global::object::{GetDirection, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetLevelData, GetSkill};
use super::*;

/// 4F2E70 只写入低 WORD。ATK 加成的读取端再按有符号数扩展。
fn word(v: &mut Vec<u8>, n: i32) {
    v.extend_from_slice(&(n as u16).to_le_bytes());
}

/// 6FFE80、7003B7、7009B7。未学技能不贡献加成，实际等级与修正来自技能实例。
fn rate(ext: GExtension, skills: &SkillCollection, m: &mut SkillModifierChain, skill: i32) -> i32 {
    let sources = match skill {
        CORONA => [(THUNDER, 2), (RAPTOR, 2)],
        THUNDER => [(CORONA, 3), (RAPTOR, 3)],
        RAPTOR => [(CORONA, 4), (THUNDER, 3)],
        _ => unreachable!(),
    };
    let mut percent = 100i32;
    for (id, col) in sources {
        if let Some(s) = GetSkill(skills, id).filter(|s| s.level > 0) {
            percent = percent.wrapping_add(GetLevelData(s, col, s.level, Some(m)));
        }
    }
    ext.attack(skills, m, percent)
}

/// 基础攻击经过地下城或决斗场换算，最后转成 ATK 的额外百分比。
fn bonus(s: &CNRDSkill, col: i32, m: &mut SkillModifierChain, percent: i32) -> i32 {
    (GetAttackBonusRate(s, col, Some(m)).wrapping_mul(percent) / 100).wrapping_sub(100)
}

/// 6FFF10、700110、7006D0 按来源选择管理对象初态。
fn start(skill: i32, old: Option<i32>) -> u8 {
    match (old, skill) {
        (Some(THUNDER), _) | (Some(RAPTOR), THUNDER) => g::SWITCHING,
        (Some(RAPTOR), CORONA) => g::FROM_RAPTOR,
        _ => g::ASSEMBLING,
    }
}

/// 子件数量和对象号由构造器的循环决定，不用技能资料中的冷却或射速代替。
fn family(skill: i32) -> (u16, usize) {
    match skill {
        CORONA => (g::CORONA_MANAGER as u16, 0),
        THUNDER => (g::THUNDER_MANAGER as u16, 3),
        RAPTOR => (g::RAPTOR_MANAGER as u16, 6),
        _ => unreachable!(),
    }
}

/// 管理对象含一个按需写入的累计时间。G2 变为 G3 时六台按对共用三个出发点。
fn manager_data(
    s: &CNRDSkill,
    m: &mut SkillModifierChain,
    old: Option<i32>,
    age: i32,
    positions: Option<[[i32; 3]; 3]>,
) -> Vec<u8> {
    let mut v = vec![start(s.index, old)];
    match s.index {
        CORONA => {
            v.push(GetIntData(s, 1, Some(m)) as u8);
            word(&mut v, GetIntData(s, 4, Some(m)));
            word(&mut v, GetIntData(s, 5, Some(m)));
        }
        THUNDER => word(&mut v, GetIntData(s, 1, Some(m))),
        RAPTOR => word(&mut v, GetIntData(s, 4, Some(m)) / 2),
        _ => unreachable!(),
    }
    if old.is_some() {
        v.extend_from_slice(&age.to_le_bytes());
    }
    if let Some(positions) = positions {
        for xyz in positions {
            for n in xyz {
                word(&mut v, n);
            }
        }
    }
    v
}

impl GSeries {
    /// 7002E0、7008E0 读子件自身的周期和两个关联技能的加成。
    fn child_data(
        &self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        skill: i32,
        parent: Identity,
    ) -> Result<Vec<u8>> {
        let s = GetSkill(&r.skills, skill).context("missing G-series skill")?;
        let mut v = packed(parent).to_le_bytes().to_vec();
        let percent = rate(self.extension, &r.skills, m, skill);
        if skill == THUNDER {
            word(&mut v, GetIntData(s, 3, Some(m)));
            word(&mut v, GetIntData(s, 4, Some(m)) / 2);
            v.push(GetIntData(s, 5, Some(m)) as u8);
            v.push(GetIntData(s, 6, Some(m)) as u8);
            word(&mut v, bonus(s, 0, m, percent));
            word(&mut v, bonus(s, 1, m, percent));
        } else {
            word(&mut v, GetIntData(s, 1, Some(m)));
            word(&mut v, GetIntData(s, 3, Some(m)));
            word(&mut v, bonus(s, 0, m, percent));
            v.extend_from_slice(&GetLevelData(s, 1, s.level, Some(m)).to_le_bytes());
            v.push(GetIntData(s, 5, Some(m)) as u8);
        }
        Ok(v)
    }

    /// 6FFCE0 不在施法时缓存攻击。每次射出时再取 L0、L2、S6、S7 与两个改装等级。
    pub(super) fn bullet(
        &self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        pos: [i32; 3],
        right: bool,
    ) -> Result<Bullet> {
        let s = GetSkill(&r.skills, CORONA).context("missing G1")?;
        let percent = rate(self.extension, &r.skills, m, CORONA);
        let mut data = Vec::with_capacity(5);
        word(&mut data, GetLevelData(s, 2, s.level, Some(m)));
        data.push(GetIntData(s, 6, Some(m)) as u8);
        word(&mut data, GetIntData(s, 7, Some(m)));
        Ok(Bullet {
            owner: r.network_identity.unwrap_or([u16::MAX, 0]),
            identity: [u16::MAX, 0],
            secondary: [u16::MAX, 0],
            index: g::CORONA_BULLET as u16,
            parameter: bonus(s, 0, m, percent),
            motion: moving::movement(&self.particle, pos, right)?,
            data,
        })
    }

    /// 4FA3A0 首先登记管理对象，随后按固定次序创建子件。绑定的是角色所属场景中的实例号。
    fn install(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        p: Stationary,
        data: Vec<u8>,
        now: i32,
    ) -> Result<u32> {
        let index = p.index;
        let definition = self.definitions[usize::from(index - g::CORONA_MANAGER as u16)].clone();
        let duration = p.parameter;
        let id = crate::global::projectile::SendCreatePassiveObjectPacketPos(w, definition, p, data, now, IsMyControlObject(r))?;
        let params = object(w, id)
            .context("missing created G-series OBJ")?
            .g_parameters()?;
        let (skill, age) = match params {
            Parameters::Corona { age, .. } => (CORONA, age),
            Parameters::Thunder { age, .. } => (THUNDER, age),
            Parameters::Raptor { age, .. } => (RAPTOR, age),
            Parameters::Rotor { .. } | Parameters::Drone { .. } => {
                let f = self.active.as_mut().context("orphan G-series child")?;
                if f.skill == THUNDER && object(w, f.manager).unwrap().g_phase().0 == g::SWITCHING {
                    object_mut(w, id).unwrap().g_state(g::SWITCHING, &[], now)?;
                }
                f.children.push(id);
                return Ok(id);
            }
            _ => anyhow::bail!("unexpected G-series manager"),
        };
        // 随机数由实际锁定时钟消费，物件创建不预抽技能随机数。
        self.active = Some(Form {
            skill,
            manager: id,
            children: Vec::with_capacity(family(skill).1),
            duration,
            age,
            started: now,
            joint: false,
            changing: None,
            presses: VecDeque::new(),
            last_shot: None,
            rotation: now,
            charge: if let Parameters::Thunder { charge, .. } = params {
                Some(crate::interval_timer::IntervalTimer::new(
                    charge, 3, false, false,
                ))
            } else {
                None
            },
        });
        Ok(id)
    }

    /// 主对象创建时只延长剩余时长。切换后继续使用原始总时长。
    pub(super) fn create(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        skill: i32,
        duration: i32,
        old: Option<i32>,
        elapsed: i32,
        positions: Option<[[i32; 3]; 3]>,
    ) -> Result<()> {
        let s = GetSkill(&r.skills, skill).context("missing G-series manager skill")?;
        let now = r.resources.now_ms;
        let (index, count) = family(skill);
        if !w.permits_creation(r.network_identity.map(Key::Character), index.into()) {
            return Ok(());
        }
        let age = if old.is_some() {
            let extension = GetIntData(s, 2, Some(m));
            elapsed
                .saturating_sub(self.extension.duration(&r.skills, m, extension))
                .max(0)
        } else {
            0
        };
        let data = manager_data(s, m, old, age, positions);
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        let center = self.geometry.center(skill, r.position(), right);
        let owner = r.network_identity;
        let packet = |index, parameter, p: [i32; 3]| Stationary {
            owner,
            index,
            parameter,
            identity: [u16::MAX; 2],
            position: p.map(|n| n as i16),
            direction: right.into(),
            data: [],
        };
        let manager = self.install(r, w, packet(index, duration, center), data, now)?;
        if count > 0 && w.permits_creation(owner.map(Key::Character), u32::from(index) + 1) {
            let parent = object(w, manager).unwrap().local_identity();
            let data = self.child_data(r, m, skill, parent)?;
            let corona = self.geometry.center(CORONA, r.position(), right);
            for i in 0..count {
                let p = if old == Some(CORONA) {
                    corona
                } else if let Some(points) = positions {
                    points[i / 2]
                } else {
                    // 70063D 接受 G3 的三组成对终点，按初始角重算。
                    Geometry::rotor(
                        center,
                        right,
                        GetIntData(s, 3, Some(m)),
                        GetIntData(s, 4, Some(m)) / 2,
                        i,
                        0,
                    )?
                };
                self.install(r, w, packet(index + 1, i as i32, p), data.clone(), now)?;
            }
        }
        Ok(())
    }
}

impl PlayerCharacter {
    /// 94500B 核验控制席、物件号、所有者、形态、持续时间、子件次序和每一列附加数据。
    pub fn receive_gseries_stationary(&mut self, body: &[u8], seat: u8, now: i32) -> Result<bool> {
        let Ok((p, data)) = Stationary::decode_stationary_data(body) else {
            return Ok(false);
        };
        let Some(g) = self.gunner_actions.gseries.as_mut() else {
            return Ok(false);
        };
        g.receive_stationary(
            &self.runtime,
            &mut self.objects,
            &mut self.skill_environment.modifier,
            p,
            data,
            seat,
            now,
        )
    }
    /// 66FCB0 旋雷者的子件通知只交给该角色已登记的管理者。
    pub fn receive_gseries_charge(
        &mut self,
        p: dnf_protocol::peer::SkillEffectPacket<0>,
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        let Some(g) = self.gunner_actions.gseries.as_ref() else {
            return Ok(false);
        };
        g.receive_charge(&self.runtime, &mut self.objects, p, seat, now)
    }
    /// 944F0D 只交付本角色的 G 系物件和技能倍率。
    pub fn receive_gseries_moving(&mut self, p: Bullet, seat: u8, now: i32) -> Result<bool> {
        let Some(g) = self.gunner_actions.gseries.as_ref() else {
            return Ok(false);
        };
        g.receive_moving(
            &self.runtime,
            &mut self.objects,
            &mut self.skill_environment.modifier,
            p,
            seat,
            now,
        )
    }
}

impl GSeries {
    /// 94500B 核验主件和子件的真实次序、形态与旧时钟；通过后原地登记。
    fn receive_stationary(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        p: Stationary,
        data: &[u8],
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        if IsMyControlObject(r)
            || r.hp.dead
            || p.identity[0] != passive_network(seat)
            || p.owner.is_none()
            || p.owner != r.network_identity
            || p.identity[1] == u16::MAX
            || w.instances.iter().any(|o| o.peer_id == Some(p.identity))
        {
            return Ok(false);
        }
        if matches!(u32::from(p.index), g::ROTOR | g::DRONE) {
            let Some(f) = &self.active else {
                return Ok(false);
            };
            let (id, count) = family(f.skill);
            if p.index != id + 1
                || f.children.len() >= count
                || p.parameter != f.children.len() as i32
            {
                return Ok(false);
            }
            let Some(parent) = object(w, f.manager).and_then(|o| o.peer_id) else {
                return Ok(false);
            };
            if self.child_data(r, m, f.skill, parent)? != data {
                return Ok(false);
            }
        } else {
            let Some((skill, duration, old)) = self.expected else {
                return Ok(false);
            };
            if p.index != family(skill).0 || p.parameter != duration {
                return Ok(false);
            }
            let Some(s) = GetSkill(&r.skills, skill) else {
                return Ok(false);
            };
            let mut reader = dnf_protocol::Reader::new(data);
            let (age, from) = match Parameters::read(p.index.into(), &mut reader) {
                Ok(Parameters::Corona { age, .. } | Parameters::Thunder { age, .. }) => (age, None),
                Ok(Parameters::Raptor { age, from, .. }) => (age, from),
                _ => return Ok(false),
            };
            // 67009B…6700AF 取解体结束时的累计时钟。70006A…70007D 只截负值，
            // 解体跨过到期点也会先收到 15h，再由控制席注销。初次施放仍不允许附加时钟。
            if manager_data(s, m, old, age, from) != data {
                return Ok(false);
            }
            self.expected = None;
        }
        self.install(r, w, p, data.to_vec(), now)?;
        Ok(true)
    }

    /// 66FCB0 不接受另一位机械师的同号旋雷者。
    fn receive_charge(
        &self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        p: dnf_protocol::peer::SkillEffectPacket<0>,
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        if IsMyControlObject(r)
            || r.hp.dead
            // 1Ah 发自旋雷者子物件，字段 2 为充能指令。所属角色技能另查 THUNDER。
            || p.skill != g::CHARGE_EFFECT
            || p.identity[0] != passive_network(seat)
        {
            return Ok(false);
        }
        let Some(f) = self.active.as_ref().filter(|f| f.skill == THUNDER) else {
            return Ok(false);
        };
        if object(w, f.manager).is_none_or(|o| o.g_phase().0 != g::IDLE) {
            return Ok(false);
        }
        for &id in &f.children {
            if let Some(o) = object_mut(w, id)
                && o.network_identity() == Some(p.identity)
            {
                return o.receive_g_charge(now);
            }
        }
        Ok(false)
    }

    /// 944F0D 核验弹体、归属与射击资格，登记成功才消耗。
    fn receive_moving(
        &self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        p: Bullet,
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        let Some(f) = self.active.as_ref().filter(|f| f.skill == CORONA) else {
            return Ok(false);
        };
        let Some(o) = object(w, f.manager) else {
            return Ok(false);
        };
        if IsMyControlObject(r)
            || r.hp.dead
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || w.instances.iter().any(|o| o.peer_id == Some(p.identity))
            || !o.g_shot_pending()
        {
            return Ok(false);
        }
        let mut expected = self.bullet(r, m, p.motion.position, p.motion.right)?;
        expected.identity = p.identity;
        if p != expected {
            return Ok(false);
        }
        w.skill_motion(
            self.definitions[1].clone(),
            self.particle.clone(),
            p,
            now,
            true,
        )?;
        object_mut(w, f.manager).unwrap().g_shot_delivered();
        Ok(true)
    }
}
