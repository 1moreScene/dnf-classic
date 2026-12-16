//! 两个普通初始角色的公共命中接收适配器；职业只提供防御覆盖与通知钩子。
use super::{
    character_damage::character_counter_attack,
    damage::{
        AttackerDamageProperties, DamageCalculationInput, DamageCalculationResult,
        DamageEnvironment, DamageEvent, DamageRules, DefenderDamageProperties, PvpDamageTarget,
    },
    defense_response::DefenseResponse,
    hit_receive::{HitCallback, HitReceiveEnvironment, receive_hit},
};
use crate::character::active_status::ActiveStatusSource;
use crate::{
    character::runtime::CharacterRuntime, collision::CollisionBox, random::next_time_random,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::{HitPacket, HpDamagePacket};

pub trait HitCharacter {
    /// 碰撞、属性和 HP 必须是活动对象持有的同一个公共实例。
    fn runtime(&self) -> &CharacterRuntime;
    /// 公共扣血和动作请求修改同一个对象，不创建接收端影子状态。
    fn runtime_mut(&mut self) -> &mut CharacterRuntime;
    /// 原 +32C 的职业覆盖，公共基础响应仍由同一个防御对象计算。
    fn defense_response(&mut self, attacker: u32) -> Result<DefenseResponse>;
    /// 仅本体攻击成功后提供真实目标，物件和 STUCK 不触发抓取。
    fn contact(&mut self, _target: &mut dyn HitCharacter) -> Result<()> {
        Ok(())
    }
    /// 原六个职业虚接口的扩展点；公共回调本体在本模块执行。
    fn hit_notification(&mut self, callback: HitCallback, stuck: bool) -> Result<()>;
}

/// 单次接收的实际结果；通知顺序可观察，伤害与当前 HP 分别由各自公共所有者完成。
pub struct CharacterHitResult {
    pub received: bool,
    pub back_attack: bool,
    pub counter_attack: bool,
    pub report: Option<HpDamagePacket>,
    pub effect: Option<super::hit_effect::HitEffect>,
    pub damage: Option<DamageCalculationResult>,
    pub callbacks: Vec<HitCallback>,
}

/// 主体命中直接复用碰撞源接收入口。
pub fn receive_initial_character_hit(
    packet: &HitPacket,
    attacker: &mut dyn HitCharacter,
    target: &mut dyn HitCharacter,
    rules: &DamageRules,
) -> Result<CharacterHitResult> {
    receive_attack_hit(packet, attacker, target, rules, None)
}
/// 命中通知携带碰撞源身份，攻击属性仍从发射者取得。已消亡对象不能重新命中。
pub fn receive_attack_hit(
    packet: &HitPacket,
    attacker: &mut dyn HitCharacter,
    target: &mut dyn HitCharacter,
    rules: &DamageRules,
    object: Option<&mut crate::passive_object::PassiveObject>,
) -> Result<CharacterHitResult> {
    receive_character_hit(packet, Some(attacker), target, rules, object, true)
}
/// 队友即使允许受击也不消耗敌方命中限定的感电次数。
pub fn receive_party_hit(
    packet: &HitPacket,
    attacker: &mut dyn HitCharacter,
    target: &mut dyn HitCharacter,
    rules: &DamageRules,
    object: Option<&mut crate::passive_object::PassiveObject>,
) -> Result<CharacterHitResult> {
    receive_character_hit(packet, Some(attacker), target, rules, object, false)
}
/// 即时伤害对象可能以受击者自身为归属，不为此复制角色和装备。
pub fn receive_status_hit(
    packet: &HitPacket,
    attacker: Option<&mut dyn HitCharacter>,
    target: &mut dyn HitCharacter,
    rules: &DamageRules,
    object: &mut crate::passive_object::PassiveObject,
) -> Result<CharacterHitResult> {
    receive_character_hit(packet, attacker, target, rules, Some(object), false)
}
/// 两种队伍关系共享六次回调与控制端属性结算。
fn receive_character_hit(
    packet: &HitPacket,
    attacker: Option<&mut dyn HitCharacter>,
    target: &mut dyn HitCharacter,
    rules: &DamageRules,
    object: Option<&mut crate::passive_object::PassiveObject>,
    enemy: bool,
) -> Result<CharacterHitResult> {
    let identity = object.as_deref().map(|o| o.local_identity()).or_else(|| {
        attacker
            .as_deref()
            .and_then(|a| a.runtime().network_identity)
    });
    // 本适配器按形参绑定防御、暂停和扣血对象，不能把倒置或同一对象送入固定角色的回调。
    if packet.attacker == packet.target
        || identity != Some(packet.attacker)
        || object
            .as_ref()
            .is_some_and(|o| o.dead || !o.attack_enabled || o.attack.is_none())
        || target.runtime().network_identity != Some(packet.target)
    {
        return Ok(CharacterHitResult {
            received: false,
            back_attack: false,
            counter_attack: false,
            report: None,
            effect: None,
            damage: None,
            callbacks: Vec::new(),
        });
    }
    let mut pair = Pair {
        object,
        back_attack: false,
        counter_attack: false,
        stop_object: false,
        packet,
        report: None,
        enemy,
        attacker,
        target,
        rules,
        seed: 0,
        effect: None,
        damage: None,
        callbacks: Vec::new(),
    };
    let received = receive_hit(packet, &mut pair)?;
    if received && let Some(object) = pair.object.as_deref_mut() {
        if !packet.stuck {
            object.record_hit(packet.target);
            object.bind_vine(pair.target.runtime_mut())?;
        }
        object.complete_hit(packet.stuck, pair.stop_object)?;
        // 只交付行为明确选中的命中对象，不能把普通 OBJ 的空 AI 目标替换成受击者。
        let requests = object.take_hit_statuses();
        if !requests.is_empty() {
            let identity = object.local_identity();
            let mut source = ActiveStatusSource::character(pair.source())?;
            source.parent = source.identity;
            source.identity = Some(identity);
            for request in requests {
                pair.target
                    .runtime_mut()
                    .try_active_status(&request, source)?;
            }
        }
    }
    Ok(CharacterHitResult {
        received,
        back_attack: pair.back_attack,
        counter_attack: pair.counter_attack,
        effect: pair.effect,
        report: pair.report,
        damage: pair.damage,
        callbacks: pair.callbacks,
    })
}
struct Pair<'a, 'b> {
    back_attack: bool,
    counter_attack: bool,
    object: Option<&'a mut crate::passive_object::PassiveObject>,
    stop_object: bool,
    enemy: bool,
    packet: &'a HitPacket,
    report: Option<HpDamagePacket>,
    attacker: Option<&'b mut dyn HitCharacter>,
    target: &'a mut dyn HitCharacter,
    rules: &'a DamageRules,
    seed: i32,
    effect: Option<super::hit_effect::HitEffect>,
    damage: Option<DamageCalculationResult>,
    callbacks: Vec<HitCallback>,
}
impl Pair<'_, '_> {
    /// 即时对象无独立角色时从唯一归属取得属性。
    fn source(&self) -> &CharacterRuntime {
        self.attacker
            .as_deref()
            .map_or_else(|| self.target.runtime(), |a| a.runtime())
    }
    /// 对象的 ATK 和角色收招后的当前 ATK 分别保存。
    fn attack(&self) -> &crate::attack::AttackInfo {
        self.object
            .as_deref()
            .and_then(|o| o.attack.as_ref())
            .unwrap_or(&self.source().resources.motions.attack)
    }
    /// 679D6A → 67A011 → 4AA706。STUCK 同样进入控制端贯穿判断，抽样早于目标特效和伤害。
    fn attacker_hit(&mut self, stuck: bool) -> Result<()> {
        let Some(object) = self.object.as_deref_mut() else {
            let duration = self.attack().hit_integer;
            return self
                .attacker
                .as_deref_mut()
                .context("missing hit source")?
                .runtime_mut()
                .pause_for_hit(duration);
        };
        let Some(actor) = self.attacker.as_deref_mut() else {
            return Ok(());
        };
        let source = actor.runtime_mut();
        // 679B69..679B92，成功回调先于控制端贯穿门，使用无坐标的 4498C0。
        if !stuck && let Some(tag) = &object.success_sound {
            source
                .resources
                .outputs
                .push(crate::character::runtime_resources::ActionOutput::GlobalSound(tag.clone()));
        }
        if !source.controlling || object.piercing_power.is_none() {
            return Ok(());
        }
        let resistance = self
            .target
            .runtime()
            .attributes
            .integer("[piercing resistance]")?;
        let random = &source.damage.random;
        self.stop_object = object.stops_on_hit(resistance, || {
            next_time_random(None, &mut random.borrow_mut(), &mut source.damage.clock)
        });
        Ok(())
    }
    /// 目标主回调在所有前置通知后求值，不缓存入口前的防御、HP 或主体帧。
    fn target_hit(&mut self, stuck: bool, contact: CollisionBox) -> Result<()> {
        // 原 4FB830 在 STUCK 门之前也查询防御；普通命中在此安装目标的命中暂停。
        let feedback = self.target.defense_response(1)?;
        // 4FB855..4FBA32：接收方按实际碰撞源取 ATK，STUCK 与成功命中互斥。
        if feedback.kind != 2 {
            let sound = if stuck {
                if self.attack().blood {
                    "STUCK_BLADE"
                } else {
                    "STUCK_BLUNT"
                }
                .to_owned()
            } else {
                self.attack().hit_wav.clone()
            };
            self.target.runtime_mut().resources.play(&sound);
        }
        if !stuck && feedback.kind != 2 && self.target.runtime().hit_damage_type() != 2 {
            let duration = self.attack().hit_integer;
            self.target.runtime_mut().pause_for_hit(duration)?;
        }
        if stuck {
            let attack = self.attack().clone();
            return self.target.runtime_mut().on_status_hit(
                &attack,
                true,
                false,
                contact,
                self.packet.attacker,
            );
        }
        let source = self.source();
        let target = self.target.runtime();
        let attack = self.attack().clone();
        let direction = self.object.as_deref().map_or_else(
            || source.hit_direction_to(target),
            |o| o.direction(target.position()[0]),
        );
        if feedback.kind != 2
            && matches!(target.hit_damage_type(), 0 | 1)
            && (attack.weapon_damage_apply || attack.damage > 0. || attack.absolute_damage > 0)
        {
            let visual_direction = if attack.hit_attack_type == 1 {
                self.object
                    .as_deref()
                    .map_or(source.resources.facing, |o| {
                        if o.motion.right {
                            crate::character::movement::MovementDirection::Right
                        } else {
                            crate::character::movement::MovementDirection::Left
                        }
                    })
                    .opposite()
            } else {
                direction
            };
            let y = target.position()[1];
            let custom = self.object.as_deref().and_then(|o| o.hit_effect);
            let target = self.target.runtime_mut();
            let large = next_time_random(
                None,
                &mut target.damage.random.borrow_mut(),
                &mut target.damage.clock,
            ) & 1
                == 0;
            self.effect = Some(super::hit_effect::HitEffect::normal(
                &attack,
                contact,
                y,
                visual_direction,
                custom,
                large,
            ));
        }
        let target = self.target.runtime();
        let back_attack = direction != target.resources.facing
            && (attack.weapon_damage_apply || attack.damage > 0. || attack.absolute_damage > 0);
        let counter_attack = character_counter_attack(&attack, target.action.state);
        self.back_attack = back_attack;
        self.counter_attack = counter_attack;
        if self.target.runtime().can_calculate_hit_damage() {
            let mut owner = ActiveStatusSource::character(self.source())?;
            if let Some(object) = self.object.as_deref() {
                owner.parent = owner.identity;
                owner.identity = Some(object.local_identity());
            }
            self.target
                .runtime_mut()
                .apply_attack_statuses(&attack, owner)?;
            let response = self.target.defense_response(1)?;
            let has_damage =
                attack.weapon_damage_apply || attack.damage > 0. || attack.absolute_damage > 0;
            let value = if response.damage_percent > 0 && has_damage {
                let seed = {
                    let target = self.target.runtime_mut();
                    next_time_random(
                        None,
                        &mut target.damage.random.borrow_mut(),
                        &mut target.damage.clock,
                    )
                };
                let source = self.source();
                let target = self.target.runtime();
                let mut input = DamageCalculationInput {
                    attack: attack.clone(),
                    attacker: AttackerDamageProperties::initial_character(
                        &source.attributes,
                        source.queue.object_flags,
                        source.level,
                    )?,
                    defender: DefenderDamageProperties::against_character(
                        &source.attributes,
                        &target.attributes,
                        &attack,
                        target.queue.object_flags,
                        target.level,
                    )?,
                    event: DamageEvent::initial_character(
                        seed,
                        response.damage_percent,
                        back_attack,
                        counter_attack,
                    ),
                    rules: self.rules.clone(),
                };
                if let Some(o) = self.object.as_deref() {
                    input.event.attacker_passive_template = o.definition.index as i32;
                    input.event.defender_has_appendage_6 = target.has_active_status(
                        crate::character::active_status::ActiveStatus::Lightning,
                    );
                }
                let mut environment = InitialEnvironment;
                input.calculate(&mut environment)?
            } else {
                DamageCalculationResult {
                    damage: 0,
                    critical: false,
                    recorded_additional_damage: 0,
                }
            };
            let before = self.target.runtime().hp.value;
            self.target
                .runtime_mut()
                .apply_direct_hit_damage(&attack, value.damage)?;
            let hp = self.target.runtime().hp.value;
            if has_damage {
                self.report = Some(HpDamagePacket {
                    attacker: self.packet.attacker,
                    target: self.packet.target,
                    contact_x_bits: self.packet.contact_x_bits,
                    contact_remaining: self.packet.contact_remaining,
                    damage: value.damage,
                    applied: before.saturating_sub(hp),
                    hp,
                    critical: value.critical,
                    additional: value.recorded_additional_damage,
                    response: response.kind as u8,
                });
            }
            self.damage = Some(value);
        }
        if attack.damage_reaction != 0 {
            let response = self.target.defense_response(1)?;
            let rigidity = self.source().attributes.hit_stun.integer();
            self.target
                .runtime_mut()
                .receive_hit_reaction(&attack, response, direction, rigidity)?;
        }
        let owner = self
            .source()
            .network_identity
            .unwrap_or(self.packet.attacker);
        self.target
            .runtime_mut()
            .on_status_hit(&attack, false, self.enemy, contact, owner)
    }
}
impl HitReceiveEnvironment for Pair<'_, '_> {
    /// 原接收模块先保存通知种子；数值封送的系统随机入口保持独立。
    fn set_hit_seed(&mut self, seed: i32) {
        self.seed = seed;
    }
    /// 本地通知分别核对碰撞源与目标身份，已绑定的发射者作为属性所有者。
    fn find_collision_object(&mut self, identity: [u16; 2]) -> Result<Option<u32>> {
        Ok(
            if self
                .object
                .as_deref()
                .map(|o| o.local_identity())
                .or(self.source().network_identity)
                == Some(identity)
            {
                Some(1)
            } else if self.target.runtime().network_identity == Some(identity) {
                Some(2)
            } else {
                None
            },
        )
    }
    /// 普通本体的直接碰撞归属为本体。
    fn collision_owner(&mut self, object: u32) -> Result<u32> {
        Ok(object)
    }
    /// 原攻击者主回调先于目标主回调；STUCK 也完成六次通知。
    fn hit_callback(
        &mut self,
        callback: HitCallback,
        receiver: u32,
        _other: u32,
        contact: &mut CollisionBox,
        stuck: bool,
    ) -> Result<()> {
        self.callbacks.push(callback);
        if receiver == 1 {
            if self.object.is_none()
                && let Some(attacker) = self.attacker.as_deref_mut()
            {
                attacker.hit_notification(callback, stuck)?;
                if callback == HitCallback::Attacker && !stuck {
                    attacker.contact(self.target)?;
                }
            }
        } else {
            self.target.hit_notification(callback, stuck)?;
        }
        match callback {
            HitCallback::Attacker => self.attacker_hit(stuck)?,
            HitCallback::Target => self.target_hit(stuck, *contact)?,
            HitCallback::TargetAfter => self.target.runtime_mut().defense.super_armor = false,
            _ => {}
        }
        Ok(())
    }
    /// 接在六回调之后的活动对象类型门。
    fn target_is_active(&mut self, target: u32) -> Result<bool> {
        ensure!(target == 2, "initial hit target mismatch");
        Ok(self.target.runtime().queue.object_flags & 0x11 == 0x11)
    }
    /// 当前初始对象没有注册命中附加效果，保留真实效果容器调用边界。
    fn target_hit_effects(
        &mut self,
        _target: u32,
        _attacker: u32,
        _contact: &mut CollisionBox,
        _stuck: bool,
    ) -> Result<()> {
        Ok(())
    }
    /// 普通攻击本体的角色归属为同一角色。
    fn attacker_character(&mut self, attacker: u32) -> Result<Option<u32>> {
        Ok(Some(attacker))
    }
    /// 初始角色的攻击效果集合为空，不在这里补造装备效果。
    fn character_hit_effects(
        &mut self,
        _character: u32,
        _attacker: u32,
        _target: u32,
        _contact: &mut CollisionBox,
        _stuck: bool,
    ) -> Result<()> {
        Ok(())
    }
    /// 无额外职业命中完成消费者，外层仍按原次序调用。
    fn character_hit_finished(
        &mut self,
        _character: u32,
        _attacker: u32,
        _target: u32,
        _contact: &mut CollisionBox,
        _stuck: bool,
    ) -> Result<()> {
        Ok(())
    }
    /// 初始本体未安装临时攻击修正，实际装备/效果机制接入时由其所有者复位。
    fn clear_attack_modifiers(&mut self, _character: u32) -> Result<()> {
        Ok(())
    }
}
struct InitialEnvironment;
impl DamageEnvironment for InitialEnvironment {
    /// 原 44ABC0 对无模式规则的普通上下文返回一。
    fn source_scaling(&mut self, _category: usize) -> f64 {
        1.
    }
    /// 同一明确普通上下文的目标倍率。
    fn target_scaling(&mut self, _category: usize) -> f64 {
        1.
    }
    /// 初始角色没有注册防御应用附加回调。
    fn on_defense_applied(&mut self) {}
    /// 当前入口明确使用普通模式，不把 PvP 或副本规则混入测试场景。
    fn live_mode(&self) -> i32 {
        0
    }
    /// 普通模式不会消费此查询；错误接入会立即暴露。
    fn pvp_target(&self) -> PvpDamageTarget {
        unreachable!("initial character context is not PvP")
    }
}
