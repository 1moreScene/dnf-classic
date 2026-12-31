//! 5C37C0、4FA3A0。1A 只传连击、蓄力和输入决定。15 的归属、场景号和创建次数另行校验。
use crate::jobs::constants::priest as skill_id;
use crate::global::attack::{
    GetCurrentAttackBonusRate, SetCurrentAttackBonusRate, SetCurrentAttackPower,
};
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetLevelData, GetPower, GetSkill};
use super::physical::{THROW_WEAPON, mix};
use super::*;
use crate::passive_object::equipment_creation::{EquipmentCreation, Released};
use crate::{
    character::weapon::WeaponSubType, jobs::player::PlayerCharacter,
};
use dnf_protocol::{
    nudp::PeerMessage,
    peer::{
        ObjectDirection, ParticleMovement, PassiveObjectPacket, SkillEffectPacket,
        StationaryObjectPacket, passive_network,
    },
};
type Packet = PassiveObjectPacket<ParticleMovement>;

#[derive(Default)]
pub(super) struct Delivery {
    out: Vec<PeerMessage>,
    released: Vec<(Released<Packet>, i32)>,
    pub(super) expected: BTreeMap<u16, (StationaryObjectPacket<0>, Vec<u8>)>,
    pub(super) flying: Option<Box<EquipmentCreation<Packet, Option<usize>>>>,
}

impl PlayerCharacter {
    /// 每个已交付的 15h 独立占号，后续技能不能借用正在等穿戴的旧物件身份。
    pub fn pending_equipment_creations(&self) -> impl Iterator<Item = (u16, [u16; 2])> + '_ {
        self.priest_actions.exorcist.iter().flat_map(|x| {
            x.peer
                .flying
                .as_ref()
                .and_then(|f| f.pending_identity())
                .map(|id| (THROW_WEAPON, id))
                .into_iter()
                .chain(
                    x.peer
                        .released
                        .iter()
                        .map(|(s, _)| (s.packet.index, s.packet.identity)),
                )
                .chain(x.magic.objects.pending_darkness())
        })
    }

    /// 单独查询投掷占用的房间编号。
    pub fn pending_throw_identity(&self) -> Option<[u16; 2]> {
        self.pending_equipment_creations()
            .find(|p| p.0 == THROW_WEAPON)
            .map(|p| p.1)
    }

    /// 旧的单次出手查询。房间号占用和注销按实例集合逐个核实。
    pub fn pending_equipment_creation(&self) -> Option<(u16, [u16; 2])> {
        self.pending_equipment_creations().next()
    }

    /// 17h 可在装备详情之前到达。撤掉对应预留，不能影响同角色的下一次出手。
    pub fn cancel_equipment_identity(&mut self, id: [u16; 2]) -> bool {
        let Some(x) = &mut self.priest_actions.exorcist else {
            return false;
        };
        if let Some(f) = &mut x.peer.flying
            && f.pending_identity() == Some(id)
        {
            x.peer.flying = None;
            return true;
        }
        let before = x.peer.released.len();
        x.peer.released.retain(|(s, _)| s.packet.identity != id);
        before != x.peer.released.len() || x.magic.objects.cancel_pending_darkness(id)
    }

    /// 频道确认全部装备修正和有效技能等级后重验原 15h。控制者不会借此重新发射。
    pub(crate) fn confirm_projectile_equipment(&mut self) -> Result<()> {
        let Some(x) = &mut self.priest_actions.exorcist else {
            return Ok(());
        };
        let r = &self.runtime;
        let env = &mut self.skill_environment;
        let w = &mut self.objects;
        // 原方向与蓄气属于发射动作，后续移动、转身或开始另一技能均不得改变这两项。
        for (mut s, charge) in std::mem::take(&mut x.peer.released) {
            if !s.valid(r, w) || !learned(r, crate::jobs::priest::THROW_WEAPON_SKILL) {
                continue;
            }
            let (sample, kind) = x.throw_sample(r, env, charge, s.packet.motion.right)?;
            if s.packet.matches_creation(&sample) {
                x.place_throw(w, s.packet, s.at, true, kind)?;
            } else if s.retry(sample) {
                x.peer.released.push((s, charge));
            }
        }
        if let Some(window) = &x.peer.flying {
            if !window.belongs_to(r)
                || !learned(r, crate::jobs::priest::THROW_WEAPON_SKILL)
                || GetState(&r.action) != state(State::ThrowWeapon)
                || x.phase != WEAPON_THROW
            {
                x.peer.flying = None;
            } else {
                let sample = x.throw_packet(r, env)?;
                if let Some((p, kind, now)) = x
                    .peer
                    .flying
                    .as_mut()
                    .and_then(|window| window.confirm(r, w, sample))
                {
                    x.place_throw(w, p, now, true, kind)?;
                    x.peer.flying = None;
                }
            }
        }
        x.magic.objects.confirm_darkness(r, env, w)
    }
}

use crate::jobs::constants::priest::ANTIAIR_UPPER;
use crate::jobs::constants::priest::GIANT_SWING;

impl PlayerCharacter {
    /// 分派和技能消费共用这六种 1Ah 受体编号。
    pub(in crate::jobs) const EXORCIST_EFFECTS: [i32; 6] =
        [ANTIAIR_UPPER, GIANT_SWING, HOME_RUN, SMASH, LATENT_DRAGON, ATOMIC];

    /// 与其余职业的技能通知一起取走本帧消息，单机也消费队列以免积压。
    pub(crate) fn take_exorcist_effects(&mut self) -> Vec<PeerMessage> {
        self.priest_actions.exorcist
            .as_mut()
            .map(|x| std::mem::take(&mut x.peer.out))
            .unwrap_or_default()
    }

    /// 760CB5、760E83、760FCE、761056 先验证施放席和当前阶段，不能跨职业或跨动作借用同号技能。
    pub fn receive_exorcist_effect<'a>(&mut self, body: impl dnf_protocol::peer::ReadSkillEffect<'a>) -> Result<bool> {
        let WeaponSubType::Priest(weapon) = self.weapon() else {
            return Ok(false);
        };
        let Some(x) = &mut self.priest_actions.exorcist else {
            return Ok(false);
        };
        let r = &mut self.runtime;
        if IsMyControlObject(r) || r.hp.dead {
            return Ok(false);
        }
        let Ok(body) = body.read_skill_effect() else { return Ok(false) };
        let (h, _) = body.parts();
        if Some(h.identity) != r.network_identity {
            return Ok(false);
        }
        let skill = i32::from(h.skill);
        if let Some(p) = body.fixed::<1>()
            && matches!(skill, ANTIAIR_UPPER | LATENT_DRAGON)
        {
            if !x.resolve_charge(
                r,
                &mut self.skill_environment,
                p.skill.into(),
                p.data[0].into(),
            )? {
                return Ok(false);
            }
            if p.data[0] == 100 {
                let waves: &[u16] = if skill == ANTIAIR_UPPER {
                    &[24017, 24018]
                } else {
                    &[24016]
                };
                for &index in waves {
                    x.wave(
                        r,
                        &mut self.skill_environment,
                        &mut self.objects,
                        index,
                        weapon,
                    )?;
                }
            }
            return Ok(true);
        }
        if skill == HOME_RUN && body.fixed::<0>().is_some() && x.continuation(r, HOME_RUN)
        {
            return Ok(x.grab.accept_press());
        }
        if skill == ATOMIC && let Some(p) = body.fixed::<4>()
            && x.atomic(r)
            && x.probing(r)
        {
            let key = u32::from_le_bytes(p.data);
            return Ok(x.grab.contacts.remove(&key) && x.grab.bind_atomic(key, r));
        }
        let (speed, movement, dir) = if skill == GIANT_SWING
            && let Some(p) = body.fixed::<4>()
            && x.skill == GIANT_SWING
            && x.phase == GIANT_SPIN
            && GetState(&r.action) == state(State::GiantSwing)
        {
            (word(&p.data, 0), word(&p.data, 2), 4)
        } else if skill == SMASH
            && let Some(p) = body.fixed::<3>()
            && x.continuation(r, SMASH)
            && matches!(p.data[2], 0 | 1 | 4)
        {
            (word(&p.data, 0), 100, i32::from(p.data[2]))
        } else {
            return Ok(false);
        };
        let s = &r.skills.skills[&x.skill];
        let m = &mut self.skill_environment.modifier;
        let (a, b) = if x.skill == GIANT_SWING {
            (GetIntData(s, 3, Some(m)), GetIntData(s, 4, Some(m)))
        } else {
            (GetIntData(s, 1, Some(m)), 100)
        };
        if !(100..=a).contains(&speed)
            || !(100..=b).contains(&movement)
            || x.hits >= GetLevelData(s, 3, s.level, Some(m))
        {
            return Ok(false);
        }
        x.repeat_motion(r, &mut self.effects, weapon, speed, movement, dir)?;
        Ok(true)
    }

    /// 94500B 保留发射者的量化坐标，检查其余运动、附加区和网络域后一次性消费创建资格。
    pub fn receive_exorcist_weapon(&mut self, body: &[u8], seat: u8, now: i32) -> Result<bool> {
        let Some(x) = &mut self.priest_actions.exorcist else {
            return Ok(false);
        };
        x.receive_weapon(
            &self.runtime,
            &mut self.skill_environment,
            &mut self.objects,
            body,
            seat,
            now,
        )
    }
}

impl Exorcist {
    /// 巨旋风与定点冲击共用本次穿戴、待交付和物件表。运动报文一经识别，拒绝时也直接返回。
    fn receive_weapon(
        &mut self,
        r: &CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        w: &mut ObjectWorld,
        body: &[u8],
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        if IsMyControlObject(r) || r.hp.dead {
            return Ok(false);
        }
        let available = |id: [u16; 2]| {
            id[0] == passive_network(seat)
                && id[1] != u16::MAX
                && !w.instances.iter().any(|o| o.peer_id == Some(id))
        };
        if let Ok(p) = Packet::decode_particle(body)
            && p.index == THROW_WEAPON
        {
            if self.peer
                .released
                .iter()
                .any(|(s, _)| s.packet.identity == p.identity)
            {
                return Ok(false);
            }
            return self.receive_throw(r, env, w, p, seat, now);
        }
        let Ok((p, data)) = StationaryObjectPacket::<0>::decode_stationary_data(body) else {
            return Ok(false);
        };
        let Some((expected, bytes)) = self.peer.expected.get(&p.index) else {
            return Ok(false);
        };
        if !available(p.identity)
            || p.owner.is_none()
            || p.owner != r.network_identity
            || !p.matches_creation(expected)
            || data != bytes
        {
            return Ok(false);
        }
        let index = p.index;
        self.place_wave(w, p, data.to_vec(), now, false)?;
        self.peer.expected.remove(&index);
        Ok(true)
    }
}

/// 4F2E70 保存小端无符号短整数，调用前已核实消息长度。
fn word(a: &[u8], i: usize) -> i32 {
    i32::from(u16::from_le_bytes([a[i], a[i + 1]]))
}

impl Exorcist {
    /// 本地先执行一次对应动作，再向其他席发送同一组参数。
    pub(super) fn notice<const N: usize>(
        &mut self,
        r: &CharacterRuntime,
        skill: i32,
        data: [u8; N],
    ) {
        if let Some(identity) = r.network_identity
            && IsMyControlObject(r)
        {
            self.peer.out.push(
                SkillEffectPacket {
                    identity,
                    skill: skill as u8,
                    data,
                }
                .message(),
            );
        }
    }

    /// 768FD6、76900C 依次写动画和移动倍率。769373、76938A 改为动画倍率和一个方向字节。
    pub(super) fn send_repeat(
        &mut self,
        r: &CharacterRuntime,
        speed: i32,
        movement: i32,
        dir: i32,
    ) {
        let [a, b] = (speed as u16).to_le_bytes();
        let [c, d] = (movement as u16).to_le_bytes();
        if self.skill == GIANT_SWING {
            self.notice(r, GIANT_SWING, [a, b, c, d]);
        } else {
            self.notice(r, SMASH, [a, b, dir as u8]);
        }
    }

    /// 761E33 和 762396 以实际触发帧的武器取出生偏移；剑气与地震各取一次当前攻击副本。
    pub(super) fn wave(
        &mut self,
        r: &CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        w: &mut ObjectWorld,
        index: u16,
        weapon: PriestWeapon,
    ) -> Result<()> {
        let s = &r.skills.skills[&LATENT_DRAGON];
        let mut data = |c| GetIntData(s, c, Some(&mut env.modifier));
        let base = GetCurrentAttackBonusRate(&r.resources.motions.attack) + 100;
        let (dx, parameter, extra) = match index {
            24016 => (
                [133, 121, 171, 179, 155][weapon.index()],
                data(3),
                (data(2) as u16).to_le_bytes().to_vec(),
            ),
            24017 => (0, base * data(7) / 100 - 100, vec![]),
            24018 => (
                [-153, -114, -163, -170, -186][weapon.index()],
                base * data(9) / 100 - 100,
                (data(8) as u16).to_le_bytes().to_vec(),
            ),
            _ => anyhow::bail!("invalid wave"),
        };
        self.stationary(r, w, index, dx, parameter, extra)
    }

    /// 763DB8…763EA2 按原字宽传 L4 半径、L6 概率、L7 等级和 L8 期限。
    pub(super) fn shock(
        &mut self,
        r: &CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        w: &mut ObjectWorld,
        weapon: PriestWeapon,
    ) -> Result<()> {
        let s = &r.skills.skills[&SMASH];
        let mut level = |i| GetLevelData(s, i, s.level, Some(&mut env.modifier));
        let mut bytes = (level(4) as u16).to_le_bytes().to_vec();
        bytes.extend((level(6) as f32 * 0.1).to_le_bytes());
        bytes.extend((level(7) as u16).to_le_bytes());
        bytes.extend(level(8).to_le_bytes());
        let damage = GetPower(s, 5, Some(&mut env.modifier));
        self.stationary(
            r,
            w,
            24015,
            [163, 151, 201, 209, 185][weapon.index()],
            damage,
            bytes,
        )
    }

    /// 4FA3A0 两端计算同一份技能参数，只有控制席主动创建，观察席等待 15h。
    fn stationary(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        index: u16,
        dx: i32,
        parameter: i32,
        bytes: Vec<u8>,
    ) -> Result<()> {
        let mut position = r.position();
        position[0] += if GetDirection(&r.resources) == MovementDirection::Right {
            dx
        } else {
            -dx
        };
        let p = StationaryObjectPacket {
            owner: r.network_identity,
            identity: [u16::MAX; 2],
            index,
            parameter,
            direction: ObjectDirection::Neutral,
            position: position.map(|v| v as i16),
            data: [],
        };
        if IsMyControlObject(r) {
            self.place_wave(w, p, bytes, r.resources.now_ms, true)?;
        } else {
            self.peer.expected.insert(index, (p, bytes));
        }
        Ok(())
    }

    /// 动作与攻击均来自各自 OBJ。仅修改当次实例，结束与过门沿用被动对象回收。
    fn place_wave(
        &self,
        w: &mut ObjectWorld,
        p: StationaryObjectPacket<0>,
        bytes: Vec<u8>,
        now: i32,
        control: bool,
    ) -> Result<()> {
        let index = p.index;
        let value = p.parameter;
        let def = if index == 24015 {
            self.physical.smash.clone()
        } else {
            self.dragon.waves[&index].clone()
        };
        crate::global::projectile::SendCreatePassiveObjectPacket(w, def, p, bytes, now, control, |o, b| {
            if index != 24017 {
                o.priest_wave(word(b, 0), now)?;
            }
            let a = o.attack.as_mut().context("missing wave attack")?;
            if index == 24015 {
                SetCurrentAttackPower(a, value as f32);
                crate::global::attack::SetChangeStatusIntoAttackInfo(
                    a, 0, crate::character::active_status::ActiveStatus::Stun as i32,
                    f32::from_le_bytes(b[2..6].try_into()?), word(b, 6),
                    i32::from_le_bytes(b[8..12].try_into()?),
                );
            } else {
                SetCurrentAttackBonusRate(a, value);
            }
            Ok(())
        })?;
        Ok(())
    }

    /// 763FCC…764163 按本次蓄气百分比插值，7640C7 从投掷时的 +1DD4 取原件。
    fn throw_packet(
        &self,
        r: &CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
    ) -> Result<(Packet, Option<usize>)> {
        self.throw_sample(
            r,
            env,
            self.time,
            GetDirection(&r.resources) == MovementDirection::Right,
        )
    }

    /// 764163 创建在 769805 的收招之前。角色动作结束后仅保留已核实过运动块的原始 15h。
    pub(super) fn finish_throw(&mut self, next: CharacterState) {
        if let Some(window) = self.peer.flying.take()
            && next == CharacterState::Standing
            && let Some(s) = window.release()
        {
            self.peer.released.push((s, self.time));
        }
        if next == CharacterState::Dead {
            self.peer.released.clear();
        }
    }

    /// 以本次出手的方向和潜龙蓄气值计算整组参数，技能等级和原件来自同一次装备重装。
    fn throw_sample(
        &self,
        r: &CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        charge: i32,
        right: bool,
    ) -> Result<(Packet, Option<usize>)> {
        let s = &r.skills.skills[&crate::jobs::priest::THROW_WEAPON_SKILL];
        let m = &mut env.modifier;
        let [damage, flight, stay] = [12, 13, 14].map(|col| {
            GetSkill(&r.skills, LATENT_DRAGON)
                .filter(|v| v.level > 0)
                .map_or(0, |v| mix(0, GetIntData(v, col, Some(m)), charge, 100))
        });
        let parameter = GetAttackBonusRate(s, 1, Some(m)) * (100 + damage) / 100 - 100;
        let mut data = Vec::new();
        for v in [
            GetIntData(s, 0, Some(m)) * (100 + flight) / 100,
            GetIntData(s, 1, Some(m)) + stay,
            GetIntData(s, 2, Some(m)),
        ] {
            data.extend((v as u16).to_le_bytes());
        }
        let kind = r
            .resources
            .worn_weapon
            .map(|(item, upgrade, amplification, kind)| {
                data.extend(item.to_le_bytes());
                data.extend([upgrade, amplification]);
                kind
            });
        let mut pos = r.position();
        pos[0] += if right { 59 } else { -59 };
        pos[2] += 51;
        let motion = self.physical.weapon.movement(pos, right, 0)?;
        let packet = Packet {
            owner: r.network_identity.unwrap_or([u16::MAX, 0]),
            secondary: [u16::MAX, 0],
            index: THROW_WEAPON,
            identity: [u16::MAX; 2],
            parameter,
            motion,
            data,
        };
        Ok((packet, kind))
    }

    /// 从 05h 阶段三开始保存该次蓄气的完整参数。此前动作中的穿戴不能供本次发射使用。
    pub(super) fn expect_throw(
        &mut self,
        r: &CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
    ) -> Result<()> {
        self.peer.flying = Some(Box::new(EquipmentCreation::new(self.throw_packet(r, env)?)));
        Ok(())
    }

    /// 763FCC 对应第 3 帧，观察端只保存用于校验迟到包的快照，不能在已消费 15h 后重新授权。
    pub(super) fn projectile(
        &mut self,
        r: &CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        if !learned(r, crate::jobs::priest::THROW_WEAPON_SKILL) || (!IsMyControlObject(r) && self.peer.flying.is_none()) {
            return Ok(());
        }
        let (packet, kind) = self.throw_packet(r, env)?;
        if IsMyControlObject(r) {
            self.place_throw(w, packet, r.resources.now_ms, false, kind)?;
        } else if let Some(window) = &mut self.peer.flying {
            window.remember((packet, kind));
        }
        Ok(())
    }

    /// 944F0D 和 6B2A80 以同一份 15h 绑定飞行、间隔、装备及强化外观。位置取控制席的量化值。
    fn receive_throw(
        &mut self,
        r: &CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        w: &mut ObjectWorld,
        p: Packet,
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        if !learned(r, crate::jobs::priest::THROW_WEAPON_SKILL)
            || self.phase != WEAPON_THROW
            || GetState(&r.action) != state(State::ThrowWeapon)
            || !self
                .peer
                .flying
                .as_ref()
                .is_some_and(|f| f.authorized(r, w, &p, seat))
        {
            return Ok(false);
        }
        let current = self.throw_packet(r, env)?;
        let window = self.peer.flying.as_mut().unwrap();
        if let Some(kind) = window.resolve(&p, &current) {
            self.place_throw(w, p, now, true, kind)?;
            self.peer.flying = None;
            return Ok(true);
        }
        // 50 的 L1 或 66 的静态列也可能由其他槽改变。只有可变参数能等待确认，PTL 运动和来源不能变化。
        let mut motion = current.0.motion;
        motion.position = p.motion.position;
        let valid = match p.data.as_slice() {
            [_, _, _, _, _, _] => current.0.data.len() == 6,
            [_, _, _, _, _, _, a, b, c, d, level, amp] => {
                current.0.data.len() == 12
                    && [*a, *b, *c, *d] != [0; 4]
                    && *level <= 31
                    && !crate::inventory::is_unpurified(*amp)
            }
            _ => false,
        };
        if valid && p.secondary == current.0.secondary && p.motion == motion {
            window.wait(p, seat, now);
        }
        Ok(false)
    }

    /// 24014 飞行的朝向和起点来自控制端 PTL 包，原地阶段只更换攻击副本。
    fn place_throw(
        &self,
        w: &mut ObjectWorld,
        p: Packet,
        now: i32,
        peer: bool,
        kind: Option<usize>,
    ) -> Result<()> {
        use crate::{
            action::Key,
            passive_object::{ObjectSpawn, moving},
        };
        let weapon = &self.physical.weapon;
        let times = [0, 2, 4].map(|offset| word(&p.data, offset));
        ensure!(kind.is_none_or(|n| n < 5), "invalid CNThrowWeapon subtype");
        let equipment = match (kind, p.data.as_slice()) {
            (Some(i), [_, _, _, _, _, _, a, b, c, d, level, kind]) => {
                Some((u32::from_le_bytes([*a, *b, *c, *d]), *level, *kind, i))
            }
            (None, [_, _, _, _, _, _]) => None,
            _ => anyhow::bail!("invalid CNThrowWeapon equipment"),
        };
        let id = crate::global::projectile::AddObject(w,
            ObjectSpawn {
                definition: weapon.definition.clone(),
                level: p.parameter,
                master: (p.owner != [u16::MAX, 0]).then_some(Key::Character(p.owner)),
            },
            Some(std::sync::Arc::new(weapon.parameters().clone())),
            moving::initial_motion(&p.motion, now),
            false,
            peer.then_some((p.identity[0], Some(p.identity[1]))),
        )?;
        let o = w
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing CNThrowWeapon")?;
        o.init_priest_throw(
            times,
            weapon.range(times[0]),
            self.physical.still.clone(),
            self.physical.disappear.clone(),
            equipment,
        )?;
        if !peer && p.owner != [u16::MAX, 0] {
            o.particle_creation = Some(Box::new(p));
        }
        Ok(())
    }
}

impl Exorcist {
    /// 先检查 05 的参数个数、上一阶段和接触资格，失败不得撤销已挂接的武器、附层和霸体。
    pub(crate) fn validate(
        &self,
        r: &CharacterRuntime,
        request: &crate::character::StateRequest,
    ) -> Result<()> {
        let same = request.state == GetState(&r.action);
        let args = request.arguments.as_slice();
        let (id, ok) = match request.state.job::<State>() {
            Some(State::GiantSwing) => (
                GIANT_SWING,
                match args {
                    [START] => !same,
                    [GIANT_SPIN] => same && self.phase == START,
                    [GIANT_FINISH, speed] => same && self.phase == GIANT_SPIN && *speed > 0,
                    _ => false,
                },
            ),
            Some(State::HomeRun) => (
                HOME_RUN,
                match args {
                    [START] => !same,
                    [HOME_CATCH, k, time] => {
                        same && self.phase == START
                            && *time >= 0
                            && (self.grab.pending == Some(*k as u32)
                                || !IsMyControlObject(r)
                                    && self.grab.contacts.contains(&(*k as u32)))
                    }
                    [HOME_THROW, count] => same && self.phase == HOME_CATCH && (0..=self.grab.limit).contains(count),
                    _ => false,
                },
            ),
            Some(State::RepeatedSmash) => (
                SMASH,
                match args {
                    [START] => !same,
                    [SMASH_FINISH, 0 | 1 | 4] => same && self.phase == START,
                    _ => false,
                },
            ),
            Some(State::ThrowWeapon) => (
                crate::jobs::priest::THROW_WEAPON_SKILL,
                match args {
                    [START] => !same,
                    [WEAPON_CHARGE] => same && self.phase == START && learned(r, LATENT_DRAGON),
                    [WEAPON_SWEEP] => same && self.phase == WEAPON_CHARGE && learned(r, LATENT_DRAGON),
                    [WEAPON_THROW, n] => {
                        same && match self.phase {
                            START => *n == 0,
                            WEAPON_CHARGE => (0..100).contains(n),
                            WEAPON_SWEEP => *n == 100,
                            _ => false,
                        }
                    }
                    _ => false,
                },
            ),
            Some(State::GaleSmash) => (
                skill_id::GALE_SMASH,
                match args {
                    [START] => !same,
                    [GALE_FINISH] => same && self.phase == START,
                    _ => false,
                },
            ),
            Some(State::AtomicSmash) => (ATOMIC, !same && args.is_empty()),
            Some(State::CuttingDarkness) => (skill_id::CUT, self.magic.accepts_cut(same, args)),
            Some(State::ThrowTalisman) => {
                let &[id @ skill_id::NIRVANA_KILL..=skill_id::THUNDERBOLT_TALISMAN, phase] = args else {
                    anyhow::bail!("invalid priest talisman")
                };
                (
                    id,
                    match phase {
                        START => !same,
                        TALISMAN_THROW => same && self.skill == id && self.phase == START,
                        _ => false,
                    },
                )
            }
            _ => return Ok(()),
        };
        ensure!(
            ok && learned(r, id) && (r.resources.motions.isCarryWeapon() || !WEAPON_SKILLS.contains(&id)),
            "invalid priest skill transition {id} {args:?}"
        );
        Ok(())
    }
}
