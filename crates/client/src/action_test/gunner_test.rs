//! 男女神枪手桌面宽屏回放。技能、装备、对象、粒子与图层均由正式角色和场景推进。
use super::*;
use dnf_game::{
    character::{StateRequest, input::LogicalKey, state::CharacterState},
    jobs::gunner::GunnerState,
};
use std::collections::BTreeSet;
#[path = "gunner/at_ranger_dance_test.rs"]
mod at_ranger_dance;

/// 左右两向检查枪神起手、走射、空射和全部发射物的释放。
#[test]
fn gunner_ranger_awakening_render() -> Result<()> {
    replay(2, &[(64, false)], None)
}

/// 宽屏两侧检查格挡、反击攻击框、双枪旋转及回收，触点续按另在触控回放中验证。
#[test]
fn gunner_ranger_hawk_render() -> Result<()> {
    for job in [2,5] {
        replay(job,&[(10,false),(26,false),(51,false)],None)?;
    }
    Ok(())
}

/// 移动射击和多重爆头逐一取两侧的枪口、身体和范围退场，手炮的多重爆头列为零。
#[test]
fn gunner_ranger_rapid_render()->Result<()> {
    for job in [2,5] { replay(job,&[(15,false),(72,false)],None)?; }
    Ok(())
}
#[path = "gunner/boost_test.rs"]
mod boost;
#[path = "gunner/spitfire_test.rs"]
mod spitfire;
#[path = "gunner/launcher_test.rs"]
mod launcher;
#[path = "gunner/at_launcher_laser_test.rs"]
mod at_launcher_laser;
#[path = "gunner/at_launcher_grenade_test.rs"]
mod at_launcher_grenade;
#[path = "gunner/at_launcher_roster_test.rs"]
mod at_launcher_roster;

/// 两方向、五件实装武器分别经过拔枪、发射、结束及附层退场。回头一击的枪口必须反向。
#[test]
fn gunner_ranger_shot_render() -> Result<()> {
    for job in [2,5] {
        replay(job,&[(5,false),(11,false),(20,false),(60,false)],None)?;
        replay(job,&[(11,false),(20,false)],Some(LogicalKey::Down))?;
    }
    Ok(())
}

/// 男女枪手在相同输入、同一套 EQU 和地图下回放，分别写入自己的目录。
macro_rules! gunner_replays {
    ($job:literal, $melee:ident, $common:ident, $heavy:ident, $boost:ident, $aim:ident) => {
        /// 复用三个踢技的主动入口，起身回旋只设置受击起点，等待实际恢复窗口。
        #[test]
        fn $melee() -> Result<()> {
            replay(
                $job,
                &[(3, false), (4, false), (7, false), (8, false)],
                None,
            )
        }
        /// 抓取连射与浮空弹的普通弹和银弹。
        #[test]
        fn $common() -> Result<()> {
            replay(
                $job,
                &[(6, false), (6, true), (47, false), (47, true)],
                None,
            )
        }
        /// 手雷经过装填和爆炸，BBQ 经过抓取。
        #[test]
        fn $heavy() -> Result<()> {
            replay(
                $job,
                &[(12, false), (13, false), (14, false), (56, false)],
                None,
            )
        }
        /// 施放增益后继续执行攻击、跳射和跑动滑铲。
        #[test]
        fn $boost() -> Result<()> {
            replay($job, &[(30, false), (33, false), (37, false)], None)
        }
        /// 拔枪期间用方向键改变弹道。
        #[test]
        fn $aim() -> Result<()> {
            replay($job, &[(47, false), (47, true)], Some(LogicalKey::Down))?;
            replay($job, &[(12, false)], Some(LogicalKey::Up))
        }
    };
}
gunner_replays!(
    2,
    gunner_melee_render,
    gunner_common_render,
    gunner_heavy_render,
    gunner_boost_render,
    gunner_aim_render
);
gunner_replays!(
    5,
    at_gunner_melee_render,
    at_gunner_common_render,
    at_gunner_heavy_render,
    at_gunner_boost_render,
    at_gunner_aim_render
);

/// 保留从创建到移出世界的对象身份。死亡标记本身不算已回收。
#[derive(Default)]
struct Census {
    peak: [usize; 4],
    generators: usize,
    attached: usize,
    ids: BTreeMap<u32, BTreeSet<u32>>,
}

/// 逐帧记录对象世界、图形粒子和跟随层，排除不在场景内的资源缓存。
impl Census {
    /// 指定命中可在同一 tick 内消费，命中前和粒子更新后分别记录。
    fn sample(&mut self, p: &PlayerCharacter) -> [usize; 4] {
        for o in &p.objects.instances {
            self.ids.entry(o.definition.index).or_default().insert(o.id);
        }
        let counts = [
            p.objects.instances.len(),
            p.particles.particles.len(),
            p.objects.effects.len(),
            // 主体追随层及留在原位置的附加动画都必须自然退场。
            p.effects.following.len() + p.effects.stationary.len(),
        ];
        for (v, n) in self.peak.iter_mut().zip(counts) {
            *v = (*v).max(n);
        }
        self.generators = self
            .generators
            .max(p.particles.generator_count_with_objects(&p.objects));
        self.attached = self
            .attached
            .max(p.effects.animations.iter().filter(|a| a.attached).count());
        counts
    }
}

/// 同一份回放按所选方向发送按键。各类枪械共享计时、对照帧、清场检查。
fn replay(job_id: u8, cases: &[(i32, bool)], aim: Option<LogicalKey>) -> Result<()> {
    replay_profile(job_id,cases,aim,false)
}

/// 枪炮师复用同一角色、地图、动画及实际裁剪对照，只替换转职、技能和手炮装配。
fn replay_profile(job_id:u8,cases:&[(i32,bool)],aim:Option<LogicalKey>,launcher:bool)->Result<()>{
    let direction = match aim {
        Some(LogicalKey::Down) => "-down",
        Some(LogicalKey::Up) => "-up",
        _ => "",
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("dungeon-noirpera-apc-resources.json")?;
    assets.mount("town-area-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let catalog = assets.equipment()?;
    let rules = dnf_game::character::equipment::EquipmentRules::load(&assets.pvf)?;
    let output = std::env::var_os(if launcher && job_id==5 {"DNF_AT_LAUNCHER_FRAMES"} else if launcher {"DNF_LAUNCHER_FRAMES"} else if job_id == 5 {
        "DNF_AT_GUNNER_FRAMES"
    } else {
        "DNF_GUNNER_FRAMES"
    })
    .map(std::path::PathBuf::from);
    if let Some(dir) = &output {
        std::fs::create_dir_all(dir)?;
    }
    for &(skill, silver) in cases {
        for kind in 0..5 {
            if launcher && kind!=3 { continue; }
            if matches!(skill,10|26|51) && kind!=0 {continue;}
            if matches!(skill,64|72) && kind==3 {continue;}
            for right in [true, false] {
                let mut retained = Canvas::desktop()?;
                assert_eq!([retained.width, retained.height], [854, 480]);
                let mut game = ActionTest::load(&mut assets, job_id)?;
                // 西海岸第六区域取自现有宽屏回放。MAP 有五列图块，禁止在两侧补黑。
                game.world = TownScene::enter(
                    &mut assets,
                    dnf_protocol::town::AreaState {
                        actor_id: 1,
                        town: 3,
                        area: 6,
                        position: [535, 302],
                        direction: 5,
                    },
                )?;
                assert!(game.world.mobile_wide);
                let [x, y] = game.world.entry.position;
                let position = [f32::from(x), f32::from(y), 0.];
                // 按与换装回放相同的五件 EQU 安装数值和外观。
                let id = [31090, 31337, 31951, 32257, 31709][kind];
                let worn = [dnf_protocol::player::EquippedItem {
                    slot: 9,
                    id,
                    additional: 0,
                    attribute: 0,
                    durability: 1,
                    look: id,
                    enchant: 0,
                    enhance_type: 0,
                    enhance_value: 0,
                    avatar_sockets: vec![],
                }];
                let mut bonuses = rules.collect(&assets.pvf, &catalog, job_id, &worn)?;
                assert_eq!(bonuses.weapon_index()?, kind);
                let ranger = matches!(skill,5|9|10|11|15|20|26|51|60|64|72);
                // 觉醒位保留在角色档案，CHR 的五列属性与正式加载一样只取转职编号。
                let mut ch = game.appearance.character.clone();
                ch.level = 60;
                ch.growth = if launcher { 2 } else if skill == 64 { 0x11 } else { u8::from(ranger) };
                let mut actor = PlayerCharacter::load_job(
                    &assets.pvf, job_id, position, kind, 0, 60, ch.grow_type(),
                )?;
                bonuses.install_modifiers(&mut actor.skill_environment.modifier);
                let mut learned=vec![
                        [3, 5],
                        [4, 5],
                        [7, 5],
                        [8, 1],
                        [27, 1],
                        [33, 1],
                        [37, 1],
                        [6, 5],
                        [12, 5],
                        [13, 5],
                        [14, 5],
                        [56, 1],
                        [30, 1],
                        [47, 5],
                    ];
                if launcher { launcher::setup(&mut actor,&mut learned); } else if matches!(skill,9|10|15|26|51|64|72) {
                    learned.extend([[skill as u8, 1], [11, 5]]);
                    actor.skill_environment.inventory.observe(&dnf_protocol::inventory::Item {
                        slot: 169, id: 3037, additional: 5, ..Default::default()
                    });
                } else if ranger {learned.extend([[5,10],[11,4],[20,1],[22,5],[23,1],[60,3]]);}
                actor.install_skills_with_equipment(
                    &assets.pvf,&learned,
                    &bonuses.common.skills,
                )?;
                bonuses.refresh_mastery(&mut actor)?;
                bonuses.apply(&mut actor.runtime.attributes)?;
                dnf_game::character::equipment::EquipmentRules::install_worn_weapon_data(
                    &catalog, &worn, &mut actor,
                )?;
                bonuses.install_attacks(&mut actor.runtime.resources);
                actor.refresh_attributes()?;
                actor.runtime.resources.facing = if right {
                    MovementDirection::Right
                } else {
                    MovementDirection::Left
                };
                actor.particles.set_effect_rate(2);
                actor.runtime.damage.clock = || 0;
                actor.runtime.network_identity = Some([0, 1]);
                actor.objects.install_scene([0, 1], false, [].into());
                let weapon = ch
                    .appearance
                    .iter_mut()
                    .find(|a| a.slot == 9)
                    .context("missing weapon")?;
                weapon.item = id;
                weapon.look = id;
                game.appearance = TestAppearance::prepare(&mut assets, &mut actor, ch)?;
                game.actor = actor;
                if matches!(skill, 6 | 14) {
                    game.enable_hit_target(&mut assets, 0, true, 0)?;
                    let t = &mut game.hit.as_mut().unwrap().target.runtime;
                    // HP 写入会按上限钳制，装备实枪后测试受体也要能承受完整连射。
                    t.attributes.set_base("[hp max]", 100000)?;
                    t.assign_hp(100000, true);
                    t.physics.axes[0].position = position[0] + if right { 45. } else { -45. };
                }

                let prefix = format!(
                    "{skill}-{kind}-{}-{}{direction}",
                    u8::from(silver),
                    u8::from(right)
                );
                let shortcut = if skill == 8 {
                    3
                } else if silver {
                    30
                } else {
                    skill
                };
                // 不删除原首格的膝撞。受击时允许表仍须关闭与复仇反击共用的 Z 指令。
                let entries = &mut game.actor.runtime.skill_input.entries;
                let index = entries.iter().position(|s| *s == Some(shortcut)).context("missing gunner shortcut")?;
                entries.swap(0, index);
                game.actor
                    .update(0, &Default::default(), Some(game.world.collision_map()))?;
                if skill == 26 {
                    game.actor.receive_state(&StateRequest {
                        state: CharacterState::Knockback, arguments: vec![4,100,0,2,0], priority: 3, sent: true,
                    })?;
                }
                if skill == 8 {
                    game.actor.receive_state(&StateRequest {
                        state: CharacterState::Damage,
                        arguments: vec![4, 2, 0, 0, 0],
                        priority: 0,
                        sent: false,
                    })?;
                }
                let mut input = BindingInputContext::default();
                let mut boost = boost::Boost::default();
                let mut census = Census::default();
                let mut at_bomb_stages = [false;4];
                let mut desperado = [false; 3];
                let mut gun_layers = BTreeSet::new();
                let mut down_frames = [false; 2];
                let mut silver_hits = Vec::new();
                let mut grabbed = false;
                let mut active = false;
                let mut rising = false;
                let mut frames = Vec::new();
                let mut focus = None;
                let mut flash = None;
                let mut impact = None;
                let mut drew_weapon = false;
                let mut visible_peak = 0;
                let mut settled = None;
                let mut completed = false;
                // 回旋踢在按下的同一帧就有攻击框，额外保留一帧按键前的站姿。
                let start = if silver {
                    1201
                } else if skill == 3 {
                    21
                } else {
                    1
                };
                let at_launcher = launcher && job_id == 5;
                let mut laser_stages = at_launcher_laser::Stages::default();
                let end = if at_launcher && skill == 62 {
                    let s = &game.actor.runtime.skills.skills[&62];
                    8001 + s.level_data(0, s.level, Some(&mut game.actor.skill_environment.modifier))
                } else if skill == 64 {
                    // 与双端状态回放相同，给两轮满速走射及未续按的整轮空射留足时间。结束仍按实际退场判定。
                    30001
                } else if launcher && skill == 54 { 16001 } else { 8001 };
                for now in (1..=end).step_by(20) {
                    let p = &mut game.actor;
                    if silver && now == start {
                        let entries = &mut p.runtime.skill_input.entries;
                        let index = entries.iter().position(|s| *s == Some(skill)).context("missing silver shot")?;
                        entries.swap(0, index);
                    }
                    if matches!(skill, 30 | 33 | 37) {
                        boost::input(skill, now, p, &mut input)?;
                    } else {
                        let press = if skill == 8 {
                            let now_open = !rising
                                && p.runtime.action.state == CharacterState::Damage
                                && p.runtime.skills.skills[&3].enabled_for_state;
                            rising |= now_open;
                            now_open
                        } else {
                            (silver && now == 1)
                                || now == start
                                || launcher && if at_launcher && matches!(skill, 39 | 71) {
                                    laser_stages.holding(skill)
                                } else { launcher::pressed(skill,now) }
                                || skill == 13 && now < 1300
                                || skill == 56 && now == 1601
                        };
                        input
                            .primary
                            .set_key(p.skill_environment.bindings.shortcuts[0], press);
                    }
                    if skill == 64 {
                        let key = p.skill_environment.bindings.keys[&(LogicalKey::Attack as i32)].key;
                        input.primary.set_key(key, now > start && now % 80 == 1 && !desperado[2]);
                    }
                    if skill==15 {
                        for (key,down) in [(LogicalKey::Attack,now==61 || now==461),(LogicalKey::Jump,now==901)] {
                            input.primary.set_key(p.skill_environment.bindings.keys[&(key as i32)].key,down);
                        }
                    }
                    if let Some(key) = aim {
                        let v = &p.skill_environment.bindings.keys[&(key as i32)];
                        let aim_now =
                            now > start && p.runtime.action.state != CharacterState::Standing;
                        input.primary.set_key(v.key, aim_now);
                    }
                    let held =
                        p.skill_environment
                            .bindings
                            .sample(&mut input, &mut p.runtime, true);
                    p.update(now, &held, Some(game.world.collision_map()))
                        .with_context(|| format!("update {prefix} t={now}"))?;
                    p.apply_local_notifications()?;
                    census.sample(p);
                    if let Some(hit) = &mut game.hit {
                        hit.update(now, game.world.collision_map())?;
                        let before = hit.notifications.len();
                        hit.check_attack(p, game.world.collision_map())?;
                        if skill == 6 && silver {
                            // 679C74 只给有效命中生成 42006，避开试探、冲击波及子攻击的通知。
                            for packet in &hit.notifications[before..] {
                                if let Some(source) = p.objects.instances.iter().find(|o| {
                                    o.local_identity() == packet.attacker && o.silver_bullet()
                                }) {
                                    silver_hits.push((source.id, packet.stuck));
                                }
                            }
                        }
                        let t = &hit.target.runtime;
                        if skill == 6
                            && p.grab_target().is_some()
                            && t.action.state == CharacterState::Down
                            && let Some(actor) = p.runtime.resources.motions.motion_snapshot()
                            && (job_id == 5 || actor.frame > 2)
                        {
                            let (key, anim) = t.resources.motions.getCurrentAnimation().unwrap();
                            assert_eq!(
                                key.action,
                                dnf_game::character::action_entry::ActionMotion::DamageDown
                            );
                            // 5D4D80 试探动作和后跳第 2 帧初次进入时定位到落地起帧。
                            // 回放按 20 毫秒连续推进，切到第 2 帧时仍在 70 毫秒门内。
                            let landing = if job_id == 5 {
                                let motions = &p.runtime.resources.motions;
                                let shooting = motions.body_motion(
                                    dnf_game::character::action_entry::ActionMotion::Extra,
                                    13,
                                );
                                shooting != motions.getCurrentAnimation().map(|(key, _)| key)
                                    || actor.frame == 2
                            } else {
                                actor.frame == 10
                            };
                            let at = if landing {
                                t.damage.frames.landing_start as usize
                            } else {
                                anim.clip.frames.len() - 1
                            };
                            assert_eq!(
                                anim.frame,
                                Some(at),
                                "kind {kind} t={now} owner={}",
                                actor.frame
                            );
                            down_frames[usize::from(landing)] = true;
                        }
                        hit.advance_effects(&mut assets, now)?;
                    }
                    p.advance_particles(&assets.pvf)?;

                    let laser_frame = at_launcher && laser_stages.observe(skill, p);
                    let ready = boost.observe(skill, now, p)? && !(at_launcher && laser_stages.pending(skill));
                    let counts = census.sample(p);
                    let state = p.runtime.action.state;
                    let job = state.job::<GunnerState>();
                    let new_phase = if skill == 64 {
                        let was = desperado;
                        desperado[0] |= job == Some(GunnerState::Desperado);
                        desperado[1] |= job == Some(GunnerState::WalkShoot);
                        desperado[2] |= p.runtime.position()[2] > 0;
                        was != desperado
                    } else {false};
                    let attached = p.effects.animations.iter().filter(|a| a.attached).count();
                    let generators = p.particles.generator_count_with_objects(&p.objects);
                    grabbed |= p.grab_target().is_some();
                    if now >= start {
                        active |= match skill {
                            3 | 8 => job == Some(GunnerState::Windmill),
                            4 => job == Some(GunnerState::AerialKnee),
                            7 => job == Some(GunnerState::FastKnee),
                            9 => job == Some(GunnerState::RandomShoot),
                            6 => job == Some(GunnerState::TreadShoot),
                            12..=14 => job == Some(GunnerState::SubWeapon),
                            47 => state == CharacterState::NormalAttack,
                            56 => job == Some(GunnerState::ReloadGrenade),
                            _ => state != CharacterState::Standing,
                        };
                    }
                    let draw_frame = launcher && !drew_weapon
                        && if job_id==5 { at_launcher_roster::draw_frame(p) } else {
                            p.effects.animations.iter().any(|e|e.attached && e.path.ends_with("/hitonsubweapon.ani"))
                                && !p.runtime.resources.motions.current_attack_boxes().is_empty()
                        };
                    drew_weapon |= draw_frame;
                    let first_flash = flash.is_none()
                        && p.effects.following.iter().any(|e| {
                            e.path.contains("/shooteffect/")
                                && e.variation == [0, if silver || skill == 30 { 3 } else { 4 }]
                        });
                    if first_flash {
                        if matches!(skill, 5 | 11 | 20) {
                            assert_eq!(kind==0,p.effects.following.iter().any(|e|e.path.contains("/reducerevolverdelay")),"{prefix}");
                            assert_eq!(skill!=11,p.effects.following.iter().any(|e|e.path.contains("/headshot")),"{prefix}");
                        }
                        flash = Some(now);
                    }
                    let has = |index| {
                        p.objects
                            .instances
                            .iter()
                            .any(|o| o.definition.index == index)
                    };
                    // 以攻击框、枪口、抛壳或爆炸阶段取对比帧。各枪拔枪速度不一样。
                    let key = focus.is_none()
                        && active
                        && match skill {
                            3 | 4 | 7 | 8 => !p
                                .runtime
                                .resources
                                .motions
                                .current_attack_boxes()
                                .is_empty(),
                            9 => at_ranger_dance::shooting(p),
                            10 => job==Some(GunnerState::BulletGuard),
                            26 => !p.runtime.resources.motions.current_attack_boxes().is_empty(),
                            51 => has(22254),
                            15 => p.effects.following.iter().any(|e|e.path.contains("walkshoot/shoot") || e.path.contains("/shooteffect/")),
                            72 => p.objects.effects.iter().any(|e|e.path.ends_with("/multiheadshot/range.ani")) && p.objects.effects.iter().any(|e|e.path.ends_with("/multiheadshot/shoot.ani")),
                            5 | 6 | 11 | 20 | 30 | 33 | 47 => first_flash,
                            60 => state == CharacterState::Buff,
                            64 => desperado[1] && !p.objects.instances.is_empty(),
                            12 => {
                                has(if aim.is_some() { 22202 } else { 22200 })
                                    && (job_id == 5 || counts[1] > 0)
                            }
                            13 => p.objects.instances.iter().any(|o| {
                                o.definition.index == 22201
                                    && o.animation_path().ends_with("/fire_loop.ani")
                            }),
                            14 => has(22217),
                            45 | 75 if at_launcher => at_launcher_grenade::focus(skill, p),
                            _ if launcher => launcher::focus(skill,p),
                            37 => {
                                state == CharacterState::DashAttack
                                    && p.effects.animations.iter().any(|e| {
                                        e.attached && e.path.ends_with("/aerialdashattack.ani")
                                    })
                            }
                            56 => p.objects.instances.iter().any(|o| {
                                o.definition.index == 22219 && o.received_state == Some(4)
                            }),
                            _ => false,
                        };
                    if key {
                        focus = Some(now);
                        assert_eq!(
                            p.runtime.resources.facing == MovementDirection::Right,
                            right ^ (skill==20),
                            "{prefix} changed facing"
                        );
                    }
                    // 下射和跳射在发射后单独追踪原弹退场的第一帧。弩箭独立播放，不能与弹体一起消失。
                    let impact_frame = (skill == 33 || (skill == 47 && aim.is_some()))
                        && impact.is_none()
                        && flash.is_some_and(|t| now > t)
                        && p.objects.instances.is_empty();
                    if impact_frame {
                        impact = Some(now);
                        if kind == 4 {
                            let tail = if silver {
                                "/hiteffect/silverbowgun.ani"
                            } else {
                                "/hiteffect/normalbowgun.ani"
                            };
                            let arrows = p
                                .objects
                                .effects
                                .iter()
                                .filter(|e| e.path.ends_with(tail))
                                .collect::<Vec<_>>();
                            assert_eq!(
                                arrows.len(),
                                1,
                                "{prefix} missing or duplicate arrow on ground t={now}"
                            );
                            assert_eq!(arrows[0].right, right);
                        }
                    }
                    let idle = active
                        && ready
                        && now >= start
                        && state == CharacterState::Standing
                        && (skill != 56 || census.ids.contains_key(&22219))
                        && counts == [0; 4]
                        && generators == 0
                        && attached == 0
                        && p.grab_target().is_none();
                    // 多推进一段空闲时间，捕获动作结束后才提交的发射和注销。
                    if !idle {
                        settled = None;
                    }
                    let ended = idle && now - *settled.get_or_insert(now) >= 200;
                    // 弹壳生成和旧粒子退场可以落在同一 tick，画面只取两者都完成后的峰值。
                    let new_peak = counts[1] > visible_peak;
                    visible_peak = visible_peak.max(counts[1]);
                    let bomb_point = if launcher && matches!(skill,45|75) {
                        at_launcher_grenade::capture(skill,p,&mut at_bomb_stages)
                    } else { None };
                    if key
                        || new_phase
                        || bomb_point.is_some()
                        || draw_frame
                        || laser_frame
                        || first_flash
                        || impact_frame
                        || new_peak
                        || now == 1
                        || now == start
                        || now % 240 == 121 && !(at_launcher && skill == 62 && now > 2200)
                        || ended
                    {
                        let mut scene = game
                            .map_scene(&mut assets)
                            .with_context(|| format!("scene {prefix} t={now}"))?;
                        assert!(scene.mobile_wide);
                        if skill == 64 {
                            let slot = game.appearance.character.slot;
                            for back in [true, false] {
                                for (index, ..) in game.actor.desperado_guns(back) {
                                    let handle = scene.find(&format!("desperado-gun-{slot}-{index}"))?;
                                    assert!(scene.players[handle.index()].as_ref()
                                        .is_some_and(|clock| clock.image_override.is_some()), "{prefix} t={now}");
                                    gun_layers.insert(index);
                                }
                            }
                        }
                        retained.begin_frame();
                        scene.render_frame(&mut assets, &mut font, &mut retained)?;
                        retained.finish_frame();
                        let mut full = Canvas::desktop()?;
                        scene.render(&mut assets, &mut font, &mut full)?;
                        assert!(full.pixels == retained.pixels, "{prefix} partial t={now}");
                        if key || bomb_point.is_some() || laser_frame || impact_frame || ended || now == 1 {
                            for x in [0, full.width - 1] {
                                assert!(
                                    full.pixels
                                        .chunks_exact(full.width)
                                        .any(|row| row[x] != full.pixels[x]),
                                    "{prefix} blank edge x={x} t={now}"
                                );
                            }
                            // 弹体、枪口和手雷爆炸离角色较远时，单独验证其所在的裁剪区。
                            let mut point = game.actor.runtime.position();
                            if let Some(origin) = bomb_point {
                                point = origin;
                            } else if (key || laser_frame) && let Some(o) = game.actor.objects.instances.first() {
                                point = o.position();
                            } else if impact_frame
                                && let Some(e) = game.actor.objects.effects.first()
                            {
                                point = e.position;
                            }
                            let [cx, cy] = game
                                .world
                                .screen_position(point, dnf_pvf::town::Layer::Normal);
                            let left = -full.ime_origin_x();
                            let rect = [
                                (cx - 100).clamp(left, left + full.width as i32 - 200),
                                (cy - 160).clamp(0, 260),
                                200,
                                220,
                            ];
                            crate::dungeon::wide_effects_test::check_region(
                                &mut scene,
                                &mut assets,
                                &mut font,
                                &full,
                                rect,
                            )?;
                        }
                        if let Some(dir) = &output {
                            full.save(&dir.join(format!("{prefix}-{now}.png")))?;
                        }
                        frames.push(json!({"t":now,"counts":counts,"generators":generators,"layers":attached,
                        "effects":game.actor.objects.effects.iter().map(|e|e.path).collect::<Vec<_>>(),
                        "state":state.native_code(),"objects":game.actor.objects.instances.iter().map(|o|o.definition.index).collect::<Vec<_>>()}));
                    }
                    if ended {
                        completed = true;
                        break;
                    }
                }
                assert!(
                    completed && focus.is_some(),
                    "{prefix} active={active} focus={focus:?} flash={flash:?} obj={:?} peak={:?} last={:?}",
                    census.ids,
                    census.peak,
                    frames.last()
                );
                if launcher && matches!(skill, 12 | 13 | 36 | 40) {
                    assert!(drew_weapon, "{prefix} no subweapon draw contact frame");
                }
                if launcher && skill == 73 {
                    // 该回放按住至满蓄。提前丢失发动键也会发射 22238，必须再核对子物件。
                    for id in [22238, 22239] {
                        assert_eq!(census.ids.get(&id).map_or(0, BTreeSet::len), 1, "{prefix} object={id}");
                    }
                }
                if skill == 60 {
                    assert!(game.actor.runtime.common_skills.active(60), "{prefix} buff");
                }
                if skill == 64 {
                    assert_eq!(desperado, [true; 3], "{prefix}");
                    assert!(gun_layers.contains(&0), "{prefix} no equipped gun layer");
                }
                if at_launcher { laser_stages.check(skill); }
                if skill == 8 {
                    assert!(rising);
                }
                if matches!(skill, 5 | 6 | 9 | 11 | 15 | 20 | 30 | 33 | 47 | 72) {
                    let mode = if skill == 33 {
                        2
                    } else {
                        u32::from(aim.is_some())
                    };
                    let shot = 22001 + 3 * kind as u32 + mode;
                    assert!(
                        census.ids.contains_key(&shot),
                        "{prefix} expected {shot} got {:?}",
                        census.ids
                    );
                }
                if skill == 33 || (skill == 47 && aim.is_some()) {
                    assert!(impact.is_some(), "{prefix} bullet did not leave");
                }
                if skill == 6 {
                    assert_eq!(down_frames, [true; 2], "{prefix}");
                }
                if matches!(skill, 6 | 30 | 33 | 47) {
                    assert!(flash.is_some(), "{prefix}");
                }
                if matches!(skill, 3 | 4 | 7 | 8 | 37) {
                    assert!(
                        census.ids.is_empty(),
                        "{prefix} unexpected objects {:?}",
                        census.ids
                    );
                }
                if let Some(index) = match skill {
                    6 => Some(22207),
                    13 => Some(22201),
                    56 => Some(22219),
                    _ => None,
                } {
                    assert_eq!(census.ids[&index].len(), 1, "{prefix}");
                }
                if launcher && matches!(skill,45|75) {
                    at_launcher_grenade::check(skill,&mut game.actor,&census,at_bomb_stages);
                }
                if let Some(hit) = game.hit.as_ref() {
                    assert!(
                        grabbed && hit.notifications.len() > 1,
                        "{prefix} grab or contact missing"
                    );
                }
                if skill == 6 && silver {
                    let shot = 22001 + 3 * kind as u32;
                    let ids = silver_hits.iter().map(|v| v.0).collect::<BTreeSet<_>>();
                    assert_eq!(ids, census.ids[&shot], "{prefix} {silver_hits:?}");
                    assert_eq!(ids.len(), silver_hits.len(), "{prefix} duplicate hit");
                    assert_eq!(
                        census.ids.get(&42006).map_or(0, BTreeSet::len),
                        silver_hits.iter().filter(|v| !v.1).count(),
                        "{prefix} {silver_hits:?}"
                    );
                }
                if let Some(dir) = &output {
                    let mut report = json!({"job":job_id,"skill":skill,"kind":kind,"weapon":id,"right":u8::from(right),"silver":u8::from(silver),
                    "direction":direction,"silver_hits":silver_hits,"visible_peak":visible_peak, "peak":census.peak,"end":census.sample(&game.actor),"objects":census.ids,
                    "generators":census.generators,"generators_end":game.actor.particles.generator_count_with_objects(&game.actor.objects),
                    "layers":census.attached,"layers_end":game.actor.effects.animations.iter().filter(|a|a.attached).count(),
                    "focus":focus,"flash":flash,"impact":impact,"frames":frames,"settled":settled});
                    if !laser_stages.0.is_empty() {
                        report["launcher_stages"] = json!(&laser_stages.0);
                    }
                    fs::write(
                        dir.join(format!("{prefix}.json")),
                        serde_json::to_vec_pretty(&report)?,
                    )?;
                }
            }
        }
    }
    Ok(())
}
