//! 707800 由控制方整轮抽样。708B02 同步序号，不同步另一份命中或弹种。
use super::*;
use crate::global::object::IsMyControlObject;
use crate::global::skill::{GetIntData, GetLevelData, GetSkill, GetSkillLevel};
use crate::jobs::player::PlayerCharacter;
use dnf_protocol::{nudp::PeerMessage, peer::SkillEffectPacket};

pub(in crate::jobs) use crate::jobs::constants::gunner::ADVANCED_BULLET as ADVANCED;

#[derive(Default)]
pub(super) struct Volley {
    limit: i32,
    received: bool,
    notification: Option<PeerMessage>,
    selected: Vec<u8>,
}

impl Volley {
    /// 比对已收到但尚未到达枪口闪光时刻的追加序号。
    pub(super) fn includes(&self, number: i32) -> bool {
        u8::try_from(number).is_ok_and(|n| self.selected.binary_search(&n).is_ok())
    }

    /// 7162F4、717358 在首次拔枪前清空旧的序号。未学、观察端以及其他射击技能不抽样。
    pub(super) fn begin(
        &mut self,
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
        limit: i32,
    ) -> Result<()> {
        self.selected.clear();
        self.notification = None;
        self.received = false;
        self.limit = limit;
        let Some(s) = GetSkill(&r.skills, ADVANCED).filter(|s| s.level > 0) else {
            return Ok(());
        };
        if !IsMyControlObject(r) {
            return Ok(());
        }
        let chance = GetLevelData(s, 1, s.level, Some(modifier));
        for shot in 1..=limit {
            if ((r.damage.random_value() % 1000) as i32) < chance {
                self.selected.push(shot.try_into()?);
            }
        }
        if !self.selected.is_empty()
            && let Some(identity) = r.network_identity
        {
            let packet = SkillEffectPacket {
                identity,
                skill: ADVANCED as u8,
                data: [],
            };
            self.notification = Some(packet.shot_numbers(&self.selected)?);
        }
        Ok(())
    }

    /// 71BD33 和 71C529 先移除命中的序号。地面除以攻速，跳射直接使用本枪型静态列。
    pub(super) fn delay(
        &mut self,
        number: i32,
        jump: bool,
        kind: GunnerWeapon,
        r: &CharacterRuntime,
        modifier: &mut SkillModifierChain,
    ) -> Option<i32> {
        let index = self
            .selected
            .binary_search(&u8::try_from(number).ok()?)
            .ok()?;
        self.selected.remove(index);
        let skill = GetSkill(&r.skills, ADVANCED)?;
        let ms = GetIntData(skill, i32::from(kind), Some(modifier));
        Some(if jump {
            ms
        } else {
            ms.wrapping_mul(1000) / r.resources.attributes.attack_speed
        })
    }
}

impl PlayerCharacter {
    /// 707800 在拔枪入口产生 1A，紧随本次 05 送出，不能排到 APC 的命中子对象之后。
    pub(crate) fn take_advanced_shots(&mut self) -> Option<PeerMessage> {
        self.profession.gunner_mut()?.volley.notification.take()
    }

    /// 708B02 只在本轮射击内接受一次控制方发来的递增序号，额外弹体仍由 15 创建。
    pub fn receive_advanced_bullet(&mut self, shots: &[u8]) -> bool {
        self.profession.gunner_mut()
            .is_some_and(|g| g.receive_advanced_bullet(&self.runtime, shots))
    }
}

impl Gunner {
    /// 708B02 拔枪或开火阶段核对原整轮序号，拒绝保留本次资格。
    fn receive_advanced_bullet(&mut self, r: &CharacterRuntime, shots: &[u8]) -> bool {
        if self.female
            || IsMyControlObject(r)
            || GetSkillLevel(&r.skills, ADVANCED) <= 0
            || !matches!(
                self.current,
                Stage::Drawing { skill: None }
                    | Stage::JumpDrawing
                    | Stage::Firing(Shot { skill: None, .. })
            )
            || shots.is_empty()
            || shots[0] == 0
            || !shots.windows(2).all(|s| s[0] < s[1])
            || shots.iter().any(|&n| i32::from(n) > self.volley.limit)
            || !self.volley.selected.is_empty()
            || self.volley.received
        {
            return false;
        }
        self.volley.received = true;
        self.volley.selected.extend_from_slice(shots);
        true
    }
}
