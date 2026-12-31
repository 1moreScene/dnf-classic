//! 公共施法前后的准备、追加阶段和收尾。
use crate::character::casting::args::{CAST, CASTING, FIXED, NORMAL, PREPARING};
use crate::character::state::CastingStyle;
use crate::jobs::constants::swordman as skill_id;
use super::*;
use crate::character::casting::{Casting, PreparedCast};

impl Techniques {
    /// 78873B..7887C7 只处理普通施法。波动爆发覆盖两段，死亡墓碑和不动明王阵只覆盖出手段。
    /// 本地和接收端在进入动作与逐帧更新时共用，7932A4、793321 在离开时撤销技能覆盖。
    pub(crate) fn advance_cast_armor(&mut self, r: &mut CharacterRuntime) -> Result<()> {
        use crate::character::state::CastingPhase;
        if GetState(&r.action) == Action::Casting
            && !r.hp.dead
            && let Some(cast) = r.casting
            && cast.item_style == CastingStyle::Normal
            && (cast.skill == skill_id::RELEASE_WAVE || (matches!(cast.skill, skill_id::TOMBSTONE_RAIN | skill_id::WAVE_SPIN_AREA) && cast.phase == CastingPhase::Casting))
        {
            SetCustomDamageType(&mut r.resources.motions, Some(1), r.resources.now_ms)?;
            self.armored = true;
        }
        Ok(())
    }

    /// 78CE73、78DCFD 核对本次角色的实际学习、投掷动作和速度。额外约束由各转职自己解释。
    pub(in crate::jobs) fn resolve_cast(
        &self, r: &CharacterRuntime, args: &[i32], modifier: &mut SkillModifierChain,
    ) -> Result<PreparedCast> {
        let id = Casting::skill_id(r, args)?;
        let mut v = Values { skills: &r.skills, modifier };
        ensure!(self.loaded.contains(&id) && v.rank(id) > 0, "unavailable swordman cast");
        match id {
            skill_id::GHOST_STEP | skill_id::DARK_MOON | skill_id::TOMBSTONE_RAIN | skill_id::EPIDEMIC_RASA | skill_id::KALLA | skill_id::KEIGA => {
                ensure!(args == [CASTING] || args == ghost::arguments(id, &mut v), "invalid ghost cast");
            }
            asura::WAVE_MARK => {
                let skill = &v.skills.skills[&id];
                ensure!(!r.hp.dead && !r.common_skills.active(id) && (args == [CASTING] ||
                    args == Casting::arguments(id, GetCastTime(skill, v.modifier), v.fixed(id, 0), 1)),
                    "invalid wave mark");
            }
            skill_id::WAVE_SPIN_AREA => {
                ensure!(args == [CASTING] || args == Self::spin_arguments(&mut v, &r.resources)?,
                    "bad wave spin parameters");
                ensure!(!r.controlling || r.common_skills.wave_mark_count() > 0, "no wave marks");
            }
            skill_id::SACRIFICE => return self.resolve_sacrifice(r, args, modifier),
            skill_id::BLOOD_BLAST | skill_id::DIE_HARD | skill_id::FRENZY | skill_id::HELLBENTER => self.validate_blood_cast(r, args, modifier, id)?,
            skill_id::KHAZAN | skill_id::RELEASE_WAVE | skill_id::SAYA | skill_id::BREMEN => {
                let (motion, rate, prepare) = if id == skill_id::RELEASE_WAVE {
                    (1, CAST, 0)
                } else {
                    (0, FIXED, GetCastTime(&v.skills.skills[&id], v.modifier))
                };
                ensure!(args == [CASTING] || args == [PREPARING, NORMAL, id, prepare, v.fixed(id, 0), motion, CAST, rate],
                    "invalid swordman cast parameters");
            }
            _ => anyhow::bail!("unknown swordman cast"),
        }
        Ok(Casting::resolve_job(r, args)?.into())
    }

    /// 79E49E、79E78B 按预检结果进入职业动作。扣血仍在主体动作开始前执行。
    pub(crate) fn enter_cast(&mut self, r: &mut CharacterRuntime, fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain, request: &StateRequest, prepared: PreparedCast) -> Result<()> {
        use crate::character::state::CastingPhase;
        let id = prepared.cast.skill;
        match id {
            skill_id::SACRIFICE => return self.enter_sacrifice(r, fx, modifier, request, prepared),
            skill_id::BLOOD_BLAST | skill_id::DIE_HARD | skill_id::FRENZY | skill_id::HELLBENTER => return self.enter_blood_cast(r, fx, modifier, request, prepared.cast),
            _ => {}
        }
        let cast = prepared.cast.apply(r, ActionEntryRequest::from(request))?;
        match id {
            skill_id::GHOST_STEP | skill_id::DARK_MOON | skill_id::TOMBSTONE_RAIN | skill_id::EPIDEMIC_RASA | skill_id::KALLA | skill_id::KEIGA => return self.enter_ghost_cast(r, fx, modifier, cast),
            asura::WAVE_MARK => return self.enter_wave_mark(r, fx, modifier, cast, request),
            skill_id::WAVE_SPIN_AREA => return self.enter_wave_spin(r, fx, modifier, cast),
            _ => {}
        }
        if cast.phase == CastingPhase::Preparing {
            self.cast_received = false;
            if id == skill_id::RELEASE_WAVE {
                if let Some(cast) = &mut r.casting {
                    cast.hide_gauge();
                }
                self.attach(&r.resources, fx, "releasewave1", 1, [0; 2])?;
                self.attach(&r.resources, fx, "releasewave2", -1, [0; 2])?;
                self.pending = Some(20018);
            }
        } else if id != skill_id::RELEASE_WAVE {
            let (sound, object) = if id == skill_id::KHAZAN {
                ("SM_GHOST_KAZHAN", 20011)
            } else if id == skill_id::SAYA {
                ("SM_GHOST_SAYA", 20012)
            } else {
                ("SM_GHOST_BREMEN", 20013)
            };
            self.remember_drive(id);
            r.resources.play(sound);
            self.pending = Some(object);
        }
        Ok(())
    }

    /// 7818D6、78142C 在公共状态 8 读取本段的主体和攻击。空连斩保留空中攻击的公共物理。
    pub(crate) fn prepare(
        &mut self,
        r: &mut CharacterRuntime,
        state: Action,
        args: &[i32],
        attack: SwordmanAttackState,
        kind: SwordmanWeapon,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        let res = &mut r.resources;
        let ordinary = state == Action::NormalAttack && attack == SwordmanAttackState::Normal
            && matches!(args, [_] | [_, _]);
        self.frenzy_combo = ordinary
            && r.common_skills.active(skill_id::FRENZY) && self.loaded.contains(&skill_id::FRENZY);
        self.eye.combo = ordinary
            && r.common_skills.active(skill_id::WAVE_EYE) && self.loaded.contains(&skill_id::WAVE_EYE);
        if self.eye.combo {
            let n = usize::try_from(args[0])?;
            ensure!(n < 3, "invalid wave eye attack index");
            self.eye.emitted = false;
            self.frenzy_combo = false;
            res.attack_motion = Some((ActionMotion::NormalAttack, 91+n, Some(self.attacks[&(63+n)])));
        }
        if self.frenzy_combo {
            let n = usize::try_from(args[0])?;
            ensure!(n < 4, "invalid frenzy attack index");
            res.attack_motion = Some((ActionMotion::NormalAttack, 57+n, Some(self.attacks[&(49+n)])));
        }
        if state == Action::NormalAttack
            && attack == SwordmanAttackState::WeaponCombo
            && let [n, _] = args
        {
            let &(motion, index) = COMBO
                .get(kind.index())
                .and_then(|t| t.get(*n as usize))
                .context("invalid weapon combo")?;
            let handle = *self
                .attacks
                .get(&index)
                .context("weapon combo not learned")?;
            res.attack_motion = Some((ActionMotion::NormalAttack, motion, Some(handle)));
        }
        if state == Action::JumpAttack
            && let [AIR_CHAIN_SLASH, n] = args
        {
            ensure!(
                (0..=1).contains(n) && self.loaded.contains(&AIR_CHAIN_SLASH),
                "invalid aerial slash"
            );
            // 79CB8A 未开启太刀精通时直接跳到公共挥动声，不切换主体。
            self.katana = Values {
                skills: &r.skills,
                modifier,
            }
            .unlocked(kind, &[(Katana, 1)]);
            self.airborne = self.katana.then_some(*n);
            if self.katana {
                res.attack_motion = Some((ActionMotion::JumpAttack, 23 + *n as usize, None));
            }
        } else if state != Action::Jump {
            self.airborne = None;
            self.katana = false;
        }
        Ok(())
    }

    /// 79D2BA 与 79CB03 覆盖公共入口安装好的 ATK，不改注册表。
    pub(crate) fn after_common(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        kind: SwordmanWeapon,
        attack: SwordmanAttackState,
        request: &StateRequest,
    ) -> Result<()> {
        if GetState(&r.action) == Action::NormalAttack {
            r.next_attack_override = self.combo.enter(attack, r.action.getAttackIndex());
        }
        let res = &mut r.resources;
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        if GetState(&r.action) == Action::JumpAttack {
            self.landing = Default::default();
            let back_step = request.arguments.as_slice() == [skill_id::BACKSTEP_CUTTER];
            if back_step { r.action.current_attack_skill=skill_id::BACKSTEP_CUTTER; }
            if (back_step || request.arguments.is_empty()) && let Some((power,lift,push)) = Self::blunt(kind,&mut v,back_step) {
                self.landing.power = Some(power);
                let info = &mut res.motions.attack;
                info.bounce = 1;
                SetCurrentAttacknUpForce(info, lift);
                SetCurrentAttacknBackForce(info, push);
            }
        }
        // 79C7DB 在新一轮起跳清零，79CAFD 让太刀首击也能使用普通刀光。
        if GetState(&r.action) == Action::Jump && r.action.jump_attack_count <= 0 {
            self.normal_jump_effect = false;
        }
        if GetState(&r.action) == Action::JumpAttack && self.loaded.contains(&AIR_CHAIN_SLASH) {
            self.normal_jump_effect |= kind == Katana;
            // 79CADE、79CED8 在进入时重设附加动画比例。
            let scale = match kind {
                ShortSword => 0.8,
                GreatSword => 1.,
                _ => 0.9,
            };
            for e in &mut fx.animations[self.jump_layers.clone()] {
                e.scale = scale;
            }
        }
        if GetState(&r.action) == Action::NormalAttack && self.eye.combo {
            let n = r.action.getAttackIndex();
            self.attach(res, fx, &format!("waveeye/attack{}", n + 1), 1, [0; 2])?;
            SetCurrentAttackBonusRate(&mut res.motions.attack, v.percent(skill_id::WAVE_EYE, 2 + n) - 100);
        } else if GetState(&r.action) == Action::NormalAttack && self.frenzy_combo {
            let n=r.action.getAttackIndex()+1;
            for (i,layer) in [-2,-1,1,2].into_iter().enumerate() {
                self.attach(res,fx,&format!("frenzy/sword{n}-{}",i+1),layer,[0;2])?;
            }
            let info = &mut res.motions.attack;
            info.damage_bonus =
                (GetCurrentAttackBonusRate(info) + 100) * v.fixed(skill_id::FRENZY, 2) / 100 - 100;
            info.damage *= v.fixed(skill_id::FRENZY, 3) as f32 * 0.01;
        } else if GetState(&r.action) == Action::NormalAttack
            && attack == SwordmanAttackState::WeaponCombo
            && let [n, _] = request.arguments.as_slice()
        {
            r.action.current_attack_skill = attack.native_code();
            let table = COMBO[kind.index()];
            if *n as usize + 1 == table.len() {
                let (name, layer) = match kind {
                    ShortSword => ("short", 1),
                    Katana => ("blade", 1),
                    Blunt => ("blunt", 1),
                    GreatSword => ("heavy", -1),
                    LightSword => ("light", 4),
                    _ => unreachable!(),
                };
                self.attach(res, fx, &format!("weaponcombo/{name}"), layer, [0; 2])?;
                if kind == GreatSword && v.fixed(skill_id::WEAPON_COMBO, 0) == 1 {
                    self.armored = true;
                    SetCustomDamageType(&mut res.motions, Some(1), res.now_ms)?;
                }
            }
            if kind == LightSword {
                for i in 1..=6 {
                    self.attach(
                        res,
                        fx,
                        &format!("weaponcombo/light{}-{i}", n + 1),
                        if i <= 3 { i - 4 } else { i - 3 },
                        [0; 2],
                    )?;
                }
            }
        } else if GetState(&r.action) == Action::JumpAttack
            && let [AIR_CHAIN_SLASH, n] = request.arguments.as_slice()
        {
            r.action.current_attack_skill = AIR_CHAIN_SLASH;
            SetCurrentAttackBonusRate(&mut res.motions.attack, v.percent(AIR_CHAIN_SLASH, 0) - 100);
            if self.katana {
                res.motions.attack.damage_bonus += v.percent(skill_id::BLADE_MASTERY, 3) - 100;
                for (suffix, layer) in [("under", -1), ("upper", 1)] {
                    self.attach(
                        res,
                        fx,
                        &format!(
                            "jumpattackmulti/jumpchainattackslash{}_katana_{suffix}",
                            n + 1
                        ),
                        layer,
                        [0; 2],
                    )?;
                }
            }
        }
        Ok(())
    }
}
