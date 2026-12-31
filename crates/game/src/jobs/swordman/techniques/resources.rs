//! 按已有装备、技能实际等级与职业表装载资源和附层。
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
        let source = Animation::parse(&a.read(&path)?)?;
        let animation = CreateAnimation(
            Arc::new(AnimationClip::from_animation(&source)?),
            r.resources.now_ms,
        )?;
        self.layers.insert(name, fx.animations.len());
        fx.animations.push(EffectAnimation {
            variation: None,
            ground: false,
            alpha: None,
            path,
            animation,
            attached: false,
            offset: [0; 2],
            scale: 1.,
            layer: 1,
        });
        Ok(())
    }

    /// 延迟装载已学习技能，换武器只切换原 CHR 下标。保留已载入的层供重用。
    pub(crate) fn load(
        &mut self,
        a: &Archive,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        if GetSkillLevel(&r.skills, 15) > 0 && !self.objects.contains_key(&20059) {
            self.objects
                .insert(20059, ObjectDefinition::load(a, 20059)?.into());
        }
        for (id, motions, attacks) in [
            (1, 0..1, 0..0),
            (6,17..18,20..21),
            (18,0..0,0..0),
            (30,0..0,0..0),
            (44,0..0,0..0),
            (60,18..20,21..22),
            (75,0..0,0..0),
            (82,68..74,58..61),
            (84,0..0,0..0),
            (87,87..89,0..0),
            (88,89..97,63..67),
            (HIT_BACK, 2..3, 1..2),
            (8, 3..8, 2..8),
            (9, 8..9, 8..9),
            (11, 11..12, 14..15),
            (16, 0..0, 10..11),
            (AIR_CHAIN_SLASH, 23..25, 0..0),
            (UPPER_SLASH, 16..17, 19..20),
            (20, 9..10, 0..0),
            (21, 9..10, 0..0),
            (22, 9..10, 0..0),
            (25,0..0,0..0),
            (31,10..11,12..14),
            (32,0..0,0..0),
            (23,0..0,0..0),
            (24,0..0,0..0),
            (34,0..0,0..0),
            (36,0..0,0..0),
            (76,57..61,49..53),
            (41,0..0,0..0),
            (2,46..47,0..0),
            (47,0..0,0..0),
            (52,0..0,0..0),
            (53,0..0,0..0),
            (50,1..2,0..0),
            (57,12..14,15..16),
            (74,56..57,0..0),
            (65, 26..28, 25..27),
            (58, 14..16, 16..19),
            (62, 20..23, 22..23),
            (64, 25..26, 24..25),
            (67, 28..43, 27..42),
            (68, 43..46, 42..45),
            (72, 47..51, 45..47),
            (73, 51..56, 47..49),
            (77, 61..63, 54..56),
            (79,63..65,53..54),
            (81,66..68,57..58),
            (85,74..75,61..62),
            (86, 75..87, 62..63),
        ] {
            if self.loaded.contains(&id) || GetSkill(&r.skills, id).is_none_or(|s| s.level <= 0) {
                continue;
            }
            if matches!(id, AIR_CHAIN_SLASH | 67 | 72 | 76) && !self.objects.contains_key(&20029) {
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
                88 => self.load_eye(a,&mut names)?,
                6 | 18 | 30 | 44 | 60 | 75 | 82 | 84 | 87 => self.load_ghost(a,r,id,&mut names)?,
                HIT_BACK => {}
                31 => {
                    for index in [20017, 20049] {
                        self.objects.insert(index, ObjectDefinition::load(a, index.into())?.into());
                    }
                    names.push("grabblastblood".to_owned());
                }
                2 => self.load_reflect_guard(a, &mut names)?,
                47 | 52 | 53 => self.load_asura(a, r, id, &mut names)?,
                50 => {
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
                23 => {
                    crate::character::casting::Casting::load_pair(a,r,0)?;
                    names.extend(["givebloodcharge1","givebloodcharge2","givebloodshoot1","givebloodshoot2"].map(str::to_owned));
                }
                24 => {
                    crate::character::casting::Casting::load_pair(a, r, 1)?;
                    for index in [20010,20009,20031] {
                        self.objects.insert(index,ObjectDefinition::load(a,index.into())?.into());
                    }
                }
                34 | 76 => {
                    crate::character::casting::Casting::load_pair(a, r, usize::from(id == 34))?;
                    if id==76 {
                        names.extend(["frenzy/buff","frenzy/ball","frenzy/balllayer","frenzy/createball"].map(str::to_owned));
                        for n in 1..=4 {
                            names.extend((1..=4).map(|i|format!("frenzy/sword{n}-{i}")));
                        }
                    }
                    names.extend(if id == 34 {
                        ["pinchhpregen1", "pinchhpregen2"]
                    } else {
                        ["frenzy/cast", "frenzy/blast"]
                    }.map(str::to_owned));
                }
                25 | 32 | 36 | 41 => {
                    let index = match id {
                        32 => {
                            names.extend(["releasewave1".to_string(), "releasewave2".to_string()]);
                            20018
                        }
                        36 => 20012,
                        41 => 20013,
                        _ => 20011,
                    };
                    crate::character::casting::Casting::load_pair(a, r, usize::from(id == 32))?;
                    self.objects.insert(index, ObjectDefinition::load(a, index.into())?.into());
                }
                20..=22 => self.load_wave(a, r, id, &mut names)?,
                57 | 74 => self.load_wave_area(a,r,fx,id)?,
                65 => {
                    self.objects.insert(20050,ObjectDefinition::load(a,20050)?.into());
                    names.extend(hop::LAYERS.map(String::from));
                }
                62 => self.load_stand_alone(a, r, fx)?,
                58 => {
                    self.objects.insert(20022,ObjectDefinition::load(a,20022)?.into());
                    let sd=dnf_pvf::sd::Document::parse(&a.read("data/skill/swordman.sd")?)?;
                    self.grab.offset=[sd.int("vs hit x offset")?,sd.int("vs hit z offset")?];
                    names.extend(vane::LAYERS.map(String::from));
                }
                64 => {
                    self.objects.insert(20028,ObjectDefinition::load(a,20028)?.into());
                    self.gore.particle=Some(crate::passive_object::moving::load_motion(a,"character/swordman/particle/gorecross.ptl")?);
                    names.extend(gore::LAYERS.map(String::from));
                }
                79 => {
                    self.objects.insert(20041,ObjectDefinition::load(a,20041)?.into());
                    self.typhoon = rave::Typhoon::load(a)?;
                    self.rave_hit=Some(crate::passive_object::EffectClip::load(a,
                        "character/swordman/effect/animation/bloodyrave/hit.ani")?);
                    names.extend(rave::layers());
                }
                81 => {
                    for index in [20043,20044] {
                        self.objects.insert(index,ObjectDefinition::load(a,index.into())?.into());
                    }
                    names.extend(outrage::LAYERS.map(str::to_owned));
                }
                85 => {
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
                86 => {
                    self.objects.insert(20051, ObjectDefinition::load(a, 20051)?.into());
                    names.extend(hundred::layers());
                }
                73 => {
                    self.illusion.load(a)?;
                    for index in 20033..=20037 {
                        self.objects.insert(index, ObjectDefinition::load(a, index.into())?.into());
                    }
                    names.extend(illusion::LAYERS.map(String::from));
                }
                77 => {
                    // 79A9D4 第三段跨过两个不同技能的动作，不连续加载中间的 CHR 项。
                    r.resources.motions.load_extra(a, 65, r.resources.now_ms)?;
                    let handle = r.resources.load_attack(a, AttackSelection::Extra(56))?
                        .context("missing full moon attack")?;
                    self.attacks.insert(56, handle);
                    names.extend(moonlight::LAYERS.map(String::from));
                }
                1 => {
                    self.objects
                        .insert(20039, ObjectDefinition::load(a, 20039)?.into());
                    names.extend(["guard/spark".into(), "guard/dust".into()]);
                }
                UPPER_SLASH => {
                    self.upper_frame =
                        dnf_pvf::sd::Document::parse(&a.read("data/skill/swordman.sd")?)?
                            .int("upper slash start frame")?
                }
                8 => {
                    names.extend((1..=5).map(|i| format!("tripleslash/slash{i}")));
                    names.extend((1..=2).map(|i| format!("tripleslash/move{i}")));
                }
                9 => {
                    for color in ["none", "blue_ldodge", "red_ldodge", "white_ldodge"] {
                        for layer in ["upper", "under"] {
                            names.push(format!("momentaryslash/momentaryslash_{color}_{layer}"));
                        }
                    }
                }
                11 => {
                    self.dash_frame =
                        dnf_pvf::sd::Document::parse(&a.read("data/skill/swordman.sd")?)?
                            .int("damh start frame")?;
                    self.objects
                        .insert(20020, ObjectDefinition::load(a, 20020)?.into());
                    names.extend((1..=2).map(|i| format!("dashattackmultihit{i}")));
                }
                16 => {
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
                67 => {
                    for name in ["short", "blade", "blunt", "heavy", "light"] {
                        names.push(format!("weaponcombo/{name}"));
                    }
                    for i in 1..=3 {
                        for j in 1..=6 {
                            names.push(format!("weaponcombo/light{i}-{j}"));
                        }
                    }
                }
                72 => {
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
                68 => {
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
