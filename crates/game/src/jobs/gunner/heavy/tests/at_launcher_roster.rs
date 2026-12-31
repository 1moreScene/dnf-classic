//! 女枪手成长、学习、原表驱动的属性与男女枪共用的拔击、聚焦、反坦克炮回归。
use super::female::{layer, relay, retire};
use super::*;
use crate::{
    character::{
        character_entry::SkillLevelAdjustment, input::LogicalKey, skill_use::SkillShortcut,
    },
    skill::learning,
};
use dnf_protocol::{Character, skill::SkillInfo};

/// 使用打包目录中的原 PVF，避免用内联技能片段代替角色实际读取。
fn archive() -> Result<Archive> {
    Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )
}

/// 98B55D→98B794 的适用转职、导师、前置和学习价格分别对照同一档案。
#[test]
fn at_launcher_roster_learning() -> Result<()> {
    let a = archive()?;
    let mut c = Character {
        slot: 0,
        name: String::new(),
        job: 5,
        growth: 2,
        level: 60,
        pvp_grade: 0,
        appearance: vec![],
    };
    for (id, cap) in [(93, 10), (97, 20)] {
        let data = learning::load(&a, 5, id)?;
        for (growth, limit) in [(2, 0), (0x11, 0), (0x12, cap), (0x13, 0), (0x14, 0)] {
            c.growth = growth;
            assert_eq!(learning::teacher_limit(&data, growth).unwrap_or(0), limit);
            assert_eq!(learning::maximum(&data, id, &c), Ok(limit));
        }
    }
    c.growth = 0x12;
    let data = learning::load(&a, 5, 97)?;
    let mut info = SkillInfo {
        sp: 50,
        skills: vec![[0, 39, 5], [1, 75, 4]],
        ..Default::default()
    };
    assert_eq!(learning::prepare(&data, 97, &c, &info), Err(13060));
    info.skills[1][2] = 5;
    c.level = 47;
    assert_eq!(learning::prepare(&data, 97, &c, &info), Err(1250));
    c.level = 48;
    assert_eq!(learning::prepare(&data, 97, &c, &info).unwrap().sp, 0);
    for (id, cap, cost) in [(2, 10, 59), (11, 5, 39), (42, 5, 29)] {
        let data = learning::load(&a, 5, id)?;
        assert!(learning::steal_offered(&a, 5, id)?);
        assert_eq!(learning::steal_limit(&data, c.growth), Some(cap));
        assert_eq!(learning::teacher_limit(&data, c.growth), None);
        assert_eq!(learning::student_level(&data, c.growth, 0), Some(24));
        assert_eq!(learning::price(&data, &c, 0), Some(cost));
    }
    let data = learning::load(&a, 5, 40)?;
    assert!(learning::steal_offered(&a, 5, 40)?);
    assert_eq!(learning::teacher_limit(&data, c.growth), Some(20));
    assert_eq!(learning::steal_limit(&data, c.growth), None);
    assert_eq!(learning::price(&data, &c, 0), Some(30));
    assert_eq!(learning::steal_limit(&data, 0x11), Some(10));
    Ok(())
}

/// 客户端的正式 MP 结算入口，包括施法者与武器两种修正。
fn mp(p: &mut PlayerCharacter, id: i32) -> Result<i32> {
    p.runtime.skills.skills[&id].mp_cost(-1, Some(&mut p.skill_environment.owner()))
}

/// 21、44 在装备之后、临时加级之前重算。替换静态目标及等级列，防止缓存旧目标或写死技能编号。
#[test]
fn at_launcher_roster_mastery() -> Result<()> {
    let a = archive()?;
    for (job, awakening) in [(2, 54), (5, 97)] {
        let mut p = PlayerCharacter::load_job(&a, job, [300., 300., 0.], 3, 0, 60, 2)?;
        let rows = [[21, 1], [44, 1], [36, 1], [40, 1], [73, 1], [awakening, 1]];
        let awakening = i32::from(awakening);
        p.install_skills(&a, &rows)?;
        assert_eq!(p.runtime.skills.skills[&awakening].level, 2);
        assert_eq!(p.runtime.skills.skills[&73].level, 1);
        let normal = mp(&mut p, 73)?;
        let first = mp(&mut p, 36)?;
        let first_unadjusted = p.runtime.skills.skills[&36].mp_cost(-1, None)?;
        let first_level = p.runtime.skills.skills[&36].level;
        assert_eq!(first_level, 2);
        assert!(first < first_unadjusted);
        let gear = [
            SkillLevelAdjustment {
                job: i32::from(job),
                skill: 21,
                amount: 3,
            },
            SkillLevelAdjustment {
                job: i32::from(job),
                skill: 36,
                amount: 1,
            },
            SkillLevelAdjustment {
                job: 1,
                skill: 40,
                amount: 5,
            },
        ];
        p.install_skills_with_equipment(&a, &rows, &gear)?;
        assert_eq!(p.runtime.skills.skills[&36].level, 3);
        assert_eq!(p.runtime.skills.skills[&40].level, 2);
        assert_eq!(p.runtime.skills.skills[&21].level, 4);
        assert_eq!(p.runtime.skills.skills[&36].mp_cost_rate, 0.88);
        for id in [21, 44] {
            let data = &mut p.runtime.skills.skills.get_mut(&id).unwrap().data;
            let target = data.static_data.iter_mut().find(|x| **x == 36).unwrap();
            *target = 73;
            if id == 21 {
                data.level_info[0][0] = 50;
            }
        }
        p.install_skills(&a, &rows)?;
        assert_eq!(p.runtime.skills.skills[&73].level, 2);
        assert_eq!(p.runtime.skills.skills[&36].level, 1);
        assert_eq!(p.runtime.skills.skills[&73].mp_cost_rate, 0.5);
        assert!(mp(&mut p, 73)? < normal);
        assert_eq!(p.runtime.skills.skills[&36].mp_cost_rate, 1.);
        let reverted = mp(&mut p, 36)?;
        assert!(reverted > 0);
        p.install_skills(&a, &[[36, 1], [73, 1]])?;
        assert_eq!(mp(&mut p, 73)?, normal);
        assert_eq!(p.runtime.skills.skills[&73].level, 1);
        assert_eq!(mp(&mut p, 36)?, reverted);
        assert_eq!(p.runtime.skills.skills[&awakening].level, 0);
    }
    Ok(())
}

/// 用独立执行 6FD550 的记录校验真实角色取消结果，覆盖 17 同时允许两种喷火器。
#[test]
fn at_launcher_roster_cancel() -> Result<()> {
    let a = archive()?;
    let evidence: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/at_launcher_roster.json"
    )))?;
    for job in [2, 5] {
        let mut p = PlayerCharacter::load_job(&a, job, [300., 300., 0.], 3, 0, 60, 2)?;
        let active = [12, 13, 14, 36, 39, 40, 45, 71, 73, 75];
        for passive in [0, 16, 17, 25, 74, 88, 89] {
            let mut rows = active.map(|id| [id, 1]).to_vec();
            if passive > 0 {
                rows.push([passive, 1]);
            }
            p.install_skills(&a, &rows)?;
            for state in [
                CharacterState::Standing,
                CharacterState::NormalAttack,
                CharacterState::Running,
            ] {
                let r = &mut p.runtime;
                r.action.state = state;
                r.common_skills.cancel_requested = true;
                if job == 5 {
                    r.refresh_availability(&crate::jobs::at_gunner::CNAtGunner)?;
                } else {
                    r.refresh_availability(&crate::jobs::gunner::CNGunner)?;
                }
                let original = &evidence["availability"][job.to_string()];
                let expected = if state == CharacterState::NormalAttack {
                    &original["cancel"][passive.to_string()]
                } else {
                    &original["ground"]
                };
                for id in active {
                    let allow = expected
                        .as_array()
                        .is_some_and(|rows| rows.iter().any(|row| row.as_u64() == Some(id.into())));
                    assert_eq!(
                        r.skills.skills[&i32::from(id)].IsCommandEnable(),
                        allow,
                        "job={job} state={state:?} passive={passive} id={id}"
                    );
                }
            }
        }
    }
    Ok(())
}

/// 加载女枪炮师和对端见到的同一角色，身份由真实 05、15、17 消费。
fn launcher(a: &Archive, right: bool, peer: bool, skills: &[[u8; 2]]) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 5, [300., 300., 0.], 3, 0, 60, 2)?;
    p.runtime.network_identity = Some([0x111, 10000]);
    p.objects.install_scene([0x111, 10000], peer, [].into());
    p.install_skills(a, skills)?;
    p.update(0, &Default::default(), None)?;
    p.runtime.resources.facing = if right {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    p.runtime.controlling = !peer;
    Ok(p)
}

/// 706D0F 用女枪第 3、4 帧。更换方向只更新武器图像范围和附层，不重取伤害。
#[test]
fn at_launcher_roster_draw() -> Result<()> {
    let a = archive()?;
    let mut p = launcher(
        &a,
        true,
        true,
        &[
            [12, 1],
            [13, 1],
            [36, 1],
            [40, 1],
            [39, 1],
            [75, 1],
            [34, 1],
        ],
    )?;
    for (id, offset) in [
        (12, [10, 40]),
        (13, [16, 19]),
        (36, [16, 19]),
        (40, [3, 22]),
        (39, [-3, 5]),
        (75, [60, 6]),
    ] {
        peer_stage(&mut p, id, 0)?;
        let fx = layer(&p, "/hitonsubweaponat.ani");
        assert_eq!(fx.offset, offset);
        let frames = &p.runtime.resources.motions.getCurrentAnimation().unwrap().1.clip.frames;
        assert!(frames[2].attack_boxes.is_empty());
        assert!(
            frames[3..=4].iter().any(|f| !f.attack_boxes.is_empty()),
            "id={id}"
        );
        assert_eq!(p.runtime.resources.motions.attack.damage_bonus, 50);
        if id == 12 {
            // ATFrontRapid1A 和 ATUpRapid1A 在第 3 帧都用图 3，只有第 4 帧分别选图 4 与 7。
            let first = frames[3].attack_boxes.clone();
            let second = frames[4].attack_boxes.clone();
            p.runtime
                .skills
                .skills
                .get_mut(&34)
                .unwrap()
                .data
                .level_info[2][0] = 195;
            let packet = SkillEffectPacket {
                identity: p.runtime.network_identity.unwrap(),
                skill: 12,
                data: [2],
            };
            assert!(p.receive_skill_effect(packet)?);
            let fx = layer(&p, "/hitonsubweaponat.ani");
            assert_eq!(fx.offset, [95, 15]);
            assert_eq!(fx.animation.rotation, std::f32::consts::FRAC_PI_4);
            let frames = &p.runtime.resources.motions.getCurrentAnimation().unwrap().1.clip.frames;
            assert_eq!(frames[3].attack_boxes, first);
            assert_ne!(frames[4].attack_boxes, second);
            assert_eq!(p.runtime.resources.motions.attack.damage_bonus, 50);
            p.runtime
                .skills
                .skills
                .get_mut(&34)
                .unwrap()
                .data
                .level_info[2][0] = 150;
        }
        p.receive_state(&StateRequest {
            state: CharacterState::Standing,
            arguments: vec![],
            priority: 0,
            sent: true,
        })?;
        assert!(
            !p.effects
                .animations
                .iter()
                .any(|l| l.attached && l.path.ends_with("/hitonsubweaponat.ani"))
        );
    }
    p.install_skills(&a, &[[36, 1], [34, 2]])?;
    peer_stage(&mut p, 36, 0)?;
    assert_eq!(p.runtime.resources.motions.attack.damage_bonus, 67);
    p.install_skills(&a, &[[36, 1]])?;
    peer_stage(&mut p, 36, 0)?;
    let frames = &p.runtime.resources.motions.getCurrentAnimation().unwrap().1.clip.frames;
    assert!(frames[3..=4].iter().all(|f| f.attack_boxes.is_empty()));
    Ok(())
}

/// 地下城和决斗场同一职业分支，装备与技能倍率经玩家实例重算。
fn mode(a: &Archive, p: &mut PlayerCharacter, pvp: bool) -> Result<()> {
    if pvp {
        let table =
            dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
                .pvp_equalization()?;
        p.install_pvp_skills(a, &Arc::new(table), &[])?;
    }
    Ok(())
}

/// 36 的指令、快捷键、持续按键、移动、命中停顿、换房和 15→17 接收次序。
#[test]
fn at_launcher_roster_focus() -> Result<()> {
    focus(5)
}

/// 同一把手炮和同一按键序列，核对男枪两张技能表及 7106AA 的独立枪口。
#[test]
fn gunner_launcher_roster_focus() -> Result<()> {
    focus(2)
}

/// 持续火焰的角色绑定和收发次序相同，男女两表各自给出速度和持续时间。
fn focus(job: u8) -> Result<()> {
    let a = archive()?;
    for (right, command, pvp, interrupt) in [
        (true, false, false, false),
        (false, false, true, false),
        (true, true, false, true),
    ] {
        let skills = [[36, 2], [34, 1]];
        let make = |remote| {
            if job == 2 {
                super::launcher::launcher(&a, &skills, right, remote)
            } else {
                launcher(&a, right, remote, &skills)
            }
        };
        let mut local = make(false)?;
        let mut peer = make(true)?;
        for p in [&mut local, &mut peer] {
            mode(&a, p, pvp)?;
        }
        local.runtime.skill_input.entries[0] = Some(BOOST);
        let b = &local.skill_environment.bindings;
        let [left, up, right_key, skill] = [
            LogicalKey::Left,
            LogicalKey::Up,
            LogicalKey::Right,
            LogicalKey::Skill,
        ]
        .map(|key| b.keys[&(key as i32)].key);
        let key = if command { skill } else { b.shortcuts[0] };
        let mut device = BindingInputContext::default();
        let mut sent = None;
        let mut binding = None;
        let mut phases = BTreeSet::new();
        let mut progress = 0.;
        let mut fired_at = 0;
        let mut stopped_at = 0;
        for t in (10..7200).step_by(10) {
            device.primary.set_key(left, command && t == 10);
            device.primary.set_key(up, command && t == 30);
            device.primary.set_key(right_key, command && t == 50);
            device
                .primary
                .set_key(key, t >= 70 && (!interrupt || t < 900));
            let held =
                local
                    .skill_environment
                    .bindings
                    .sample(&mut device, &mut local.runtime, true);
            peer.update(t, &Default::default(), None)?;
            local.update(t, &held, None)?;
            relay(&mut local, &mut peer)?;
            let mut messages = vec![];
            local.objects.publish_creations(1, &mut messages)?;
            for msg in messages {
                let owner = local.runtime.network_identity.unwrap();
                let packet = StationaryObjectPacket::<0>::decode_with_secondary(&msg.body, owner)?;
                assert!(StationaryObjectPacket::<0>::decode_body(&msg.body).is_err());
                assert_eq!(packet.index, 22204);
                let [x, y, z] = local.runtime.position();
                let [dx, dz] = if job == 2 { [176, 88] } else { [158, 60] };
                let expected = [x + if right { dx } else { -dx }, y, z + dz];
                assert_eq!(packet.position.map(i32::from), expected);
                assert!(sent.replace(packet.identity).is_none());
                // 04 与 05 独立到达，指令方向键也会移动角色。521B70 以各席绑定时的位置为准。
                peer.runtime.physics.axes[0].position += 2.;
                binding = Some((expected, [local.runtime.position(), peer.runtime.position()]));
                fired_at = t;
                assert!(peer.objects.instances.is_empty());
                assert!(!peer.receive_gunner_stationary(packet.clone(), 2)?);
                assert!(peer.receive_gunner_stationary(packet.clone(), 1)?);
                assert!(!peer.receive_gunner_stationary(packet, 1)?);
                for p in [&local, &peer] {
                    assert_eq!(p.objects.instances[0].position(), expected);
                    assert_eq!(
                        layer(
                            p,
                            if job == 2 {
                                "/weapon_glow.ani"
                            } else {
                                "/atweapon_glow.ani"
                            }
                        )
                        .offset,
                        [0, 0]
                    );
                    assert_eq!(layer(p, "/weapon_glow_manonly.ani").offset, [0, 0]);
                    assert_eq!(
                        layer(
                            p,
                            if job == 2 {
                                "/flamethrowerboost/frontrapid2a.ani"
                            } else {
                                "/flamethrowerboost/atfrontrapid2a.ani"
                            }
                        )
                        .layer,
                        if job == 2 { 0x867 } else { 3000 }
                    );
                    let s = &p.runtime.skills.skills[&BOOST];
                    assert_eq!(
                        p.runtime.movement.rate_multipliers[0],
                        s.level_data(3, s.level, None) as f32 * 0.001
                    );
                    assert_eq!(
                        p.objects.instances[0].attack.as_ref().unwrap().damage_bonus,
                        s.attack_percent(s.static_data(2, None), None) - 100
                    );
                }
            }
            if t == 600 {
                let (access, hold) = local.skill_shortcut(BOOST);
                assert!(matches!(access, SkillShortcut::InputOnly));
                progress = hold.unwrap().progress;
                assert!(progress > 0.);
                local.runtime.pause_for_hit(100)?;
            } else if t == 700 {
                assert_eq!(local.skill_hold(BOOST).unwrap().progress, progress);
            }
            if t == 900 && interrupt {
                local.leave_room_objects(t)?;
                peer.leave_room_objects(t)?;
                assert!(!local.skill_hold(BOOST).unwrap().active);
                assert!(
                    !local
                        .effects
                        .animations
                        .iter()
                        .any(|l| l.attached && l.path.contains("flamethrowerboost"))
                );
            }
            if fired_at != 0 && stopped_at == 0 && !local.skill_hold(BOOST).unwrap().active {
                stopped_at = t;
            }
            for (side, p) in [&mut local, &mut peer].into_iter().enumerate() {
                let mut point = p.runtime.position();
                let delta = if t > 600 { [-3, 8, 11] } else { [0; 3] };
                for i in 0..3 {
                    point[i] += delta[i];
                }
                p.objects.advance(t, point, true)?;
                if t == 700 {
                    let (muzzle, parents) = binding.unwrap();
                    let expected: [i32; 3] =
                        std::array::from_fn(|i| muzzle[i] + point[i] - parents[side][i]);
                    assert_eq!(p.objects.instances[0].position(), expected);
                }
            }
            if let Some(o) = local.objects.instances.first() {
                phases.insert(o.animation_path().to_owned());
            }
        }
        assert!(sent.is_some() && phases.len() >= 2, "{phases:?}");
        if !interrupt {
            let s = &local.runtime.skills.skills[&BOOST];
            assert_eq!(
                s.level_data(1, s.level, None),
                match (job, pvp) {
                    (2, true) => 2500,
                    (2, false) => 5000,
                    (_, true) => 2000,
                    (_, false) => 4000,
                }
            );
            assert!((stopped_at - fired_at - 100 - s.level_data(1, s.level, None)).abs() <= 20);
        }
        assert_eq!(retire(&mut local, &mut peer, 7200)?, 1);
        assert!(local.objects.instances.is_empty() && peer.objects.instances.is_empty());
        assert_eq!(local.runtime.action.state, CharacterState::Standing);
    }
    Ok(())
}

/// 40 的原 PTL、接触后延时和多次派生。改变 SKL 的计时列，观察实际控制席发包及接收席去重。
#[test]
fn at_launcher_roster_steyr() -> Result<()> {
    let a = archive()?;
    for (right, pvp, changed) in [
        (true, false, false),
        (false, true, false),
        (false, false, true),
    ] {
        let skills = [[40, 1], [34, 2]];
        let mut local = launcher(&a, right, false, &skills)?;
        let mut peer = launcher(&a, right, true, &skills)?;
        for p in [&mut local, &mut peer] {
            mode(&a, p, pvp)?;
            if changed {
                let s = &mut p.runtime.skills.skills.get_mut(&40).unwrap().data;
                s.static_data[4..=6].copy_from_slice(&[70, 120, 2]);
                s.level_info[4][0] = 111;
            }
        }
        local.runtime.skill_input.entries[0] = Some(STEYR);
        let mut shot = None;
        let mut blasts = vec![];
        let mut recoil_at = None;
        let mut stopped_at = None;
        for now in (1..=2501).step_by(10) {
            peer.update(now, &Default::default(), None)?;
            directed_update(&mut local, now, now == 1, false)?;
            // 71DB75 用水平运动方向判断停下，不等待无碰撞地图的阻挡结果。
            if local.runtime.action.state.job::<GunnerState>() == Some(GunnerState::SubWeaponRecoil)
            {
                let horizontal = local.runtime.physics.axes[0].velocity;
                let leaving = local
                    .runtime
                    .pending_request()
                    .is_some_and(|q| q.state == CharacterState::Standing);
                assert_eq!(leaving, horizontal.abs() <= 5., "t={now} vx={horizontal}");
                if leaving {
                    stopped_at = Some(now);
                }
            }
            relay(&mut local, &mut peer)?;
            if local.runtime.action.state.job::<GunnerState>() == Some(GunnerState::SubWeaponRecoil)
                && recoil_at.is_none()
            {
                let axis = &local.runtime.physics.axes[0];
                assert_eq!(axis.velocity, if right { -250. } else { 250. });
                assert_eq!(axis.acceleration, if right { 500 } else { -500 });
                recoil_at = Some(now);
            }
            let mut messages = vec![];
            local.objects.publish_creations(1, &mut messages)?;
            for msg in messages {
                if shot.is_none() {
                    let packet = PassiveObjectPacket::<dnf_protocol::peer::ParticleMovement>::decode_particle(&msg.body)?;
                    assert_eq!(packet.index, 22203);
                    assert_eq!(packet.motion.landing, 3);
                    assert_eq!(
                        packet.motion.position,
                        [if right { 446 } else { 154 }, 300, 57]
                    );
                    assert_eq!(packet.motion.right, right);
                    shot = Some(now);
                    assert!(!peer.receive_steyr_projectile(packet.clone(), 2)?);
                    assert!(peer.receive_steyr_projectile(packet.clone(), 1)?);
                    assert!(!peer.receive_steyr_projectile(packet, 1)?);
                    for p in [&mut local, &mut peer] {
                        let o = p
                            .objects
                            .instances
                            .iter_mut()
                            .find(|o| o.definition.index == 22203)
                            .unwrap();
                        let s = &p.runtime.skills.skills[&40];
                        assert_eq!(
                            o.attack.as_ref().unwrap().damage_bonus,
                            s.attack_percent(s.static_data(2, None), None) - 100
                        );
                        let contact = crate::collision::CollisionBox {
                            origin: [460., 300., 38.],
                            size: [20., 10., 20.],
                        };
                        o.launcher_contact([0x111, 2000], [460, 300, 0], 100, contact, now)?;
                    }
                } else {
                    let p = StationaryObjectPacket::<36>::decode_body(&msg.body)?;
                    assert_eq!(p.index, 22262);
                    let s = &local.runtime.skills.skills[&40];
                    assert_eq!(
                        i16::from_le_bytes(p.data[2..4].try_into()?) as i32,
                        s.attack_percent(4, None) - 100
                    );
                    assert!(!peer.receive_steyr_explosion(p.clone(), 2, now)?);
                    let mut invalid = p.clone();
                    invalid.index = 22218;
                    assert!(!peer.receive_steyr_explosion(invalid, 1, now)?);
                    assert!(peer.receive_steyr_explosion(p.clone(), 1, now)?);
                    assert!(!peer.receive_steyr_explosion(p, 1, now)?);
                    blasts.push(now);
                }
            }
            retire(&mut local, &mut peer, now)?;
        }
        let s = &local.runtime.skills.skills[&40];
        assert_eq!(stopped_at.unwrap() - recoil_at.unwrap(), 490);
        assert_eq!(blasts.len(), s.static_data(6, None) as usize);
        assert_eq!(blasts[0] - shot.unwrap(), s.static_data(4, None).max(10));
        assert!(
            blasts
                .windows(2)
                .all(|v| v[1] - v[0] == s.static_data(5, None))
        );
        assert_eq!(local.runtime.action.state, CharacterState::Standing);
        assert_eq!(peer.runtime.action.state, CharacterState::Standing);
        assert!(local.objects.instances.is_empty() && peer.objects.instances.is_empty());
    }
    Ok(())
}

/// 4BED6A 已在请求内完成本地写入。0D 和技能 19 同帧时，对端按原顺序收到恢复与扣费。
#[test]
fn at_launcher_roster_mp_order() -> Result<()> {
    use crate::world::CNRDMap;
    use dnf_protocol::peer::ObjectMessage;
    let a = archive()?;
    let path = "map/lorien/s2.map";
    let map = CNRDMap::load(&a, path, &dnf_pvf::town::Map::parse(&a.read(path)?)?)?;
    for id in [40, 75] {
        let skills = [[id, 5], [21, 5], [44, 1]];
        let mut local = launcher(&a, true, false, &skills)?;
        let mut remote = launcher(&a, true, true, &skills)?;
        let owner = local.runtime.network_identity.unwrap();
        local.skill_environment.network_identity = Some(owner);
        local.skill_environment.inventory.observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 10,
            ..Default::default()
        });
        local.runtime.skill_input.entries[0] = Some(i32::from(id));
        let recovered = local.usage.mp.value;
        assert!(local.usage.mp.sendSetMpPacket(recovered, true, &mut local.skill_environment)?);
        directed_update(&mut local, 10, true, false)?;
        let spent = local.usage.mp.value;
        assert!(spent < recovered);
        let mut packets = Vec::new();
        assert_eq!(local.apply_notifications(Some(&mut packets))?, Some(spent));
        assert_eq!(local.usage.mp.value, spent);
        let mut observed = Vec::new();
        for message in packets {
            let Some(packet) = ObjectMessage::decode(&message, [0; 2], owner, |_| None)? else {
                continue;
            };
            if matches!(packet, ObjectMessage::Mp(_) | ObjectMessage::UseSkill(_)) {
                assert!(remote.receive_object(packet, 1, &map, &mut None)?);
                observed.push(remote.usage.mp.value);
            }
        }
        assert_eq!(observed, [recovered, spent]);
        assert_eq!(remote.usage.mp.value, spent);
    }
    Ok(())
}

/// 6FD550、724CEA 真实普攻取消要求学习 74 并装备手炮，未满足条件时不扣 MP。
#[test]
fn at_launcher_roster_cannon_cancel() -> Result<()> {
    let a = archive()?;
    for (weapon, passive) in [(3, true), (3, false), (0, true)] {
        let mut p = PlayerCharacter::load_job(&a, 5, [300., 300., 0.], weapon, 0, 60, 2)?;
        let mut rows = vec![[73, 5]];
        if passive {
            rows.push([74, 1]);
        }
        p.install_skills(&a, &rows)?;
        p.runtime.skill_input.entries[0] = Some(73);
        p.update(0, &Default::default(), None)?;
        let mut keys = BindingInputContext::default();
        let mut mp = 0;
        for t in [1, 11, 21] {
            let b = &p.skill_environment.bindings;
            keys.primary
                .set_key(b.keys[&(LogicalKey::Attack as i32)].key, t == 1);
            keys.primary.set_key(b.shortcuts[0], t == 21);
            let held = p
                .skill_environment
                .bindings
                .sample(&mut keys, &mut p.runtime, true);
            p.update(t, &held, None)?;
            if t == 21 {
                let accepted = weapon == 3 && passive;
                assert_eq!(
                    p.runtime.pending_request().is_some_and(|q| q.state
                        == CharacterState::for_job(GunnerState::NormalAttackSkill)
                        && q.arguments == [1, 73]),
                    accepted
                );
            }
            p.apply_local_notifications()?;
            if t == 21 {
                assert_eq!(p.usage.mp.value < mp, weapon == 3 && passive);
            }
            if t == 11 {
                assert_eq!(p.runtime.action.state, CharacterState::NormalAttack);
                mp = p.usage.mp.value;
            }
        }
    }
    Ok(())
}

/// 6FDF20 取女枪平射、下射枪口，发射前保留实际键组。未满蓄走自身 ATK，满蓄另起 22239。
#[test]
fn at_launcher_roster_cannon() -> Result<()> {
    let a = archive()?;
    let evidence: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/at_launcher_roster.json"
    )))?;
    for (right, down, full, command) in [
        (false, false, false, false),
        (true, true, true, false),
        (true, false, true, true),
    ] {
        let learned = [[73, 5], [74, 1], [52, 3]];
        let mut p = launcher(&a, right, false, &learned)?;
        let mut peer = launcher(&a, right, true, &learned)?;
        let mut removals = 0;
        p.runtime.skill_input.entries[0] = Some(73);
        let mut keys = BindingInputContext::default();
        let mut ball = None;
        let mut blasts = 0;
        let mut fired = false;
        let mut ready = false;
        let mut guarded = [false; 2];
        let mut frozen = None;
        let mut release = false;
        for t in (1..=4001).step_by(10) {
            let b = &p.skill_environment.bindings;
            keys.primary
                .set_key(b.keys[&(LogicalKey::Down as i32)].key, down);
            // 第三轮只走原表的上、右、技能。方向键松开后应继续检查发动的技能键。
            if command {
                keys.primary
                    .set_key(b.keys[&(LogicalKey::Up as i32)].key, t == 1);
                keys.primary
                    .set_key(b.keys[&(LogicalKey::Right as i32)].key, t == 21);
                keys.primary
                    .set_key(b.keys[&(LogicalKey::Skill as i32)].key, t >= 41 && !release);
            } else {
                keys.primary
                    .set_key(b.shortcuts[0], t == 1 || full && !release);
            }
            let held = p
                .skill_environment
                .bindings
                .sample(&mut keys, &mut p.runtime, true);
            peer.update(t, &Default::default(), None)?;
            p.update(t, &held, None)?;
            relay(&mut p, &mut peer)?;
            // 71BED3 跟随拔枪那段动作。进入下一段等待 1A 时，两席都应已撤销霸体。
            for (i, side) in [&p, &peer].into_iter().enumerate() {
                let armor = side.runtime.resources.motions.object_damage_type();
                guarded[i] |= armor == Some(1);
                if side.gunner.as_ref().unwrap().aiming_cannon() {
                    assert!(guarded[i], "seat={i} t={t}");
                    assert_eq!(armor, None);
                }
            }
            if let Some(hold) = p.skill_hold(73)
                && hold.active
            {
                if command && frozen.is_none() && hold.progress > 0. && hold.progress < 1. {
                    frozen = Some((t, hold.progress));
                    p.runtime.pause_for_hit(100)?;
                    peer.runtime.pause_for_hit(100)?;
                }
                if let Some((at, progress)) = frozen
                    && t <= at + 100
                {
                    assert_eq!(hold.progress, progress);
                }
                release |= hold.progress == 1.;
            }
            for item in &p.runtime.resources.outputs {
                if let ActionOutput::SoundResource(name) = item {
                    ready |= name == "FG_CANNONBALL_GET";
                    fired |= name == "FG_CANNONBALL_FIRE";
                }
            }
            let mut messages = vec![];
            p.objects.publish_creations(1, &mut messages)?;
            for msg in messages {
                if ball.is_none() {
                    let packet = PassiveObjectPacket::decode_body(&msg.body)?;
                    assert_eq!(packet.index, 22238);
                    let offset = &evidence["geometry"]["5"]["cannon"][usize::from(down)];
                    let dx = offset[0].as_i64().unwrap() as i32;
                    let dz = offset[2].as_i64().unwrap() as i32;
                    let [x, y, z] = p.runtime.position();
                    assert_eq!(
                        packet.motion.position,
                        [x + if right { dx } else { -dx }, y, z + dz]
                    );
                    assert_eq!(packet.data[0], u8::from(full));
                    let skill = &p.runtime.skills.skills[&73];
                    assert_eq!(
                        packet.parameter,
                        skill.attack_percent(i32::from(full), None) - 100
                    );
                    assert_eq!(packet.data[1..5], skill.static_data(2, None).to_le_bytes());
                    assert!(peer.objects.instances.is_empty());
                    peer.receive_passive(packet.clone())?;
                    assert!(peer.receive_passive(packet.clone()).is_err());
                    ball = Some(packet);
                } else {
                    let packet = StationaryObjectPacket::<4>::decode_body(&msg.body)?;
                    assert_eq!(packet.index, 22239);
                    assert!(!peer.receive_cannon_explosion(packet.clone(), 2, t)?);
                    assert!(peer.receive_cannon_explosion(packet.clone(), 1, t)?);
                    assert!(!peer.receive_cannon_explosion(packet, 1, t)?);
                    blasts += 1;
                }
            }
            removals += retire(&mut p, &mut peer, t)?;
        }
        assert!(fired && ball.is_some());
        assert_eq!(frozen.is_some(), command);
        assert_eq!(guarded, [true; 2]);
        for q in [&mut p, &mut peer] {
            assert_eq!(q.runtime.action.state, CharacterState::Standing);
            assert!(!q.skill_hold(73).unwrap().active);
            assert_eq!(q.runtime.resources.motions.object_damage_type(), None);
        }
        assert!(peer.objects.instances.is_empty());
        assert_eq!(removals, 1 + blasts);
        assert_eq!(ready, full);
        assert_eq!(blasts, usize::from(full));
        assert!(p.objects.instances.is_empty());
    }
    Ok(())
}

/// 手炮物理攻击来自无所有者的 L1，普攻拔枪用 L0。分别改变两列，非手炮和损坏件不得获得加成。
#[test]
fn at_launcher_roster_weapon_mastery() -> Result<()> {
    use crate::character::equipment::EquipmentRules;
    use dnf_protocol::player::EquippedItem;
    use dnf_pvf::{character::Document, equipment::Catalog};
    let a = archive()?;
    let (_, doc) = Document::for_job(&a, 5)?;
    let catalog = Catalog::load_runtime(&a)?;
    let rules = EquipmentRules::load(&a)?;
    let measure = |id, durability, delta: [i32; 2]| -> Result<(i32, f32)> {
        let mut p = player_for(&a, 5)?;
        let worn = [EquippedItem {
            slot: 9,
            id,
            durability,
            look: id,
            additional: 0,
            attribute: 0,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        }];
        let mut gear = rules.collect(&a, &catalog, 5, &worn)?;
        gear.install_modifiers(&mut p.skill_environment.modifier);
        p.install_skills_with_equipment(&a, &[[52, 2]], &gear.common.skills)?;
        let s = p.runtime.skills.skills.get_mut(&52).unwrap();
        for (column, increment) in delta.into_iter().enumerate() {
            s.data.level_info[column][s.level as usize - 1] += increment;
        }
        gear.refresh_mastery(&mut p)?;
        gear.apply(&mut p.runtime.attributes)?;
        p.change_weapon(&a, &doc, gear.weapon_index()?)?;
        gear.install_attacks(&mut p.runtime.resources);
        EquipmentRules::install_worn_weapon_data(&catalog, &worn, &mut p)?;
        p.refresh_attributes()?;
        let mut keys = BindingInputContext::default();
        let b = &mut p.skill_environment.bindings;
        keys.primary
            .set_key(b.keys[&(LogicalKey::Attack as i32)].key, true);
        let held = b.sample(&mut keys, &mut p.runtime, true);
        p.update(1, &held, None)?;
        p.apply_local_notifications()?;
        assert_eq!(p.runtime.action.state, CharacterState::NormalAttack);
        Ok((
            p.runtime.movement.animation_rate,
            p.runtime.attributes.weapon_attack[0].multiplier,
        ))
    };
    let (draw, power) = measure(32257, 1, [0, 0])?;
    let fast = measure(32257, 1, [300, 0])?;
    let stronger = measure(32257, 1, [0, 300])?;
    assert!(fast.0 > draw && fast.1 == power);
    assert!(stronger.1 > power && stronger.0 == draw);
    for (weapon, durability) in [(31032, 1), (32257, 0)] {
        assert_eq!(
            measure(weapon, durability, [0, 0])?,
            measure(weapon, durability, [300, 300])?
        );
    }
    Ok(())
}
