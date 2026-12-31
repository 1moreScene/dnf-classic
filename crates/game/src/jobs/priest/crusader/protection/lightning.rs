//! 5E0790、5E0880 的两种触发共用 5E0480。预警由持有者控制席创建，24012 仍走物件工厂。
use crate::global::attack::GetAttackType;
use crate::global::object::{GetDirection, IsMyControlObject};
use crate::global::skill::{GetIntData, GetLevelData, GetPower};
use super::*;
use crate::{action::Key, jobs::player::PlayerCharacter, random::room_random, skill::CNRDSkill};
use dnf_protocol::peer::{StationaryObjectPacket, WarningData, passive_network};

#[derive(Clone, Copy)]
struct Profile {
    chance: i32,
    speed: i32,
    damage: i32,
    status: [f32; 4],
}

#[derive(Clone)]
pub(super) struct Revenge {
    profiles: [Profile; 2],
    interval: i32,
    last: Option<i32>,
}

pub(super) struct Bolt {
    profile: Profile,
    position: [i32; 3],
    owner: Id,
    right: bool,
    time: i32,
}

impl Revenge {
    /// 7759C1…775E7E 两组 L 的首列用 562760，感电四项不走固定攻击力换算。
    pub(super) fn read(s: &CNRDSkill, m: &mut SkillModifierChain) -> Self {
        let profiles = [0, 1].map(|i| {
            let col = 3 + 5 * i;
            let probability = GetIntData(s, i + 2, Some(m)) as f32 * 0.1;
            Profile {
                chance: truncate_i32(f64::from(probability) * 10.),
                speed: GetIntData(s, i + 4, Some(m)),
                damage: GetPower(s, col, Some(m)),
                status: [
                    GetLevelData(s, col + 1, s.level, Some(m)) as f32 * 0.1,
                    GetLevelData(s, col + 2, s.level, Some(m)) as f32,
                    GetLevelData(s, col + 3, s.level, Some(m)) as f32,
                    GetLevelData(s, col + 4, s.level, Some(m)) as f32,
                ],
            }
        });
        Self {
            profiles,
            interval: GetIntData(s, 6, Some(m)),
            last: None,
        }
    }

    /// 5E0490 仅主动攻击受上次成功时间限制，概率仍按每次 13h 的共同种子抽取。
    fn select(&mut self, outgoing: bool, now: i32, roll: u32) -> Option<Profile> {
        if outgoing
            && self
                .last
                .is_some_and(|t| now.wrapping_sub(t) < self.interval)
        {
            return None;
        }
        let profile = self.profiles[usize::from(outgoing)];
        if (roll % 1000) as i32 >= profile.chance {
            return None;
        }
        if outgoing {
            self.last = Some(now);
        }
        Some(profile)
    }
}

impl Profile {
    /// 5E04F2、6BF0E0 的首字节选零，后四项均原样复制浮点位型。
    fn additional(self) -> Vec<u8> {
        std::iter::once(0)
            .chain(self.status.into_iter().flat_map(f32::to_le_bytes))
            .collect()
    }
}

impl Bolt {
    /// 5E06C6 固定模式一。标记贴地，子物件保留 4FAA40 传入的三维坐标和持有者朝向。
    pub(super) fn install(
        self,
        world: &mut ObjectWorld,
        res: &Resources,
        peer: Option<Id>,
    ) -> Result<()> {
        let [x, y, _] = self.position;
        res.warning.install_directed(
            world,
            Some(self.owner),
            Some(Key::Character(self.owner)),
            [x, y],
            self.position,
            self.right,
            res.bolt.clone(),
            None,
            self.profile.damage,
            self.profile.additional(),
            self.time,
            peer,
            u8::from(self.right),
            self.profile.speed,
        )?;
        Ok(())
    }
}

impl CharacterRuntime {
    /// 无附加时跳过命中种子和附加的二次防御查询。
    pub(crate) fn has_revenge(&self) -> bool {
        self.common_skills
            .protection(|p| p.revenge.as_ref())
            .is_some()
    }

    /// 5E0880 排除 STUCK、非魔法、无反应攻击与不可受击目标，目标位置取实际所有者。
    pub(crate) fn counter_lightning(
        &mut self,
        attack: &AttackInfo,
        position: [i32; 3],
        seed: u32,
    ) -> Result<()> {
        if GetAttackType(attack) == 1
            && attack.can_counter_attack()
            && self.has_revenge()
            && self.hit_damage_type() != 2
        {
            self.trigger_lightning(false, position, seed)?;
        }
        Ok(())
    }

    /// 93F9D0 两个调用点使用相邻索引。旁观席只更新持有者的附层和音效。
    pub(crate) fn trigger_lightning(
        &mut self,
        outgoing: bool,
        position: [i32; 3],
        seed: u32,
    ) -> Result<()> {
        self.roll_lightning(
            outgoing,
            position,
            room_random(seed, 0x18ca6a + u32::from(outgoing), 0),
        )
    }

    /// 75FF88 的分摊回调已有单独的随机值，直接进入 5E0480。
    pub(super) fn roll_lightning(
        &mut self,
        outgoing: bool,
        position: [i32; 3],
        roll: u32,
    ) -> Result<()> {
        if !self.has_revenge() {
            return Ok(());
        }
        let now = self.resources.now_ms;
        let state = &mut self.common_skills.priest_protection;
        let current = state.current.as_mut().unwrap();
        let effect = &mut current.revenge.as_mut().unwrap().effect;
        let Some(profile) = effect.select(outgoing, now, roll) else {
            return Ok(());
        };
        if self.controlling
            && let Some(owner) = self.network_identity
        {
            current.peer.bolts.push(Bolt {
                profile,
                position,
                owner,
                right: GetDirection(&self.resources) == MovementDirection::Right,
                time: now,
            });
        }
        if let Some(res) = state.resources.as_deref() {
            current.layers.revenge_hit(res, now)?;
        }
        self.resources.play("ROL_DEFENCE");
        Ok(())
    }
}

impl PlayerCharacter {
    /// 94500B 依据持有者的附加快照验证 48012 的完整 41 字节，后继继续由 receive_source_warning_child 配对。
    pub fn receive_revenge_warning(
        &mut self,
        p: StationaryObjectPacket<41>,
        seat: u8,
    ) -> Result<bool> {
        let r = &mut self.runtime;
        let Some(owner) = r.network_identity else {
            return Ok(false);
        };
        if IsMyControlObject(r)
            || p.owner != Some(owner)
            || p.index != 48012
            || p.parameter != 1
            || !p.direction.horizontal()
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || owner == p.identity
            || p.position[2] != 0
            || self
                .objects
                .instances
                .iter()
                .any(|o| o.peer_id == Some(p.identity))
            || !r.has_revenge()
        {
            return Ok(false);
        }
        let s = &mut r.common_skills.priest_protection;
        let Some(res) = s.resources.as_deref() else {
            return Ok(false);
        };
        let current = s.current.as_mut().unwrap();
        let profiles = current.revenge.as_ref().unwrap().effect.profiles;
        let position = [
            p.position[0],
            p.position[1],
            i16::from_le_bytes(p.data[10..12].try_into()?),
        ];
        let Some(profile) = profiles.into_iter().find(|v| {
            let Ok(speed) = v.speed.try_into() else {
                return false;
            };
            let header = WarningData {
                index: 24012,
                level: v.damage,
                position,
                direction: p.direction as u8,
                speed,
            };
            header.with_additional_data(None, &v.additional()) == p.data
        }) else {
            return Ok(false);
        };
        if !current.peer.received.insert(p.identity) {
            return Ok(false);
        }
        Bolt {
            profile,
            position: position.map(i32::from),
            owner,
            right: p.direction.initial_right(),
            time: r.resources.now_ms,
        }
        .install(&mut self.objects, res, Some(p.identity))?;
        Ok(true)
    }
}
