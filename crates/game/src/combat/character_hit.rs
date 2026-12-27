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

/// 94464D..944890 一次命中的输入。离线无对象身份时不能用固定值代替本击种子。
#[derive(Clone, Copy)]
pub struct DefenseHit<'a> {
    pub attack: &'a crate::attack::AttackInfo,
    pub direction: crate::character::movement::MovementDirection,
    pub contact: CollisionBox,
    pub stuck: bool,
    pub seed: Option<u32>,
    pub attacker_flags: u32,
}

pub trait HitCharacter {
    /// 68C620等攻击者派生回调可由实际受体处理友方物件；使用原攻击者主回调顺序与双方控制权。
    fn consume_passive_attack(&mut self,_object:&mut crate::passive_object::PassiveObject,_source:Option<&CharacterRuntime>)->Result<()> {Ok(())}
    /// 5B85A0 等附加效果接收真实碰撞类的通知，不能从 ATK 路径反推对象类型。
    fn passive_contact(&mut self,_index:u32) {}
    /// 碰撞、属性和 HP 必须是活动对象持有的同一个公共实例。
    fn runtime(&self) -> &CharacterRuntime;
    /// 公共扣血和动作请求修改同一个对象，不创建接收端影子状态。
    fn runtime_mut(&mut self) -> &mut CharacterRuntime;
    /// 63A0C0 在目标生命由正变为零时通知物件所有者，不对后续零伤害段重复交付。
    fn object_defeated_target(&mut self, _index: u32, _point: [i32; 3], _height: i32) {}
    /// 命中产生的附加对象使用攻击者此刻的技能与装备修正链。
    fn skill_source(&mut self) -> crate::skill::SkillSource<'_>;
    /// 原 +32C 的职业覆盖，公共基础响应仍由同一个防御对象计算。
    fn defense_response(&mut self, attacker: u32) -> Result<DefenseResponse>;
    /// 受击时传递碰撞源的实际攻击资料，没安装对应附加效果时沿用普通查询。
    fn defense_against(&mut self, attacker: u32, _attack: &crate::attack::AttackInfo) -> Result<DefenseResponse> {
        self.defense_response(attacker)
    }
    /// 9447B5 → 946CF0 在双方主回调和后置回调全部完成后通知目标附加对象。
    fn receive_hit_appendages(&mut self, attack: &crate::attack::AttackInfo, stuck: bool) -> Result<()>;
    /// 784BB0 只在实际攻击源是物件时查询拦截。没有职业覆盖就进入常规防御。
    fn intercept_projectile(&mut self, _source: &mut crate::passive_object::PassiveObject, _contact: CollisionBox) -> Result<bool> {
        Ok(false)
    }
    /// 防御职业需要看到原攻击方向和接触高度，普通角色保留公共响应。
    fn before_defense(&mut self, _hit: DefenseHit<'_>) -> Result<()> {
        Ok(())
    }
    /// 786134 在伤害及动作响应之后请求反击，返回需要同步到攻击方的部分暂停时间。
    fn after_defense(&mut self, _attacker: [u16; 2]) -> Result<Option<i32>> {
        Ok(None)
    }
    /// 仅本体攻击成功后提供真实目标，物件和 STUCK 不触发抓取。
    fn contact(&mut self, _target: &mut dyn HitCharacter, _bounds: CollisionBox) -> Result<()> {
        Ok(())
    }
    /// 原六个职业虚接口的扩展点；公共回调本体在本模块执行。
    fn hit_notification(&mut self, callback: HitCallback, stuck: bool) -> Result<()>;
}

/// 944648..9447B5 的目标尾回调。所有受击入口共用视觉与职业清理，STUCK 也不能跳过。
pub(crate) fn finish_target_hit(target:&mut dyn HitCharacter,stuck:bool)->Result<()> {
    target.hit_notification(HitCallback::TargetAfter,stuck)?;
    target.runtime_mut().defense.super_armor=false;
    Ok(())
}

/// 单次接收的实际结果；通知顺序可观察，伤害与当前 HP 分别由各自公共所有者完成。
pub struct CharacterHitResult {
    pub received: bool,
    /// 4F93E9..4F946E 的攻击资料与防御响应门，保留状态变化之前的浮空标记。
    pub combo_airborne: Option<bool>,
    pub back_attack: bool,
    pub counter_attack: bool,
    pub report: Option<HpDamagePacket>,
    pub effect: Option<super::hit_effect::HitEffect>,
    pub damage: Option<DamageCalculationResult>,
    pub callbacks: Vec<HitCallback>,
}

impl CharacterHitResult {
    /// 对手为 APC 时仍使用受击之前取得的浮空、防御和方向信息。
    pub fn scoring_hit(&self) -> crate::dungeon::score::ScoringHit {
        crate::dungeon::score::ScoringHit {
            airborne: self.combo_airborne,
            back: self.back_attack,
            counter: self.counter_attack,
        }
    }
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
    mut object: Option<&mut crate::passive_object::PassiveObject>,
    enemy: bool,
) -> Result<CharacterHitResult> {
    if let Some(o) = object.as_deref_mut() {
        o.prepare_native_contact(target.runtime().hp.value, target.runtime().queue.object_flags);
    }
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
            .is_some_and(|o| o.dead || !o.attack_enabled || o.attack.is_none() || o.excludes_target(packet.target))
        || target.runtime().network_identity != Some(packet.target)
    {
        return Ok(CharacterHitResult {
            received: false,
            combo_airborne: None,
            back_attack: false,
            counter_attack: false,
            report: None,
            effect: None,
            damage: None,
            callbacks: Vec::new(),
        });
    }
    let mut pair = Pair {
        combo_airborne: None,
        object,
        back_attack: false,
        counter_attack: false,
        stop_object: false,
        intercepted: false,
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
    if received && !pair.intercepted && !packet.stuck && let Some(a) = pair.attacker.as_deref_mut() {
        a.runtime_mut().kalla_contact(
            pair.object.as_deref(), packet.target, crate::combat::hit_receive::hit_contact(packet),
            pair.target.runtime().position(),
        );
    }
    if received && !pair.intercepted && let Some(object) = pair.object.as_deref_mut() {
        if !packet.stuck {
            let t=pair.target.runtime();
            object.contact_effect(crate::combat::hit_receive::hit_contact(packet),crate::passive_object::ContactTarget{position:t.position(),height:t.height,identity:t.network_identity},t.resources.now_ms)?;
            object.record_hit(packet.target);
            if object.definition.index==20026 && let Some(a)=pair.attacker.as_deref_mut() {
                let height=t.resources.motions.current_frame().and_then(|f|
                    f.damage_boxes.iter().map(|b|b[2]+b[5]).max()).unwrap_or_default();
                a.runtime_mut().record_ghost_slash(packet.target,t.position(),height,crate::character::grab::Grab::eligible(t));
            }
            if object.definition.index==20042 {
                let source=pair.attacker.as_deref().and_then(|a|a.runtime().attributes.pvp);
                let scales=[source,t.attributes.pvp].map(|row|row.map_or(1.,|r|r[1]));
                if let Some(caster) = pair.attacker.as_deref_mut() {
                    object.bind_rasa(packet.target,crate::combat::target_kind::TargetKind::Normal,scales,t.height,t.resources.now_ms,&mut caster.skill_source())?;
                }
            }
            object.bind_vine(pair.target.runtime_mut())?;
        }
        // 6C1A90 在 4AA6D0 之前执行。物件属于 APC 时也要在本机和 13 回放交付 STUCK。
        if object.has_native_contact() {
            let target = pair.target.runtime();
            object.native_actor_contact(target, packet.stuck, target.resources.now_ms)?;
        }
        object.complete_notified_hit(packet, pair.stop_object, pair.target.runtime().resources.now_ms)?;
        if !packet.stuck { object.finish_native_contact(pair.target.runtime().queue.object_flags)?; }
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
    if let Some(report) = pair.report {
        pair.target.runtime_mut().record_damage_report(report)?;
        if report.applied > 0 && report.hp == 0
            && let Some(object) = &pair.object
            && let Some(source) = &mut pair.attacker
        {
            let target = pair.target.runtime();
            source.object_defeated_target(object.definition.index as u32, target.position(), target.height);
        }
    }
    Ok(CharacterHitResult {
        received,
        combo_airborne: pair.combo_airborne,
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
    intercepted: bool,
    combo_airborne: Option<bool>,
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
/// 679B69、4AA706 只由发射者判断贯穿。角色和怪物目标共用此时点及抽样顺序。
pub(crate) fn passive_attacker_hit(
    source: &mut CharacterRuntime,
    object: &crate::passive_object::PassiveObject,
    stuck: bool,
    resistance: impl FnOnce() -> Result<i32>,
) -> Result<bool> {
    // 679B69..679B92，成功回调先于控制端贯穿门，使用无坐标的 4498C0。
    if !stuck && let Some(tag) = &object.success_sound {
        source
            .resources
            .outputs
            .push(crate::character::runtime_resources::ActionOutput::GlobalSound(tag.clone()));
    }
    // 679D6A..67A000 普通枪弹的 STUCK 分支也会检查发射者，不影响装备生成物。
    if object.gunner_bullet {
        source.request_wear(9, -1);
    }
    if !source.controlling || object.piercing_power.is_none() {
        return Ok(false);
    }
    let resistance = resistance()?;
    let random = &source.damage.random;
    Ok(object.stops_on_hit(resistance, || {
        next_time_random(None, &mut random.borrow_mut(), &mut source.damage.clock)
    }))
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
        self.stop_object = passive_attacker_hit(actor.runtime_mut(), object, stuck, || {
            self.target
                .runtime()
                .attributes
                .integer("[piercing resistance]")
        })?;
        Ok(())
    }
    /// 目标主回调在所有前置通知后求值，不缓存入口前的防御、HP 或主体帧。
    fn target_hit(&mut self, stuck: bool, contact: CollisionBox) -> Result<()> {
        if let Some(o)=self.object.as_deref(){self.target.passive_contact(o.definition.index);}
        let target = self.target.runtime();
        let direction = self.object.as_deref().map_or_else(
            || self.source().hit_direction_to(target),
            |o| o.direction(target.position()[0]),
        );
        let mut attack = self.object.as_deref().and_then(|o|o.shock_attack(self.packet.target)).unwrap_or_else(||self.attack().clone());
        if self.object.as_deref().is_some_and(|o| o.blast_target(self.packet.target)) {
            attack.damage_reaction = 0;
        }
        self.target.before_defense(DefenseHit {
            attack: &attack,
            direction,
            contact,
            stuck,
            seed: Some(self.seed as u32),
            attacker_flags: self.object.as_deref().map_or_else(
                || self.source().queue.object_flags,
                |o| o.object_flags(),
            ),
        })?;
        // 原 4FB830 在 STUCK 门之前也查询防御；普通命中在此安装目标的命中暂停。
        let feedback = self.target.defense_against(1, &attack)?;
        self.target.runtime_mut().defense_wear(&attack, feedback, stuck);
        if attack.can_combo() && feedback.kind != 3
            && (feedback.kind != 2 || feedback.damage_percent > 0)
        {
            let target = self.target.runtime();
            self.combo_airborne = Some(target.action.state == crate::character::state::CharacterState::Damage
                && target.position()[2] > 0);
        }
        // 4FB855..4FBA32：接收方按实际碰撞源取 ATK，STUCK 与成功命中互斥。
        if feedback.kind != 2 {
            let sound = attack.hit_sound(stuck).to_owned();
            self.target.runtime_mut().resources.play(&sound);
        }
        if !stuck && feedback.kind != 2 && self.target.runtime().hit_damage_type() != 2 {
            self.target.runtime_mut().pause_for_hit(attack.hit_integer)?;
        }
        if stuck {
            if feedback.kind != 2 {
                self.effect = Some(super::hit_effect::HitEffect::stuck(
                    contact, self.target.runtime().position()[1], direction,
                ));
            }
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
        let back_attack = super::hit_direction::HitDirectionContext::back_attack(
            &attack, direction, target.resources.facing,
        );
        let counter_attack = character_counter_attack(&attack, target.action.state);
        let now = target.resources.now_ms;
        self.target.runtime_mut().damage.labels.hit(now, back_attack, counter_attack);
        self.back_attack = back_attack;
        self.counter_attack = counter_attack;
        // 场地物件没有角色属性来源。绝不能用受击者自身的武器、强化和暴击再次放大伤害。
        let field = self.object.as_deref().is_some_and(|o| o.device_attack() || crate::character::active_status::StatusAttack::native(o.definition.index as u16))
            && self.attacker.is_none();
        if self.target.runtime().can_calculate_hit_damage() {
            let mut owner = if field { ActiveStatusSource::default() }
                else { ActiveStatusSource::character(self.source())? };
            // 4C034B 的 +2B8 经 43EE30 回溯到实际角色才以角色本身请求 ATK 异常。
            // 没有该归属的场地物件仍保留自身标识。13h、14h 的攻击者始终是碰撞物。
            if let Some(object) = self.object.as_deref()
                && (self.attacker.is_none() || owner.identity != Some(object.attack_root()))
            {
                owner.parent = owner.identity;
                owner.identity = Some(object.local_identity());
            }
            self.target
                .runtime_mut()
                .apply_attack_statuses(&attack, owner)?;
            let response = self.target.defense_against(1, &attack)?;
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
                    attacker: if field {
                        let o = self.object.as_deref().unwrap();
                        AttackerDamageProperties::base(o.object_flags(), o.source_level as i8, [0;2], [0.;2]).monster_projectile(o)
                    } else { AttackerDamageProperties::from_attack_source(source, self.object.as_deref())? },
                    defender: if field {
                        DefenderDamageProperties::initial_character(&target.attributes, target.queue.object_flags, target.level)?
                    } else { DefenderDamageProperties::against_character(
                        &source.attributes,
                        &target.attributes,
                        &attack,
                        target.queue.object_flags,
                        target.level,
                    )? },
                    event: DamageEvent::initial_character(
                        seed,
                        response.damage_percent,
                        back_attack,
                        counter_attack,
                    ),
                    rules: self.rules.clone(),
                };
                input.event.hp_damage_addition =
                    attack.weakness_damage(target.resources.statuses.room_seed, target.hp.value, None);
                target
                    .resources
                    .equipment_damage
                    .defend(&mut input, target.hp.value, || {
                        target.attributes.integer("[hp max]")
                    })?;
                if self.object.is_none() {
                    source.apply_equipment_hit(&mut input, target.position());
                }
                if let Some(o) = self.object.as_deref() {
                    input.event.attacker_passive_template = o.definition.index as i32;
                    input.event.defender_has_appendage_6 = target.has_active_status(
                        crate::character::active_status::ActiveStatus::Lightning,
                    );
                }
                let source_id = if field { self.packet.attacker }
                    else { source.network_identity.unwrap_or(self.packet.attacker) };
                let source_row = if field { Some([1.; 13]) } else { source.attributes.pvp };
                let r = self.target.runtime_mut();
                input.event.additional_hit_bonus =
                    r.damage
                        .last_hit
                        .record(r.resources.now_ms, source_id, true);
                if r.regeneration_scene.pvp_elapsed_ms.is_some() {
                    use super::damage::{PvpActiveTarget, PvpCharacterTarget};
                    input.event.mode = 4;
                    input.calculate(&mut PvpEnvironment {
                        // 451B60 未在房间平衡表登记的 APC 和场地对象使用一倍。
                        source: source_row.unwrap_or([1.; 13]),
                        target: r.attributes.pvp.unwrap_or([1.; 13]),
                        live: PvpDamageTarget {
                            object_flags: r.queue.object_flags,
                            active: Some(PvpActiveTarget {
                                state: r.action.state,
                                height: r.position()[2],
                            }),
                            character: Some(PvpCharacterTarget {
                                hp: r.hp.value,
                                maximum_hp: r.attributes.integer("[hp max]")?,
                            }),
                        },
                    })?
                } else {
                    input.calculate(&mut InitialEnvironment)?
                }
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
                .apply_hit_damage(&attack, value.damage)?;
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
        if attack.reacts_to_hit(true) {
            let response = self.target.defense_against(1, &attack)?;
            let rigidity = if field { 0 } else { self.source().attributes.hit_stun.integer() };
            self.target
                .runtime_mut()
                .receive_hit_reaction(&attack, response, direction, rigidity, counter_attack)?;
        }
        let owner = if field { self.packet.attacker }
            else { self.source().network_identity.unwrap_or(self.packet.attacker) };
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
        if matches!(callback,HitCallback::AttackerBefore|HitCallback::AttackerAfter)
            && let Some(object)=self.object.as_deref_mut() {
            object.contact_human_armor(self.target.runtime().queue.object_flags&0x111==0x111,callback==HitCallback::AttackerBefore);
        }
        if callback == HitCallback::AttackerBefore && let Some(object) = self.object.as_deref_mut() {
            object.before_contact(|| {
                self.attacker.as_deref_mut().map_or_else(
                    || self.target.runtime_mut().damage.random_value(),
                    |owner| owner.runtime_mut().damage.random_value(),
                )
            });
        }
        if receiver == 1 {
            if self.object.is_none()
                && let Some(attacker) = self.attacker.as_deref_mut()
            {
                attacker.hit_notification(callback, stuck)?;
                if callback == HitCallback::Attacker && !stuck {
                    attacker.contact(self.target,*contact)?;
                }
            }
        } else if callback==HitCallback::TargetAfter {
            finish_target_hit(self.target,stuck)?;
        } else {
            self.target.hit_notification(callback, stuck)?;
        }
        match callback {
            HitCallback::Attacker => {
                if let Some(object)=self.object.as_deref_mut() {self.target.consume_passive_attack(object,self.attacker.as_deref().map(|a|a.runtime()))?;}
                self.attacker_hit(stuck)?;
            },
            HitCallback::Target => {
                if let Some(source) = self.object.as_deref_mut()
                    && self.target.intercept_projectile(source, *contact)?
                {
                    self.intercepted = true;
                    return Ok(());
                }
                self.target_hit(stuck, *contact)?;
                if let Some(ms) = self.target.after_defense(self.packet.attacker)?
                    && let Some(a) = self.attacker.as_deref_mut()
                {
                    a.runtime_mut().pause_for_hit(ms)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    /// 接在六回调之后的活动对象类型门。
    fn target_is_active(&mut self, target: u32) -> Result<bool> {
        ensure!(target == 2, "initial hit target mismatch");
        Ok(self.target.runtime().queue.object_flags & 0x11 == 0x11)
    }
    /// 946D37 只通知仍有效的附加对象，+1A8 始终读实际碰撞源的 ATK。
    fn target_hit_effects(
        &mut self, _target: u32, _attacker: u32, _contact: &mut CollisionBox, stuck: bool,
    ) -> Result<()> {
        if self.target.runtime().common_skills.barrier.is_some() {
            let attack = self.object.as_deref().and_then(|o| o.attack.as_ref())
                .or_else(|| self.attacker.as_deref().map(|a| &a.runtime().resources.motions.attack))
                .context("missing appendage attack")?;
            self.target.receive_hit_appendages(attack, stuck)?;
        }
        Ok(())
    }
    /// 普通攻击本体的角色归属为同一角色。
    fn attacker_character(&mut self, attacker: u32) -> Result<Option<u32>> {
        Ok(Some(attacker))
    }
}
pub(crate) struct InitialEnvironment;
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

pub(crate) struct PvpEnvironment {
    pub(crate) source: [f32; 13],
    pub(crate) target: [f32; 13],
    pub(crate) live: PvpDamageTarget,
}
impl DamageEnvironment for PvpEnvironment {
    /// 936772、937724、9377AC 从攻击来源取基础与无视防御攻击倍率。
    fn source_scaling(&mut self, category: usize) -> f64 {
        f64::from(self.source[category])
    }
    /// 936A5D、9377E6 按被击者的登记等级取防御倍率。
    fn target_scaling(&mut self, category: usize) -> f64 {
        f64::from(self.target[category])
    }
    /// 与普通玩家命中共用防御回调。
    fn on_defense_applied(&mut self) {
        InitialEnvironment.on_defense_applied()
    }
    /// 441A70 决斗场场景编号。
    fn live_mode(&self) -> i32 {
        4
    }
    /// 受击控制端在扣血之前读取浮空和当前生命。
    fn pvp_target(&self) -> PvpDamageTarget {
        self.live
    }
}
