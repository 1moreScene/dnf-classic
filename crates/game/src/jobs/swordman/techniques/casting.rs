//! 公共施法前后的准备、追加阶段和收尾。
use super::*;

impl Techniques {
    /// 78873B..7887C7 只处理普通施法。波动爆发覆盖两段，死亡墓碑和不动明王阵只覆盖出手段。
    /// 本地和接收端在进入动作与逐帧更新时共用，7932A4、793321 在离开时撤销技能覆盖。
    pub(crate) fn advance_cast_armor(&mut self, r: &mut CharacterRuntime) -> Result<()> {
        use crate::character::state::CastingPhase;
        if GetState(&r.action) == Action::Casting
            && !r.hp.dead
            && let Some(cast) = r.casting
            && cast.item_style == 0
            && (cast.skill == 32 || (matches!(cast.skill, 44 | 74) && cast.phase == CastingPhase::Casting))
        {
            SetCustomDamageType(&mut r.resources.motions, Some(1), r.resources.now_ms)?;
            self.armored = true;
        }
        Ok(())
    }

    /// 78CE73、78DCFD 选择动作和速度，79E49E、79E78B 区分准备时立即创建与出手后布阵。
    pub(crate) fn enter_cast(&mut self, r: &mut CharacterRuntime, fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain, request: &StateRequest) -> Result<()> {
        use crate::character::state::CastingPhase;
        let mut v = Values { skills: &r.skills, modifier };
        let args = request.arguments.as_slice();
        let id = match args {
            [1]|[1,_]|[2] => r.casting.context("missing swordman preparation")?.skill,
            [0,0,skill,..] => *skill,
            _ => anyhow::bail!("invalid swordman cast"),
        };
        if matches!(id,18|30|44|75|82|84) {
            return self.enter_ghost_cast(r,fx,modifier,request,id);
        }
        if id == 47 { return self.enter_wave_mark(r, fx, modifier, request); }
        if id==74 {return self.enter_wave_spin(r,fx,modifier,request);}
        if id==23 {return self.enter_sacrifice(r,fx,modifier,request);}
        if matches!(id, 24 | 34 | 76 | 85) {
            return self.enter_blood_cast(r,fx,modifier,request,id);
        }
        ensure!(matches!(id, 25 | 32 | 36 | 41) && self.loaded.contains(&id) && v.rank(id) > 0,
            "unavailable swordman cast");
        let (motion, rate, prepare) = if id == 32 {
            (1, 4, 0)
        } else {
            (0, 0, GetCastTime(&v.skills.skills[&id], v.modifier))
        };
        ensure!(args == [1] || args == [0,0,id,prepare,v.fixed(id,0),motion,4,rate],
            "invalid swordman cast parameters");
        let cast = crate::character::casting::Casting::enter_with_rate(r, ActionEntryRequest::from(request), rate, motion)?;
        if cast.phase == CastingPhase::Preparing {
            self.cast_received = false;
            if id == 32 {
                if let Some(cast) = &mut r.casting {
                    cast.hide_gauge();
                }
                self.attach(&r.resources, fx, "releasewave1", 1, [0; 2])?;
                self.attach(&r.resources, fx, "releasewave2", -1, [0; 2])?;
                self.pending = Some(20018);
            }
        } else if id != 32 {
            let (sound, object) = if id == 25 {
                ("SM_GHOST_KAZHAN", 20011)
            } else if id == 36 {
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
            && r.common_skills.active(76) && self.loaded.contains(&76);
        self.eye.combo = ordinary
            && r.common_skills.active(88) && self.loaded.contains(&88);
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
            let back_step = request.arguments.as_slice()==[49];
            if back_step { r.action.current_attack_skill=49; }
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
            SetCurrentAttackBonusRate(&mut res.motions.attack, v.percent(88, 2 + n) - 100);
        } else if GetState(&r.action) == Action::NormalAttack && self.frenzy_combo {
            let n=r.action.getAttackIndex()+1;
            for (i,layer) in [-2,-1,1,2].into_iter().enumerate() {
                self.attach(res,fx,&format!("frenzy/sword{n}-{}",i+1),layer,[0;2])?;
            }
            let info = &mut res.motions.attack;
            info.damage_bonus =
                (GetCurrentAttackBonusRate(info) + 100) * v.fixed(76, 2) / 100 - 100;
            info.damage *= v.fixed(76, 3) as f32 * 0.01;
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
                if kind == GreatSword && v.fixed(67, 0) == 1 {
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
                res.motions.attack.damage_bonus += v.percent(13, 3) - 100;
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
