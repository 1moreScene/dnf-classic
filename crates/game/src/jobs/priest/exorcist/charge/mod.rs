//! 759F78、75A1EF、769625 的三条潜龙分支。只从 1Ah 或后续 05h 参数决定释放强度。
use crate::jobs::constants::priest as skill_id;
use crate::global::animation::GetCurrentFrameIndex;
use crate::global::attack::{GetCurrentAttackBonusRate, SetCurrentAttackBonusRate, SetCustomDamageType};
use crate::global::object::{GetState, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData};
use crate::global::state::AddSetStatePacketActiveObject;
use super::physical::mix;
use super::*;
use crate::{character::input::LogicalKey, passive_object::ObjectDefinition};
use std::sync::Arc;

pub(super) struct Dragon {
    pub(super) waves: BTreeMap<u16, Arc<ObjectDefinition>>,
    pub(super) source: i32,
    start: Option<i32>,
    limit: i32,
    result: Option<i32>,
    full: bool,
    armor: bool,
    fired: u8,
}

impl Dragon {
    /// 普攻冲击、空斩剑气和地震三种 OBJ 独立登记，不能从同一命中复制。
    pub(super) fn load(a: &Archive) -> Result<Self> {
        let mut waves = BTreeMap::new();
        for index in 24016..=24018 {
            waves.insert(index, Arc::new(ObjectDefinition::load(a, index.into())?));
        }
        Ok(Self {
            waves,
            source: 0,
            start: None,
            limit: 0,
            result: None,
            full: false,
            armor: false,
            fired: 0,
        })
    }

    /// 75A019 等以角色状态计时器记录起蓄时刻，命中停顿由公共时钟抵消。
    fn elapsed(&self, r: &CharacterRuntime) -> i32 {
        self.start.map_or(0, |s| {
            ChargeTime::elapsed(&r.resources).wrapping_sub(s).max(0)
        })
    }

    /// 只有学过潜龙才把空斩打和巨旋风的按钮显示为可持续按住。
    pub(super) fn hold(&self, r: &CharacterRuntime, id: i32) -> Option<SkillHold> {
        if !matches!(id, skill_id::ANTIAIR_UPPER | skill_id::THROW_WEAPON_SKILL) || !learned(r, skill_id::LATENT_DRAGON) {
            return None;
        }
        if self.source == id && self.result.is_none() {
            Some(SkillHold::active(self.elapsed(r), self.limit))
        } else {
            Some(SkillHold::default())
        }
    }

    /// 774F69、76C990、7700EA 分别读取 S0、S4、S10，不重复除以武器攻速。
    fn begin(
        &mut self,
        r: &CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        id: i32,
    ) -> Result<()> {
        let col = match id {
            skill_id::LATENT_DRAGON => 0,
            skill_id::ANTIAIR_UPPER => 4,
            skill_id::THROW_WEAPON_SKILL => 10,
            _ => anyhow::bail!("invalid charge skill"),
        };
        self.limit = GetIntData(&r.skills.skills[&super::LATENT_DRAGON], col, Some(&mut env.modifier));
        ChargeTime::fixed(self.limit)?;
        self.source = id;
        self.result = None;
        self.full = false;
        self.start = None;
        self.fired = 0;
        Ok(())
    }

    /// 761128 仅满蓄普攻和巨旋风使用角色覆盖，空斩打按自身 CHR 帧处理。
    fn armor(&mut self, r: &mut CharacterRuntime, on: bool) -> Result<()> {
        if self.armor != on {
            SetCustomDamageType(
                &mut r.resources.motions,
                on.then_some(1),
                r.resources.now_ms,
            )?;
            self.armor = on;
        }
        Ok(())
    }

    /// 75A117、75A38C、769683 均为超过 S15 后强制松手，满蓄本身只发一次提示。
    fn release(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        down: bool,
    ) -> Option<i32> {
        if !IsMyControlObject(r) {
            return None;
        }
        let elapsed = self.elapsed(r);
        let grace = GetIntData(&r.skills.skills[&super::LATENT_DRAGON], 15, Some(&mut env.modifier));
        if elapsed >= self.limit && !self.full {
            self.full = true;
            r.resources.play("JAM_GET_02");
        }
        if down && elapsed - self.limit <= grace {
            return None;
        }
        Some(((i64::from(elapsed) * 100 / i64::from(self.limit)).min(100)) as i32)
    }
}

impl Exorcist {
    /// 761ECA 在普攻末击的命中帧使用 1A 确认的满蓄标志，声音与冲击波共用。
    pub(in crate::jobs) fn normal_full(&self) -> bool {
        self.dragon.source == skill_id::LATENT_DRAGON && self.dragon.result == Some(100)
    }
    /// 761056、761162 在相应动作中只消费一次蓄力百分比，恢复至下一帧后才允许命中。
    pub(super) fn resolve_charge(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        id: i32,
        pct: i32,
    ) -> Result<bool> {
        let valid = match id {
            skill_id::ANTIAIR_UPPER => GetState(&r.action) == state(State::AntiairUpper),
            skill_id::LATENT_DRAGON => {
                GetState(&r.action) == CharacterState::NormalAttack
                    && r.action.getAttackIndex() == 2
                    && super::super::exorcist_mastery::force_active(r)
            }
            _ => false,
        };
        if !valid || !learned(r, skill_id::LATENT_DRAGON) || !(0..=100).contains(&pct) || self.dragon.result.is_some() {
            return Ok(false);
        }
        if self.dragon.source == 0 {
            self.dragon.begin(r, env, id)?;
        }
        if self.dragon.source != id {
            return Ok(false);
        }
        let now = r.resources.now_ms;
        let s = &r.skills.skills[&super::LATENT_DRAGON];
        let bonus = GetIntData(s, if id == skill_id::ANTIAIR_UPPER { 5 } else { 1 }, Some(&mut env.modifier));
        let motions = &mut r.resources.motions;
        motions.seek_frame(if id == skill_id::ANTIAIR_UPPER { 2 } else { 1 }, now)?;
        motions.set_paused(false, now)?;
        let attack = &mut motions.attack;
        attack.damage_bonus =
            (100 + GetCurrentAttackBonusRate(attack)) * mix(100, 100 + bonus, pct, 100) / 100 - 100;
        if id == skill_id::ANTIAIR_UPPER {
            attack.lift_up += mix(0, GetIntData(s, 6, Some(&mut env.modifier)), pct, 100);
        } else if pct == 100 {
            self.dragon.armor(r, true)?;
        }
        self.dragon.result = Some(pct);
        Ok(true)
    }

    /// 75A005、75A261 在进入下一个动作帧时回到待机帧。副本保持到 1Ah 到达。
    pub(super) fn advance_dragon(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        w: &mut ObjectWorld,
        held: &BTreeSet<i32>,
        weapon: PriestWeapon,
    ) -> Result<()> {
        if !learned(r, skill_id::LATENT_DRAGON) {
            return Ok(());
        }
        let id = if GetState(&r.action) == state(State::AntiairUpper) {
            skill_id::ANTIAIR_UPPER
        } else if GetState(&r.action) == CharacterState::NormalAttack
            && r.action.getAttackIndex() == 2
            && super::super::exorcist_mastery::force_active(r)
        {
            skill_id::LATENT_DRAGON
        } else {
            return Ok(());
        };
        if self.dragon.source == 0 {
            self.dragon.begin(r, env, id)?;
        }
        let Some(body) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        let frame = i32::from(id == skill_id::ANTIAIR_UPPER);
        if let Some(pct) = self.dragon.result {
            if pct == 100 {
                if GetCurrentFrameIndex(&body) >= 3 && self.dragon.fired == 0 {
                    self.dragon.fired = 1;
                    if IsMyControlObject(r) {
                        self.wave(r, env, w, if id == skill_id::ANTIAIR_UPPER { 24017 } else { 24016 }, weapon)?;
                    }
                    if id == skill_id::ANTIAIR_UPPER {
                        r.resources.play("AUPPER_SWING_2");
                    }
                }
                if id == skill_id::ANTIAIR_UPPER && GetCurrentFrameIndex(&body) >= 5 && self.dragon.fired == 1 {
                    self.dragon.fired = 2;
                    if IsMyControlObject(r) {
                        self.wave(r, env, w, 24018, weapon)?;
                    }
                }
            }
            return Ok(());
        }
        if self.dragon.start.is_none() {
            if GetCurrentFrameIndex(&body) <= frame {
                return Ok(());
            }
            let now = r.resources.now_ms;
            r.resources.motions.seek_frame(frame, now)?;
            r.resources.motions.set_paused(true, now)?;
            self.dragon.start = Some(ChargeTime::elapsed(&r.resources));
            r.resources.play("JAM_GET_01");
        }
        let down = if id == skill_id::LATENT_DRAGON {
            held.contains(&(LogicalKey::Attack as i32))
        } else {
            self.keys.isDownSkillLastKey(&env.bindings, held, &r.resources)
        };
        if let Some(pct) = self.dragon.release(r, env, down)
            && self.resolve_charge(r, env, id, pct)?
        {
            self.notice(r, id, [pct as u8]);
        }
        Ok(())
    }

    /// 770050 起手、蓄气、横扫、投掷。横扫没有第二次消耗，蓄满另取 S11 提高挥动攻击。
    pub(super) fn throw_enter(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        args: &[i32],
    ) -> Result<()> {
        let charged = learned(r, skill_id::LATENT_DRAGON);
        match self.phase {
            START => {
                self.time = 0;
                if charged {
                    self.dragon.begin(r, env, skill_id::THROW_WEAPON_SKILL)?;
                }
            }
            WEAPON_CHARGE => {
                ensure!(charged, "charge without latent dragon");
                self.dragon.start = Some(0);
                r.resources.play("JAM_GET_01");
            }
            WEAPON_SWEEP | WEAPON_THROW => {
                self.time = if self.phase == WEAPON_SWEEP { 100 } else { args[1] };
                ensure!(charged || self.time == 0, "unlearned charge");
                self.dragon.result = Some(self.time);
                if self.time == 100 {
                    self.dragon.armor(r, true)?;
                }
                let m = &mut env.modifier;
                let add = if charged {
                    GetIntData(&r.skills.skills[&super::LATENT_DRAGON], 11, Some(m))
                } else {
                    0
                };
                let raw = GetAttackBonusRate(&r.skills.skills[&crate::jobs::priest::THROW_WEAPON_SKILL], 0, Some(m));
                SetCurrentAttackBonusRate(
                    &mut r.resources.motions.attack,
                    raw * mix(100, 100 + add, self.time, 100) / 100 - 100,
                );
                r.resources.play(if self.phase == WEAPON_SWEEP {
                    "WIND_SPIN"
                } else {
                    "PR_CIRCLE"
                });
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    /// 76953A 仅在起手结束仍按住发动键时转蓄气，满蓄先横扫一轮再投出 24014。
    pub(super) fn advance_throw(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        w: &mut ObjectWorld,
        held: &BTreeSet<i32>,
        frame: i32,
        finished: bool,
    ) -> Result<()> {
        let down = self.keys.isDownSkillLastKey(&env.bindings, held, &r.resources);
        if self.phase == WEAPON_THROW && frame >= 3 && !self.emitted {
            self.emitted = true;
            self.projectile(r, env, w)?;
            r.resources.play("WIND_THROW");
        }
        if !IsMyControlObject(r) {
            return Ok(());
        }
        let next = match self.phase {
            START if finished => {
                if learned(r, skill_id::LATENT_DRAGON) && down {
                    vec![WEAPON_CHARGE]
                } else {
                    vec![WEAPON_THROW, 0]
                }
            }
            WEAPON_CHARGE => match self.dragon.release(r, env, down) {
                Some(100) => vec![WEAPON_SWEEP],
                Some(n) => vec![WEAPON_THROW, n],
                None => return Ok(()),
            },
            WEAPON_SWEEP if finished => vec![WEAPON_THROW, 100],
            WEAPON_THROW if finished => {
                stand(r);
                return Ok(());
            }
            _ => return Ok(()),
        };
        AddSetStatePacketActiveObject(&mut r.queue, GetState(&r.action), next, 0, true);
        Ok(())
    }

    /// 同一职业状态内部的巨旋风阶段不丢失发动键和满蓄结果，其他退出清掉本次暂停和覆盖。
    pub(super) fn exit_dragon(
        &mut self,
        r: &mut CharacterRuntime,
        next: CharacterState,
    ) -> Result<()> {
        if self.dragon.source != 0
            && (GetState(&r.action) != state(State::ThrowWeapon) || next != GetState(&r.action))
        {
            if self.dragon.start.is_some() && self.dragon.result.is_none() {
                r.resources.motions.set_paused(false, r.resources.now_ms)?;
            }
            self.dragon.armor(r, false)?;
            self.dragon.source = 0;
            self.dragon.start = None;
            self.dragon.result = None;
        }
        Ok(())
    }
}
