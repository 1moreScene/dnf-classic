//! CNBubbleBullet、CNSteamChaser 和 CNDarkCloud 的原生状态机，共用实际场景与公共命中/预警。
use dnf_pvf::equipment::change_status as stat;
use crate::character::damage::FallKind;
use crate::global::animation::IsEnd;
use crate::global::attack::GetAttackType;
use crate::global::object::GetState;
use super::*;
#[cfg(test)]
#[path = "vapor/vapor_test.rs"]
mod tests;

/// 活动对象的原生虚接口快照；状态、身高和睡眠不能由 Candidate 的图像名推测。
#[derive(Clone, Copy)]
pub(crate) struct NativeTarget {
    pub candidate: Candidate,
    pub state: i32,
    pub height: i32,
    pub sleeping: bool,
    pub grabbable: bool,
}

/// 原生派生类交给实际受体控制端的请求，保留 +2A0 的优先级、强制与诊断实参。
pub(crate) struct NativeTargetCommand {
    pub target: Key,
    pub action: NativeTargetAction,
}

pub(crate) enum NativeTargetAction {
    FireballCounter { started: i32 },
    /// 元素抗性附加使用自己的原类别，清理不能误删普通 CNChangeStatus。
    ElementTolerance { change:Option<dnf_pvf::equipment::ChangeStatus>,sound:Option<&'static str> },
    /// +424 在受体控制席上独立计算等级差、抗性与概率，成功后才通过 +428 下发。
    TryActiveStatus {
        slot: crate::attack::AttackActiveStatus,
        source: crate::character::active_status::ActiveStatusSource,
    },
    /// +42C 直接安装与 +428 控制端请求必须分开，光环的完整持续时间不能先经 0E 截短。
    ActiveStatus {
        slot: crate::attack::AttackActiveStatus,
        source: crate::character::active_status::ActiveStatusSource,
        request: bool,
    },
    State {
        state: u8,
        arguments: Vec<i32>,
        priority: i32,
        force: bool,
        diagnostic: i32,
        submit: bool,
    },
    Hp {
        value: i32,
        damage: i32,
        number: bool,
    },
    NativeChange {
        source: Key,
        category: i32,
        changes: Vec<dnf_pvf::equipment::ChangeStatus>,
    },
    Position {
        position: [i32; 3],
        forced: bool,
    },
}

/// 4FAF50 的手动接触点没有 ANI 判交；两个原整数门保留给公共命中分派解释。
pub(crate) struct NativeHit {
    pub target: Key,
    pub contact: crate::collision::CollisionBox,
    pub flags: [i32; 2],
}

pub(super) struct Cloud {
    pub(super) motions: Vec<AttachedClip>,
    pub(super) warning: warning::MonsterWarning,
    pub(super) bolt: Arc<ObjectDefinition>,
    pub(super) level: i32,
}

pub(super) struct CloudState {
    pub(super) stage: usize,
    pub(super) checked: i32,
    pub(super) created: i32,
    pub(super) shots: Vec<Candidate>,
}

pub(super) struct Bubble {
    motions: Vec<AttachedClip>,
}

pub(super) struct BubbleState {
    stage: usize,
    changed: i32,
    target: Option<Key>,
    removed: bool,
}

pub(super) struct Steam {
    particles: Vec<(Arc<crate::particle_scene::GraphicSource>, [i32; 3])>,
}

pub(super) struct SteamState {
    selected: bool,
    target: Option<Key>,
    checked: i32,
    applied: bool,
    removed: bool,
    emitters: Vec<Emitter>,
}

impl Steam {
    /// 6C6800 为每份 string data 建立独立粒子及保存原始创建偏移，未改动原 PTL 文档。
    pub(super) fn load(
        pvf: &Archive,
        owner: &str,
        doc: &PassiveObjectDocument,
    ) -> Result<Arc<Self>> {
        ensure!(doc.int_data.len() >= 5, "incomplete CNSteamChaser");
        let particles = doc
            .string_data
            .iter()
            .map(|name| {
                let path = relative(owner, name)?;
                let p = crate::global::particle::GetParticleInfo(pvf, &path)?;
                Ok((
                    crate::global::particle::CreateParticleCreater(pvf, &path)?,
                    p.creation_pos,
                ))
            })
            .collect::<Result<_>>()?;
        Ok(Arc::new(Self { particles }))
    }
}

impl Bubble {
    /// 607100/6C1F00 需要四个整数和三段 ETC 动作，原空 ATK 仍持有公共攻击属性实例。
    pub(super) fn load(
        pvf: &Archive,
        owner: &str,
        doc: &PassiveObjectDocument,
    ) -> Result<Arc<Self>> {
        ensure!(
            doc.motions.len() >= 3 && doc.int_data.len() >= 4,
            "incomplete CNBubbleBullet"
        );
        Ok(Arc::new(Self {
            motions: doc
                .motions
                .iter()
                .take(3)
                .map(|p| AttachedClip::load(pvf, owner, p, 0, 0))
                .collect::<Result<_>>()?,
        }))
    }
}

impl Cloud {
    /// 6C28A0 依次取八份 ETC 动作；6C4B10 以模式一、方向四、速度一百调用公共预警。
    pub(super) fn load(
        pvf: &Archive,
        owner: &str,
        doc: &PassiveObjectDocument,
    ) -> Result<Arc<Self>> {
        ensure!(
            doc.motions.len() >= 8 && doc.int_data.len() >= 7,
            "incomplete CNDarkCloud"
        );
        Ok(Arc::new(Self {
            motions: doc
                .motions
                .iter()
                .map(|name| AttachedClip::load(pvf, owner, name, 0, 1))
                .collect::<Result<_>>()?,
            warning: warning::MonsterWarning::load(
                pvf,
                &[0, 0, 100, 1].map(crate::action::Number::Fixed),
            )?,
            bolt: Arc::new(ObjectDefinition::load(pvf, doc.int_data[0].try_into()?)?),
            level: doc.int_data[5],
        }))
    }
}

impl PassiveObject {
    /// 15 登记的控制权以各实例的归属为准，不能借 World 的全局标志覆盖它。
    pub(crate) fn native_controls(&self) -> bool {
        !self.remote || self.peer_id.is_none()
    }

    /// +32C 的类覆盖只拒绝不满足原攻击属性的命中，资格和接收端使用同一份查询。
    pub(crate) fn native_defense_response(
        &self,
        attack: &AttackInfo,
    ) -> crate::combat::defense_response::DefenseResponse {
        // 6B83A0 对非火属性返回 3，不写入初始百分比。只有火属性通过后清零。
        if self.is_explosive_oil() {
            let fire = attack.elemental_properties.contains(&0);
            return crate::combat::defense_response::DefenseResponse {
                kind: if fire { 0 } else { 3 },
                damage_percent: if fire { 0 } else { 100 },
            };
        }
        let accepted = match self.definition.class {
            // DA3CCC +32C → 62EBC0 检查攻击信息的 +17C，未声明血液效果的攻击不切断海草。
            _ if self.definition.index == 258 => attack.blood,
            // DA4064 +32C → 627570 仅火属性通过地面藤蔓的防御判定。
            _ if self.definition.index == 1023 => attack.elemental_properties.contains(&0),
            factory::Class::CNBubbleBullet(_) => GetAttackType(attack) == 1,
            factory::Class::CNSteamChaser(_) => attack
                .elemental_properties
                .iter()
                .any(|e| matches!(e, 0 | 1)),
            _ => true,
        };
        crate::combat::defense_response::DefenseResponse {
            kind: if accepted { 0 } else { 3 },
            damage_percent: if accepted { 100 } else { 0 },
        }
    }

    /// 原生构造写入耐久或自带受击回调的实例参与普通被动对象受击。
    pub(crate) fn native_damageable(&self) -> bool {
        if self.definition.index == super::mechanic_gseries::DRONE{return self.g_max_hp().is_some_and(|hp|hp>0)&&self.damage_box_enabled;}
        if self.disarms_on_hit() { return true; }
        if self.deflect_hp().is_some() {return self.damage_box_enabled;}
        if self.device_hp().is_some_and(|hp|hp>0){return true;}
        if self.plant_device() {return true;}
        if self.player_guard() && self.max_durability().is_some() { return true; }
        if self.definition.index==267 {return self.cage_target().is_some();}
        // 6CA8D0 与 6CB310 均在 4AC520 之后处理击打，原 OBJ 没有耐久也能被角色击飞。
        if self.is_skeleton_head() || self.is_kagel_bomb() {return true;}
        if self.stick_attack_object() {return self.max_durability().is_some_and(|hp|hp>0);}
        self.generator_durability().or_else(||self.vapor_max_durability())
            .or_else(|| self.overgrowth_max_durability()).or_else(||self.darksteel_max_durability())
            .is_some_and(|hp| hp > 0)
    }

    /// 4AA360 按直接创建者继承属性。怪物和 MAP 都有无角色归属的物件表，
    /// 不能仅凭 Key::Passive(None, _) 把怪物投射物派生的爆炸当作地图机关。
    pub(super) fn monster_object_child(&self) -> bool {
        matches!(self.master, Some(Key::Passive(None, _)))
            && self.map_source_level.is_none()
            && self.inherited_attack.is_some()
    }

    /// 824410、824350 的定点地火、爆炸和植物后继持有自己的 15h 身份。
    pub(crate) fn monster_field_attack(&self) -> bool {
        self.monster_plant_attack() || ((matches!(self.master, Some(Key::Monster(_))) || self.monster_object_child())
            && self.peer_id.is_some()
            && matches!(self.definition.class, factory::Class::DangerousGas { .. }
                | factory::Class::FireExplosion(_) | factory::Class::EarthFire(_)
                | factory::Class::CNDroppingRockTrigger(_)))
    }

    /// 原生 +268 回调和手动接触共用能力门；不依赖副本号或某次是否恰好有动画攻击框。
    pub(crate) fn has_native_contact(&self) -> bool {
        self.definition.index == 51325 || self.jol.is_some() || self.monster_field_attack()
            || (matches!(self.master, Some(Key::Monster(_))) && self.peer_id.is_some()
                && matches!(self.definition.class, factory::Class::IceWaveUp))
            || matches!(self.definition.class,factory::Class::CNCosmoFiendFireBall(_)) || self.bubble.is_some()
            || self.steam.is_some()
            || self.overgrowth.is_some()
            || matches!(self.definition.class, factory::Class::CNZombieEye | factory::Class::CNZombieEyeExplode)
            || matches!(self.definition.class, factory::Class::TemporaryHit)
    }

    /// +368 的派生生命回调：气泡和蒸汽由控制者在当前 HP 不足一时请求销毁。
    pub(super) fn native_hp_changed(&mut self,amount:i32) -> Result<()> {
        self.meteor_hp_changed()?;
        self.overgrowth_hp_changed()?;
        self.darksteel_hp_changed(amount)?;
        if self.vapor_max_durability().is_some()
            && self.hp.is_some_and(|hp| hp < 1)
            && (!self.remote || self.peer_id.is_none())
        {
            self.destroy()?;
        }
        Ok(())
    }

    /// 6C1560 的目标为空且尚未扫描，6C6800 安装当前/最大 HP 和第一次两秒时限。
    pub(super) fn start_steam(&mut self) -> Result<()> {
        if !matches!(self.definition.class, factory::Class::CNSteamChaser(_)) {
            return Ok(());
        }
        self.hp = Some(self.definition.document.int_data[0]);
        self.steam = Some(SteamState {
            selected: false,
            target: None,
            checked: self.motion.spawn.at,
            applied: false,
            removed: false,
            emitters: Vec::new(),
        });
        self.enable_native_physics();
        Ok(())
    }

    /// 6C3CA0 优先角色域（含 APC），保留最远平面距离及严格大于的同距顺序。
    fn steam_target(&self) -> Option<Key> {
        let me = self.candidate();
        let subject = crate::action::Subject {
            me,
            objects: &self.scene,
            frame: 0,
            master: me.master,
            hit: None,
            removed: None,
            attacker: None,
        };
        let mut character_seen = false;
        let mut best = 0;
        let mut target = None;
        for c in subject.enemies() {
            let character = matches!(c.kind, Kind::Character(_) | Kind::Apc);
            if character && !character_seen {
                character_seen = true;
                best = 0;
            }
            if character_seen && !character {
                continue;
            }
            let distance =
                crate::global::motion::GetDistanceObject(me.position, c.position, false);
            if distance > best {
                target = Some(c.key);
                best = distance;
            }
        }
        target
    }

    /// 6C15B0 对三轴分别按原 BC7400 插值，速度只由原控制者经 522130 写入并同步。
    fn steam_velocity(&mut self, target: NativeTarget) {
        let mut destination = target.candidate.position;
        destination[2] =
            destination[2].wrapping_add(self.definition.document.floating_height.unwrap_or(0));
        let current = self.position();
        let percentage = self.definition.document.int_data[1];
        for (axis, (limit, range)) in [600., 400., 200.]
            .into_iter()
            .zip([200_i32, 100, 50])
            .enumerate()
        {
            let delta = destination[axis].wrapping_sub(current[axis]);
            let amount = crate::random::interpolate_range(
                0.,
                limit,
                crate::global::math::Abs(delta),
                percentage.wrapping_mul(range) / 100,
            ) as f32;
            let velocity = if delta < 0 {
                -amount
            } else if delta == 0 {
                0.
            } else {
                amount
            };
            if crate::physics::control::velocity_changed(self.motion.velocity[axis], velocity) {
                self.motion.velocity[axis] = velocity;
            }
        }
    }

    /// 6C5F00 的顺序是选敌、设置下帧速度、两秒检查、跟随粒子和目标死亡检查。
    pub(super) fn advance_steam(&mut self, now: i32) -> Result<()> {
        let Some(s) = &self.steam else { return Ok(()) };
        if self.dead {
            return Ok(());
        }
        let controls = !self.remote || self.peer_id.is_none();
        if !s.selected {
            let key = self.steam_target();
            let s = self.steam.as_mut().unwrap();
            s.selected = true;
            s.target = key;
            if controls && key.is_none() {
                self.destroy()?;
            }
            self.play_motion_sound(10000, "VAPOR_STEAM_LOOP");
        }
        let Some(key) = self.steam.as_ref().unwrap().target else {
            return Ok(());
        };
        let Some(target) = self
            .native_targets
            .iter()
            .find(|t| t.candidate.key == key)
            .copied()
        else {
            if controls {
                self.destroy()?;
            }
            return Ok(());
        };
        if controls {
            self.steam_velocity(target);
        }
        let data = &self.definition.document.int_data;
        if now.wrapping_sub(self.steam.as_ref().unwrap().checked) >= data[2] {
            let near = crate::global::motion::GetDistanceObject(
                self.position(),
                target.candidate.position, false,
            ) < data[3];
            let change = crate::global::status::CreateChangeStatus(stat::ATTACK_SPEED, true, data[4] as f32);
            let source = self.candidate().key;
            let s = self.steam.as_mut().unwrap();
            s.checked = now;
            if near {
                if controls {
                    self.native_hits.push(NativeHit {
                        target: key,
                        contact: crate::collision::CollisionBox {
                            origin: target.candidate.position.map(|v| v as f32),
                            size: [0.; 3],
                        },
                        flags: [0, 0],
                    });
                }
                s.applied = true;
                self.native_target_commands.push(NativeTargetCommand {
                    target: key,
                    action: NativeTargetAction::NativeChange {
                        source,
                        category: 0,
                        changes: vec![change],
                    },
                });
            } else if std::mem::take(&mut s.applied) {
                self.native_target_commands.push(NativeTargetCommand {
                    target: key,
                    action: NativeTargetAction::NativeChange {
                        source,
                        category: 0,
                        changes: Vec::new(),
                    },
                });
            }
        }
        if controls && !target.candidate.alive {
            self.destroy()?;
        }
        Ok(())
    }

    /// 6C4A10 每帧将两个发射原点置于主体加原始 PTL 偏移，发出的粒子仍独立存活。
    pub(super) fn steam_particles(
        &mut self,
        scene: &mut crate::particle_scene::ParticleScene,
        now: i32,
    ) -> Result<()> {
        let Some(s) = &mut self.steam else {
            return Ok(());
        };
        let factory::Class::CNSteamChaser(r) = &self.definition.class else {
            unreachable!()
        };
        while s.emitters.len() < r.particles.len() {
            s.emitters.push(scene.emitter(self.motion.spawn.at));
        }
        let position = self.motion.position.map(round_coordinate);
        for ((source, offset), clock) in r.particles.iter().zip(&mut s.emitters) {
            scene.emit_following(
                source,
                clock,
                std::array::from_fn(|i| position[i].wrapping_add(offset[i])),
                now,
                None,
            )?;
        }
        Ok(())
    }

    /// 6C14E0 初态三；6C1F00 把 int 0 同时写当前和最大 HP，初始化飞行到期及 WATER_FLY。
    pub(super) fn start_bubble(&mut self) -> Result<()> {
        if !matches!(self.definition.class, factory::Class::CNBubbleBullet(_)) {
            return Ok(());
        }
        self.hp = Some(self.definition.document.int_data[0]);
        self.attack.get_or_insert_with(AttackInfo::default);
        self.bubble = Some(BubbleState {
            stage: 3,
            changed: self.motion.spawn.at,
            target: None,
            removed: false,
        });
        self.class_sound("WATER_FLY");
        Ok(())
    }

    /// +380 的最大耐久属于实例派生初始化，OBJ 没写 durability 也不能跳过公共扣血。
    pub(super) fn vapor_max_durability(&self) -> Option<i32> {
        matches!(
            self.definition.class,
            factory::Class::CNBubbleBullet(_) | factory::Class::CNSteamChaser(_)
        )
        .then(|| self.definition.document.int_data[0])
    }

    /// 6C5B10 不因 STUCK 省略抓取；手动爆破回调按最大 HP 百分比请求真实受体的公共生命链。
    fn vapor_contact(&mut self, target: NativeTarget, _stuck: bool, now: i32) -> Result<()> {
        let Some(s) = &self.bubble else { return Ok(()) };
        if self.dead {
            return Ok(());
        }
        let controls = !self.remote || self.peer_id.is_none();
        if s.stage == 3 {
            let definition = self.definition.clone();
            let factory::Class::CNBubbleBullet(r) = &definition.class else {
                unreachable!()
            };
            self.bubble.as_mut().unwrap().target = Some(target.candidate.key);
            self.bubble.as_mut().unwrap().stage = 0;
            self.bubble.as_mut().unwrap().changed = now;
            let motion = &r.motions[0];
            self.install_motion(motion.path.clone(), Some(motion.clip.clone()), now)?;
            if controls {
                self.native_state(target.candidate.key, crate::character::state::CharacterState::Down, Vec::new(), true);
                self.motion.position = [
                    target.candidate.position[0] as f32,
                    (target.candidate.position[1] + 1) as f32,
                    target.candidate.position[2] as f32,
                ];
            }
            self.motion.velocity = [0.; 3];
            self.particle = None;
            self.class_sound("WATER_CREAT");
        }
        if self.bubble.as_ref().unwrap().stage == 2
            && let Some(key) = self.bubble.as_ref().unwrap().target
            && let Some(victim) = if target.candidate.key == key {
                Some(target)
            } else {
                self.native_targets
                    .iter()
                    .find(|v| v.candidate.key == key)
                    .copied()
            }
        {
            let damage = self.definition.document.int_data[3]
                .wrapping_mul(victim.candidate.max.unwrap_or_default())
                / 100;
            let hp = victim
                .candidate
                .hp
                .unwrap_or_default()
                .wrapping_sub(damage)
                .max(0);
            self.native_target_commands.push(NativeTargetCommand {
                target: key,
                action: NativeTargetAction::Hp {
                    value: hp,
                    damage,
                    number: controls && damage != 0,
                },
            });
            if controls && victim.state == 9 {
                self.native_state(key, crate::character::state::CharacterState::Damage, FallKind::Power.recovery(), false);
            }
        }
        Ok(())
    }

    /// 原 +2A0 的三、真、零参数完整保存，受体共用状态队列及独立提交点。
    fn native_state(&mut self, target: Key, state: crate::character::state::CharacterState, arguments: Vec<i32>, submit: bool) {
        self.native_target_commands.push(NativeTargetCommand {
            target,
            action: NativeTargetAction::State {
                state: state.native_code() as u8,
                arguments,
                priority: 3,
                force: true,
                diagnostic: 0,
                submit,
            },
        });
    }

    /// 6C2650 保留飞行到期、变形完成、七秒拘束和爆破结束四个不同门。
    pub(super) fn advance_bubble(&mut self, now: i32) -> Result<()> {
        let Some(s) = &self.bubble else { return Ok(()) };
        if self.dead {
            return Ok(());
        }
        let controls = !self.remote || self.peer_id.is_none();
        let stage = s.stage;
        let target = s.target;
        let changed = s.changed;
        if target.is_some_and(|key| {
            !self
                .native_targets
                .iter()
                .any(|v| v.candidate.key == key && v.candidate.alive)
        }) {
            self.bubble.as_mut().unwrap().target = None;
            if controls {
                self.destroy()?;
            }
            return Ok(());
        }
        let finished = self.animation.as_ref().is_some_and(|a| IsEnd(a));
        let definition = self.definition.clone();
        let factory::Class::CNBubbleBullet(r) = &definition.class else {
            unreachable!()
        };
        match stage {
            3 if now.wrapping_sub(changed) >= definition.document.int_data[2] && controls => {
                self.destroy()?
            }
            0 => {
                if finished {
                    self.bubble.as_mut().unwrap().stage = 1;
                    let motion = &r.motions[1];
                    self.install_motion(motion.path.clone(), Some(motion.clip.clone()), now)?;
                }
            }
            1 => {
                if now.wrapping_sub(changed) >= definition.document.int_data[1] {
                    self.bubble.as_mut().unwrap().stage = 2;
                    if controls
                        && let Some(key) = target
                        && let Some(t) = self.native_targets.iter().find(|t| t.candidate.key == key)
                    {
                        self.native_hits.push(NativeHit {
                            target: key,
                            contact: crate::collision::CollisionBox {
                                origin: t.candidate.position.map(|v| v as f32),
                                size: [0.; 3],
                            },
                            flags: [1, 1],
                        });
                    }
                    let motion = &r.motions[2];
                    self.install_motion(motion.path.clone(), Some(motion.clip.clone()), now)?;
                    self.class_sound("WATER_DESTROY");
                }
                if controls
                    && let Some(key) = target
                    && self
                        .native_targets
                        .iter()
                        .any(|t| t.candidate.key == key && t.state != 5)
                {
                    self.native_state(key, crate::character::state::CharacterState::Down, Vec::new(), false);
                }
            }
            2 if finished && controls => self.destroy()?,
            _ => {}
        }
        if stage <= 1
            && let Some(key) = target
            && let Some(t) = self.native_targets.iter().find(|t| t.candidate.key == key)
        {
            self.motion.position = [
                t.candidate.position[0] as f32,
                (t.candidate.position[1] + 1) as f32,
                t.candidate.position[2] as f32,
            ];
        }
        Ok(())
    }

    /// 6C5DD0 在本体离场时仅对仍处于状态九的原受体发布五项释放参数，重复移除无效。
    pub(super) fn remove_vapor(&mut self) {
        if !self.dead {
            return;
        }
        if let Some(s) = &mut self.steam
            && !s.removed
        {
            s.removed = true;
            if std::mem::take(&mut s.applied)
                && let Some(target) = s.target
            {
                let source = self.candidate().key;
                self.native_target_commands.push(NativeTargetCommand {
                    target,
                    action: NativeTargetAction::NativeChange {
                        source,
                        category: 0,
                        changes: Vec::new(),
                    },
                });
            }
        }
        if self.remote && self.peer_id.is_some() {
            return;
        }
        let Some(s) = &mut self.bubble else { return };
        if s.removed {
            return;
        }
        s.removed = true;
        let target = s.target.take();
        if let Some(key) = target
            && self
                .native_targets
                .iter()
                .any(|t| t.candidate.key == key && t.state == 9)
        {
            self.native_state(key, crate::character::state::CharacterState::Damage, FallKind::Power.recovery(), false);
        }
    }

    /// 受体可能是角色或怪物；调用方在实际命中后提供当前快照，STUCK 不省略派生回调。
    pub(crate) fn native_contact_target(
        &mut self,
        target: NativeTarget,
        stuck: bool,
        now: i32,
    ) -> Result<()> {
        self.fireball_contact(target.candidate.key,stuck,now);
        self.vapor_contact(target, stuck, now)?;
        self.overgrowth_contact(target, stuck, now)?;
        self.temporary_contact()
    }

    /// 角色与 APC 包装共用泛型快照，场景中的怪物直接调用 native_contact_target。
    pub(crate) fn native_contact(
        &mut self,
        player: &mut crate::jobs::player::PlayerCharacter,
        stuck: bool,
        now: i32,
    ) -> Result<()> {
        self.native_actor_contact(&player.runtime, stuck, now)
    }

    /// 6C1A90 使用实际受击角色的 +40、+44。角色命中适配器和怪物投射物共用当前受体快照。
    pub(crate) fn native_actor_contact(
        &mut self,
        actor: &crate::character::runtime::CharacterRuntime,
        stuck: bool,
        now: i32,
    ) -> Result<()> {
        let Some(id) = actor.network_identity else {
            return Ok(());
        };
        let key = Key::Character(id);
        let Some(mut target) = self
            .native_targets
            .iter()
            .find(|t| t.candidate.key == key)
            .copied()
        else {
            return Ok(());
        };
        target.candidate.position = actor.position();
        target.candidate.hp = Some(actor.hp.value);
        target.candidate.max = Some(actor.attributes.integer("[hp max]")?);
        target.candidate.alive = !actor.hp.dead;
        target.state = GetState(&actor.action).native_code();
        target.height = actor.height;
        target.grabbable = crate::character::grab::Grab::eligible(&actor);
        self.native_contact_target(target, stuck, now)
    }

    /// 返回本次原生状态或 HP 请求；消费后不能在下一帧或下一个受体再次交付。
    pub(crate) fn take_native_target_commands(&mut self) -> Vec<NativeTargetCommand> {
        std::mem::take(&mut self.native_target_commands)
    }

    /// 原生手动接触和普通攻击框相互独立，调用方按原 4FAF50 的参数消费一次。
    pub(crate) fn take_native_hits(&mut self) -> Vec<NativeHit> {
        std::mem::take(&mut self.native_hits)
    }

    /// 6C28A0 的主体和闪光层使用独立实例及同一个进入时刻，两条计时器从创建开始。
    pub(super) fn start_cloud(&mut self) -> Result<()> {
        if !matches!(self.definition.class, factory::Class::CNDarkCloud(_)|factory::Class::CNDarkSteelDarkCloud(_)) {
            return Ok(());
        }
        let now = self.motion.spawn.at;
        self.cloud = Some(CloudState {
            stage: 0,
            checked: now,
            created: now,
            shots: Vec::new(),
        });
        self.cloud_motion(0, now)
    }

    /// 6C2960 先卸旧闪光、重启一对原动画，再换主体和 +104 的一层附加。
    pub(super) fn cloud_motion(&mut self, stage: usize, now: i32) -> Result<()> {
        let definition = self.definition.clone();
        let (factory::Class::CNDarkCloud(r)|factory::Class::CNDarkSteelDarkCloud(r)) = &definition.class else {
            return Ok(());
        };
        if let Some(old) = self.cloud.as_ref().map(|s| s.stage) {
            let path = &r.motions[old * 2 + 1].path;
            self.attached.retain(|a| a.path != *path);
        }
        self.cloud
            .as_mut()
            .context("missing dark cloud state")?
            .stage = stage;
        let body = &r.motions[stage * 2];
        self.install_motion(body.path.clone(), Some(body.clip.clone()), now)?;
        self.attached.push(r.motions[stage * 2 + 1].start(now, 0.)?);
        Ok(())
    }

    /// 4FC970 的矩形查询保留场景顺序；睡眠、非活动、保留队伍和友方由公共接口过滤。
    fn cloud_targets(&self) -> Vec<Candidate> {
        let me = self.candidate();
        let subject = crate::action::Subject {
            me,
            objects: &self.scene,
            frame: 0,
            master: me.master,
            hit: None,
            removed: None,
            attacker: None,
        };
        let [x, y, _] = self.position();
        let ints = &self.definition.document.int_data;
        subject
            .enemies()
            .filter(|c| {
                self.native_targets
                    .iter()
                    .find(|t| t.candidate.key == c.key)
                    .is_some_and(|t| !t.sleeping)
                    && crate::global::math::Abs(c.position[0].wrapping_sub(x)) <= ints[1]
                    && crate::global::math::Abs(c.position[1].wrapping_sub(y)) <= ints[2]
            })
            .copied()
            .collect()
    }

    /// 6C4B10 的发射间隔到期才查目标；发射阶段可先切二再在同帧超时切三，结束只由控制者销毁。
    pub(super) fn advance_cloud(&mut self, now: i32) -> Result<()> {
        let Some(s) = &self.cloud else { return Ok(()) };
        if self.dead {
            return Ok(());
        }
        let stage = s.stage;
        let finished = self.animation.as_ref().is_some_and(|a| IsEnd(a));
        match stage {
            0 => {
                self.motion.position[2] =
                    self.definition.document.floating_height.unwrap_or(0) as f32;
                if finished {
                    self.cloud_motion(1, now)?;
                }
            }
            1 => {
                let ints = &self.definition.document.int_data;
                let (interval, lifetime, count) = (ints[4], ints[6], ints[3]);
                if now.wrapping_sub(s.checked) >= interval {
                    let targets = self.cloud_targets();
                    self.cloud.as_mut().unwrap().checked = now;
                    if !targets.is_empty() {
                        self.cloud_motion(2, now)?;
                        if !self.remote || self.peer_id.is_none() {
                            self.cloud
                                .as_mut()
                                .unwrap()
                                .shots
                                .extend(targets.into_iter().take(count.max(0) as usize));
                        }
                    }
                }
                if now.wrapping_sub(self.cloud.as_ref().unwrap().created) >= lifetime {
                    self.cloud_motion(3, now)?;
                }
            }
            2 if finished => self.cloud_motion(1, now)?,
            3 if finished && (!self.remote || self.peer_id.is_none()) => self.destroy()?,
            _ => {}
        }
        Ok(())
    }
}

impl ObjectWorld {
    /// 05 没有来源字段且可早于对应 13；只按本席实际 15 原生类的静态状态声明验收。
    pub(crate) fn permits_native_state(
        &self,
        seat: u8,
        packet: &dnf_protocol::peer::SetStatePacket,
    ) -> bool {
        let identity = [packet.network_id, packet.object_id];
        // 外层已核实际受体；15→05 可在首次更新前到达，此时还没有活动对象快照。
        let target = self
            .native_targets
            .iter()
            .find(|t| t.candidate.network == Some(identity));
        let key = target.map_or_else(
            || {
                if identity[0] == 0x111 {
                    Key::Character(identity)
                } else {
                    Key::Monster(identity)
                }
            },
            |t| t.candidate.key,
        );
        let character = target.map_or(identity[0] == 0x111, |t| {
            matches!(t.candidate.kind, Kind::Character(_) | Kind::Apc)
        });
        self.instances.iter().any(|o| {
            if o.dead
                || !o.remote
                || o.peer_id
                    .is_none_or(|id| id[0] != dnf_protocol::peer::passive_network(seat))
            {
                return false;
            }
            match &o.definition.class {
                factory::Class::CNBubbleBullet(_) => {
                    (packet.state == 9 && packet.arguments.is_empty()
                        || packet.state == 4 && packet.arguments == [4, 2, 1, 0, 0])
                        && o.bubble
                            .as_ref()
                            .is_some_and(|s| s.target.is_none_or(|victim| victim == key))
                }
                factory::Class::CNOvergrowthEntangle(_) => {
                    packet.state == 0 && packet.arguments.is_empty() && character
                }
                _ => false,
            }
        })
    }

    /// 既没有实例也没有回收时留下的指令，才可以跳过本世界。
    #[inline]
    pub(crate) fn needs_native_target_collection(&self) -> bool {
        !self.instances.is_empty() || !self.native_target_commands.is_empty()
    }

    /// 6A8A4C 检查受体控制权。转交上帧收集的请求，包括本帧已退场物件的最后一次异常。
    pub(crate) fn take_status_attempts(&mut self) -> impl Iterator<Item=(Candidate,NativeTargetCommand)> + '_ {
        self.native_target_commands.extract_if(.., |(_,c)|matches!(c.action,NativeTargetAction::TryActiveStatus{..}))
    }

    /// 回收前保留原生受体请求，后续回调新加入的请求也从同一个出口取出。
    pub(crate) fn take_native_target_commands(&mut self) -> Vec<(Candidate, NativeTargetCommand)> {
        self.collect_native_target_commands();
        std::mem::take(&mut self.native_target_commands)
    }

    /// 同一物件的命中请求保留真实来源标识，受体用 Key 区分怪物与角色的同号实例。
    pub(crate) fn take_native_hits(&mut self) -> Vec<(Identity, NativeHit)> {
        self.instances
            .iter_mut()
            .flat_map(|o| {
                let source = o.local_identity();
                o.take_native_hits()
                    .into_iter()
                    .map(move |hit| (source, hit))
            })
            .collect()
    }

    /// 原对象即将移出世界时仍须交付最后的释放或撤销属性，不能因实例回收而丢失。
    pub(super) fn collect_native_target_commands(&mut self) {
        for o in &mut self.instances {
            o.remove_vapor();
            o.remove_overgrowth();
            o.remove_status_aura();
            if o.native_target_commands.is_empty() {
                continue;
            }
            let source = o.candidate();
            self.native_target_commands.extend(
                o.take_native_target_commands()
                    .into_iter()
                    .map(|c| (source, c)),
            );
        }
    }

    /// 同一战斗帧安装一次活动对象；构造和世界更新分别复制同一 Arc，不按每个物件重扫角色。
    pub(crate) fn install_native_targets(&mut self, targets: Arc<[NativeTarget]>) {
        self.native_targets = targets;
        for object in &mut self.instances {
            object.native_targets = self.native_targets.clone();
        }
    }

    /// 48012 的直接来源是黑云；先于本地切换到发射帧也按完整预警声明装配，不重跑选敌。
    pub(crate) fn receive_cloud_warning(
        &mut self,
        packet: &dnf_protocol::peer::StationaryObjectPacket<24>,
        now: i32,
    ) -> Result<Option<bool>> {
        let Some(source) = self
            .instances
            .iter()
            .find(|o| Some(o.local_identity()) == packet.owner && o.cloud.is_some())
        else {
            return Ok(None);
        };
        let (factory::Class::CNDarkCloud(r)|factory::Class::CNDarkSteelDarkCloud(r)) = &source.definition.class else {
            unreachable!()
        };
        if !source.remote
            || source.dead
            || packet.identity[0] != source.local_identity()[0]
            || packet.identity[1] == u16::MAX
            || self
                .instances
                .iter()
                .any(|o| o.peer_id == Some(packet.identity))
            || !packet.direction.horizontal()
            || packet.parameter != 1
            || packet.index != 48012
        {
            return Ok(Some(false));
        }
        let Ok(data) = dnf_protocol::peer::WarningData::header(&packet.data) else {
            return Ok(Some(false));
        };
        if u32::from(data.index) != r.bolt.index
            || data.level != r.level
            || data.direction != 4
            || data.speed != 100
            || data.position[2] != 0
            || packet.position != data.position
        {
            return Ok(Some(false));
        }
        let r = r.clone();
        let me = source.candidate();
        let c = crate::action::Create {
            parent: me.network,
            controller: Some(packet.identity),
            master: Some(me.key),
            target_team: false,
            index: r.bolt.index,
            level: r.level,
            position: data.position.map(i32::from),
            coordinates: None,
            particle: String::new(),
            base_position: false,
            warning: Some([0, 0, 100, 1]),
            warning_parameters: None,
            creator_right: me.right,
            no_effect: false,
            choices: Vec::new(),
            object_z: false,
            map_position: true,
            my_direction: false,
            direction: Some(dnf_protocol::peer::ObjectDirection::Neutral),
        };
        Ok(Some(
            r.warning
                .install(
                    self,
                    me,
                    packet.identity,
                    r.bolt.clone(),
                    None,
                    c,
                    now,
                    Some(&packet.message()),
                )?
                .is_some(),
        ))
    }

    /// 6C4B10 的十四项参数经原 4FAA40 公共装配，标记和随后雷击的直接主人均为黑云。
    pub(super) fn create_cloud_warnings(&mut self, now: i32) -> Result<()> {
        let mut requests = Vec::new();
        for o in &mut self.instances {
            let Some(s) = &mut o.cloud else { continue };
            let targets = std::mem::take(&mut s.shots);
            if targets.is_empty() {
                continue;
            }
            let (factory::Class::CNDarkCloud(r)|factory::Class::CNDarkSteelDarkCloud(r)) = &o.definition.class else {
                unreachable!()
            };
            for target in targets {
                requests.push((o.candidate(), o.peer_id, r.clone(), target.position));
            }
        }
        for (me, network, r, mut position) in requests {
            position[2] = 0;
            let id = self.allocate_summon(network.map_or(0, |id| id[0]), now)?;
            let c = crate::action::Create {
                parent: me.network,
                controller: network,
                master: Some(me.key),
                target_team: false,
                index: r.bolt.index,
                level: r.level,
                position,
                coordinates: None,
                particle: String::new(),
                base_position: false,
                warning: Some([0, 0, 100, 1]),
                warning_parameters: None,
                creator_right: me.right,
                no_effect: false,
                choices: Vec::new(),
                object_z: false,
                map_position: true,
                my_direction: false,
                direction: Some(dnf_protocol::peer::ObjectDirection::Neutral),
            };
            let mut me = me;
            // 无联机编号的单机测试仍以本地实例标识保存直接来源，真实战斗由控制席位先绑定 15。
            let local = match me.key {
                Key::Passive(_, id) => id as u16,
                _ => 0,
            };
            me.network.get_or_insert([0, local]);
            let message = r
                .warning
                .install(self, me, id, r.bolt.clone(), None, c, now, None)?;
            if network.is_some()
                && let Some(message) = message
            {
                self.messages.push(message);
            }
        }
        Ok(())
    }
}
