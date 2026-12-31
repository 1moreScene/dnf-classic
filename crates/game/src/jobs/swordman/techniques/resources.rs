//! 按已有装备、技能实际等级与职业表装载资源和附层。
use crate::jobs::constants::swordman as skill_id;
use crate::jobs::constants::swordman::BLUNT_MASTERY;

use super::*;

impl Techniques {
    /// 登记一个由职业入口明确引用的附加动作，主角和远端角色共用同一份播放时钟。
    pub(super) fn load_layer(
        &mut self,
        a: &Archive,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
        name: String,
    ) -> Result<()> {
        if self.layers.contains_key(&name) {
            return Ok(());
        }
        let path = format!("character/swordman/effect/animation/{name}.ani");
        let effect = EffectAnimation::load(a, path, 1, r.resources.now_ms)?;
        self.layers.insert(name, fx.animations.len());
        fx.animations.push(effect);
        Ok(())
    }

    /// 延迟装载已学习技能，换武器只切换原 CHR 下标。保留已载入的层供重用。
    pub(crate) fn load(
        &mut self,
        a: &Archive,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        if GetSkillLevel(&r.skills, BLUNT_MASTERY) > 0 && !self.objects.contains_key(&20059) {
            self.objects
                .insert(20059, ObjectDefinition::load(a, 20059)?.into());
        }
        for (id, motions, attacks) in [
            (skill_id::GUARD_SKILL, 0..1, 0..0),
            (skill_id::HARD_ATTACK_CHARGE,17..18,20..21),
            (skill_id::GHOST_STEP,0..0,0..0),
            (skill_id::DARK_MOON,0..0,0..0),
            (skill_id::TOMBSTONE_RAIN,0..0,0..0),
            (skill_id::GHOST_STEP_SLASH,18..20,21..22),
            (skill_id::EPIDEMIC_RASA,0..0,0..0),
            (skill_id::KALLA,68..74,58..61),
            (skill_id::KEIGA,0..0,0..0),
            (skill_id::BLACHE,87..89,0..0),
            (skill_id::WAVE_EYE,89..97,63..67),
            (HIT_BACK, 2..3, 1..2),
            (skill_id::TRIPLE_SLASH, 3..8, 2..8),
            (skill_id::MOMENTARY_SLASH, 8..9, 8..9),
            (skill_id::DASH_ATTACK_MULTI_HIT, 11..12, 14..15),
            (skill_id::ASHEN_FORK, 0..0, 10..11),
            (AIR_CHAIN_SLASH, 23..25, 0..0),
            (UPPER_SLASH, 16..17, 19..20),
            (skill_id::NORMAL_WAVE, 9..10, 0..0),
            (skill_id::ICE_WAVE, 9..10, 0..0),
            (skill_id::FIRE_WAVE, 9..10, 0..0),
            (skill_id::KHAZAN,0..0,0..0),
            (skill_id::GRAB_BLAST_BLOOD,10..11,12..14),
            (skill_id::RELEASE_WAVE,0..0,0..0),
            (skill_id::SACRIFICE,0..0,0..0),
            (skill_id::BLOOD_BLAST,0..0,0..0),
            (skill_id::DIE_HARD,0..0,0..0),
            (skill_id::SAYA,0..0,0..0),
            (skill_id::FRENZY,57..61,49..53),
            (skill_id::BREMEN,0..0,0..0),
            (skill_id::REFLECT_GUARD,46..47,0..0),
            (skill_id::WAVE_MARK,0..0,0..0),
            (skill_id::DOT_AREA,0..0,0..0),
            (skill_id::MIND_FLASH,0..0,0..0),
            (skill_id::GRAND_WAVE,1..2,0..0),
            (skill_id::SHOCK_WAVE_AREA,12..14,15..16),
            (skill_id::WAVE_SPIN_AREA,56..57,0..0),
            (skill_id::HOP_SMASH, 26..28, 25..27),
            (skill_id::VANE_SLASH, 14..16, 16..19),
            (skill_id::STAND_ALONE_WAVE, 20..23, 22..23),
            (skill_id::GORE_CROSS, 25..26, 24..25),
            (skill_id::WEAPON_COMBO, 28..43, 27..42),
            (skill_id::CHARGE_CRASH, 43..46, 42..45),
            (skill_id::RAPID_MOVE_SLASH, 47..51, 45..47),
            (skill_id::ILLUSION_SLASH, 51..56, 47..49),
            (skill_id::MOONLIGHT_SLASH, 61..63, 54..56),
            (skill_id::BLOODY_RAVE,63..65,53..54),
            (skill_id::OUTRAGE_BREAK,66..68,57..58),
            (skill_id::HELLBENTER,74..75,61..62),
            (skill_id::HUNDRED_SWORD, 75..87, 62..63),
        ] {
            if self.loaded.contains(&id) || GetSkill(&r.skills, id).is_none_or(|s| s.level <= 0) {
                continue;
            }
            if matches!(id, AIR_CHAIN_SLASH | skill_id::WEAPON_COMBO | skill_id::RAPID_MOVE_SLASH | skill_id::FRENZY) && !self.objects.contains_key(&20029) {
                self.objects
                    .insert(20029, ObjectDefinition::load(a, 20029)?.into());
            }
            for i in motions {
                r.resources.motions.load_extra(a, i, r.resources.now_ms)?;
            }
            for i in attacks {
                let handle = r
                    .resources
                    .load_attack(a, AttackSelection::Extra(i))?
                    .context("missing swordman attack")?;
                self.attacks.insert(i, handle);
            }
            let mut names = vec![];
            match id {
                skill_id::WAVE_EYE => self.load_eye(a,&mut names)?,
                skill_id::HARD_ATTACK_CHARGE | skill_id::GHOST_STEP | skill_id::DARK_MOON | skill_id::TOMBSTONE_RAIN | skill_id::GHOST_STEP_SLASH | skill_id::EPIDEMIC_RASA | skill_id::KALLA | skill_id::KEIGA | skill_id::BLACHE => self.load_ghost(a,r,id,&mut names)?,
                HIT_BACK => {}
                skill_id::GRAB_BLAST_BLOOD => {
                    for index in [20017, 20049] {
                        self.objects.insert(index, ObjectDefinition::load(a, index.into())?.into());
                    }
                    names.push("grabblastblood".to_owned());
                }
                skill_id::REFLECT_GUARD => self.load_reflect_guard(a, &mut names)?,
                skill_id::WAVE_MARK | skill_id::DOT_AREA | skill_id::MIND_FLASH => self.load_asura(a, r, id, &mut names)?,
                skill_id::GRAND_WAVE => {
                    for path in [
                        "character/swordman/effect/animation/grandwavefullcharge2.ani",
                        "character/swordman/effect/animation/grandwavefullcharge1.ani",
                    ] {
                        self.grand.full_fx.push(crate::passive_object::EffectClip::load(a, path)?);
                    }
                    self.grand.doc = Some(crate::passive_object::load_motion(a, "character/swordman/particle/grandwave.ptl")?);
                    for index in [20008, 20019] {
                        self.objects.insert(index, ObjectDefinition::load(a, index.into())?.into());
                    }
                    names.extend(["grandwave", "grandwaveoncharge1", "grandwaveoncharge2"].map(str::to_owned));
                }
                skill_id::SACRIFICE => {
                    crate::character::casting::Casting::load_pair(a,r,0)?;
                    names.extend(["givebloodcharge1","givebloodcharge2","givebloodshoot1","givebloodshoot2"].map(str::to_owned));
                }
                skill_id::BLOOD_BLAST => {
                    crate::character::casting::Casting::load_pair(a, r, 1)?;
                    for index in [20010,20009,20031] {
                        self.objects.insert(index,ObjectDefinition::load(a,index.into())?.into());
                    }
                }
                skill_id::DIE_HARD | skill_id::FRENZY => {
                    crate::character::casting::Casting::load_pair(a, r, usize::from(id == skill_id::DIE_HARD))?;
                    if id==skill_id::FRENZY {
                        names.extend(["frenzy/buff","frenzy/ball","frenzy/balllayer","frenzy/createball"].map(str::to_owned));
                        for n in 1..=4 {
                            names.extend((1..=4).map(|i|format!("frenzy/sword{n}-{i}")));
                        }
                    }
                    names.extend(if id == skill_id::DIE_HARD {
                        ["pinchhpregen1", "pinchhpregen2"]
                    } else {
                        ["frenzy/cast", "frenzy/blast"]
                    }.map(str::to_owned));
                }
                skill_id::KHAZAN | skill_id::RELEASE_WAVE | skill_id::SAYA | skill_id::BREMEN => {
                    let index = match id {
                        skill_id::RELEASE_WAVE => {
                            names.extend(["releasewave1".to_string(), "releasewave2".to_string()]);
                            20018
                        }
                        skill_id::SAYA => 20012,
                        skill_id::BREMEN => 20013,
                        _ => 20011,
                    };
                    crate::character::casting::Casting::load_pair(a, r, usize::from(id == skill_id::RELEASE_WAVE))?;
                    self.objects.insert(index, ObjectDefinition::load(a, index.into())?.into());
                }
                skill_id::NORMAL_WAVE..=skill_id::FIRE_WAVE => self.load_wave(a, r, id, &mut names)?,
                skill_id::SHOCK_WAVE_AREA | skill_id::WAVE_SPIN_AREA => self.load_wave_area(a,r,fx,id)?,
                skill_id::HOP_SMASH => {
                    self.objects.insert(20050,ObjectDefinition::load(a,20050)?.into());
                    names.extend(hop::LAYERS.map(String::from));
                }
                skill_id::STAND_ALONE_WAVE => self.load_stand_alone(a, r, fx)?,
                skill_id::VANE_SLASH => {
                    self.objects.insert(20022,ObjectDefinition::load(a,20022)?.into());
                    let sd=dnf_pvf::sd::Document::parse(&a.read("data/skill/swordman.sd")?)?;
                    self.grab.offset=[sd.int("vs hit x offset")?,sd.int("vs hit z offset")?];
                    names.extend(vane::LAYERS.map(String::from));
                }
                skill_id::GORE_CROSS => {
                    self.objects.insert(20028,ObjectDefinition::load(a,20028)?.into());
                    self.gore.particle=Some(crate::passive_object::moving::load_motion(a,"character/swordman/particle/gorecross.ptl")?);
                    names.extend(gore::LAYERS.map(String::from));
                }
                skill_id::BLOODY_RAVE => {
                    self.objects.insert(20041,ObjectDefinition::load(a,20041)?.into());
                    self.typhoon = rave::Typhoon::load(a)?;
                    self.rave_hit=Some(crate::passive_object::EffectClip::load(a,
                        "character/swordman/effect/animation/bloodyrave/hit.ani")?);
                    names.extend(rave::layers());
                }
                skill_id::OUTRAGE_BREAK => {
                    for index in [20043,20044] {
                        self.objects.insert(index,ObjectDefinition::load(a,index.into())?.into());
                    }
                    names.extend(outrage::LAYERS.map(str::to_owned));
                }
                skill_id::HELLBENTER => {
                    crate::character::casting::Casting::load_pair(a,r,1)?;
                    // 5C5D43..5C5D72 仅对施法的两个动画实例应用 4BA080(3)。
                    for i in 1..=2 {
                        let name = format!("hellbenter/cast{i}");
                        self.load_layer(a, r, fx, name.clone())?;
                        fx.animations[self.layers[&name]].animation.set_flip_type(3);
                    }
                    names.extend(hellbenter::layers());
                    names.push("hellbenter/ballhead".to_string());
                    self.objects.insert(20052,ObjectDefinition::load(a,20052)?.into());
                    self.hell.offset=dnf_pvf::sd::Document::parse(&a.read("data/skill/swordman.sd")?)?.int("hbt x offset")?;
                    names.extend((1..=3).map(|n|format!("hellbenter/finish{n}")));
                }
                skill_id::HUNDRED_SWORD => {
                    self.objects.insert(20051, ObjectDefinition::load(a, 20051)?.into());
                    names.extend(hundred::layers());
                }
                skill_id::ILLUSION_SLASH => {
                    self.illusion.load(a)?;
                    for index in 20033..=20037 {
                        self.objects.insert(index, ObjectDefinition::load(a, index.into())?.into());
                    }
                    names.extend(illusion::LAYERS.map(String::from));
                }
                skill_id::MOONLIGHT_SLASH => {
                    // 79A9D4 第三段跨过两个不同技能的动作，不连续加载中间的 CHR 项。
                    r.resources.motions.load_extra(a, 65, r.resources.now_ms)?;
                    let handle = r.resources.load_attack(a, AttackSelection::Extra(56))?
                        .context("missing full moon attack")?;
                    self.attacks.insert(56, handle);
                    names.extend(moonlight::LAYERS.map(String::from));
                }
                skill_id::GUARD_SKILL => {
                    self.objects
                        .insert(20039, ObjectDefinition::load(a, 20039)?.into());
                    names.extend(["guard/spark".into(), "guard/dust".into()]);
                }
                UPPER_SLASH => {
                    self.upper_frame =
                        dnf_pvf::sd::Document::parse(&a.read("data/skill/swordman.sd")?)?
                            .int("upper slash start frame")?
                }
                skill_id::TRIPLE_SLASH => {
                    names.extend((1..=5).map(|i| format!("tripleslash/slash{i}")));
                    names.extend((1..=2).map(|i| format!("tripleslash/move{i}")));
                }
                skill_id::MOMENTARY_SLASH => {
                    for color in ["none", "blue_ldodge", "red_ldodge", "white_ldodge"] {
                        for layer in ["upper", "under"] {
                            names.push(format!("momentaryslash/momentaryslash_{color}_{layer}"));
                        }
                    }
                }
                skill_id::DASH_ATTACK_MULTI_HIT => {
                    self.dash_frame =
                        dnf_pvf::sd::Document::parse(&a.read("data/skill/swordman.sd")?)?
                            .int("damh start frame")?;
                    self.objects
                        .insert(20020, ObjectDefinition::load(a, 20020)?.into());
                    names.extend((1..=2).map(|i| format!("dashattackmultihit{i}")));
                }
                skill_id::ASHEN_FORK => {
                    self.objects
                        .insert(20016, ObjectDefinition::load(a, 20016)?.into());
                    names.push("jumpattackhold".to_owned());
                }
                AIR_CHAIN_SLASH => {
                    for n in [1, 2] {
                        for layer in ["upper", "under"] {
                            names.push(format!(
                                "jumpattackmulti/jumpchainattackslash{n}_katana_{layer}"
                            ));
                            names.push(format!(
                                "jumpattackmulti/jumpchainattackslash{n}_{layer}_effect"
                            ));
                        }
                    }
                    names.push("jumpattackmulti/jumpchainattacknormal_upper_effect".into());
                }
                skill_id::WEAPON_COMBO => {
                    for name in ["short", "blade", "blunt", "heavy", "light"] {
                        names.push(format!("weaponcombo/{name}"));
                    }
                    for i in 1..=3 {
                        for j in 1..=6 {
                            names.push(format!("weaponcombo/light{i}-{j}"));
                        }
                    }
                }
                skill_id::RAPID_MOVE_SLASH => {
                    for i in 1..=2 {
                        names.push(format!("rapidmoveslash/move{i}"));
                        names.push(format!("rapidmoveslash/slash{i}"));
                        for j in 1..=6 {
                            for stem in ["lightready", "lightmove"] {
                                names.push(format!("rapidmoveslash/{stem}{i}-{j}"));
                            }
                        }
                    }
                    names.push("rapidmoveslash/dust".into());
                }
                skill_id::CHARGE_CRASH => {
                    self.objects
                        .insert(20030, ObjectDefinition::load(a, 20030)?.into());
                    for name in [
                        "dash",
                        "up-slash",
                        "charge",
                        "down-slash",
                        "dustdash",
                        "dustdashlast",
                    ] {
                        names.push(format!("chargecrash/{name}"));
                    }
                }
                _ => unreachable!(),
            }
            let start = fx.animations.len();
            for name in names {
                let duplicate = name.starts_with("hundredsword/weaponready");
                self.load_layer(a, r, fx, name)?;
                if duplicate {
                    // 79B9F7 每个普通或高光 ANI 对应两套独立的变体。
                    fx.animations.push(fx.animations.last().unwrap().clone());
                }
            }
            self.cache_ghost_layers(id,fx);
            if id == AIR_CHAIN_SLASH {
                self.jump_layers = start..fx.animations.len();
            }
            self.loaded.insert(id);
        }
        Ok(())
    }
}
