//! 两个普通初始角色的公共命中接收适配器；职业只提供防御覆盖与通知钩子。
use crate::combat::target_kind::ObjectFlags;
use crate::global::attack::{GetAttackType, SetCurrentAttackeDamageAct};
use crate::global::motion::GetOppositeDirection;
use crate::global::object::{GetDirection, GetState, GetXPos, GetYPos, GetZPos, IsMyControlObject};
use crate::global::state::AddSetStatePacketActiveObject;
use crate::global::status::{
    IsSetActiveStatus, IsValidActiveStatus, ReleaseActiveStatus, sendSetActiveStatusPacket,
};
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

impl CharacterRuntime {
    /// 4C1A56 在非 STUCK 受击时挂层。玩家与 APC 的观察席共用，扣血仍由控制席处理。
    pub(crate) fn record_hit_visuals(&mut self, attack: &crate::attack::AttackInfo, back: bool, counter: bool) {
        let r = &mut self.resources;
        self.damage.labels.hit(r.now_ms, back, counter);
        if attack.triggers_weakness(r.statuses.room_seed) {
            r.statuses.attach_weakness(r.now_ms, self.height, r.animation_percent);
        }
    }
}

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

/// 72C8FC、72C921 用本击的 ATK 和防御百分比估算吸收量，72CC59 再取较小的剩余百分比。
/// 以同一个伤害种子重算 9373F0，固定伤害、装备修正与取整仍在原有位置执行，HP 和 MP 各提交一次。
pub(crate) fn calculate_defended(
    target: &mut (impl HitCharacter + ?Sized),
    input: &mut DamageCalculationInput,
    environment: &mut impl DamageEnvironment,
) -> Result<DamageCalculationResult> {
    // 5DD10F 保护容量的参照伤害按 100% 计算，避免 HP、MP 和其他受击消耗再次结算。
    if target.runtime().absorbs_hit(&input.attack) {
        input.event.damage_percent = 100;
        return input.calculate(environment);
    }
    let mut base = input.calculate(environment)?;
    let original = input.event.damage_percent;
    let remaining = target.remaining_damage_percent(base.damage)?.map_or(original, |p| p.min(original));
    let adjusted = target.modify_damage_percent(remaining);
    if adjusted != original {
        input.event.damage_percent = adjusted;
        base=input.calculate(environment)?;
    }
    Ok(base)
}

pub trait HitCharacter {
    /// 944C2E 在实际暴击报告产生后回调 +27C，不由预测伤害或物件所有者代发。
    fn body_critical_report(&mut self, _p:&HpDamagePacket, _position:[i32;3])->Result<()> { Ok(()) }
    /// 73975C、72C573 对比同一次攻击结算前后的死亡位。物件攻击不经过主体回调。
    fn body_life_event(&mut self,_stage:HitCallback,_target:[u16;2],_position:[i32;3],_dead:bool,_stuck:bool,_controlled:bool)->Result<()> {Ok(())}
    /// 仅 +268 明确查询 +32C 的职业动作获取此次防御百分比。
    fn body_checks_defense(&self) -> bool { false }
    /// +264、+268 按本体攻击的实际受体修正本次停顿、攻击力并派发命中特效。
    fn body_hit_callback(&mut self, _stage: HitCallback, _target:[u16;2], _position:[i32;3],
        _bounds:CollisionBox, _stuck:bool, _controller:Option<u16>, _target_controls:bool)->Result<()> {Ok(())}
    /// +26C 只允许本体在目标已确定倒地时重写状态参数，独立物件不继承发射者的覆写。
    fn body_fall_arguments(&mut self, _direction:crate::character::movement::MovementDirection,
        _previous:Option<crate::character::state::DamagePhase>)->Option<Vec<i32>> { None }
    /// 6DEFBB 按单名受体临时改写攻击副本，不能把状态倍率累加到下一名受体。
    fn adjust_contact_attack(&self, _attack:&mut crate::attack::AttackInfo, _statuses:Option<&crate::character::active_status::ActiveStatuses>) {}
    /// +268 在本体有效命中后登记受体的落地状态。无关职业没有追踪容器。
    fn landing_contact(&mut self,_id:[u16;2],_landed:bool,_z:i32){}
    /// +264 对原状态 4 的受体按接触前高度选取攻击副本，不对独立物件应用主体增伤。
    fn adjust_damage_pose_attack(&self, _attack:&mut crate::attack::AttackInfo, _z:i32) {}
    /// 739698 友方可切换独立 ATK，不清除当前攻击的命中历史。
    fn friendly_attack(&self) -> Option<&crate::attack::AttackInfo> {None}
    /// 与攻击目标的通用接触回调分开，友军增益仅在本体命中后触发。
    fn friendly_contact(&mut self, _target:&mut CharacterRuntime) {}
    /// 72CC68 在各防御效果取小之后，应用受击方当前状态的额外百分比。
    fn modify_damage_percent(&mut self, value:i32)->i32 {value}
    /// 角色附加对象对本次控制端伤害的吸收，默认保留公共伤害。
    fn remaining_damage_percent(&mut self,_damage:i32)->Result<Option<i32>>{Ok(None)}
    /// 68C620等攻击者派生回调可由实际受体处理友方物件；使用原攻击者主回调顺序与双方控制权。
    fn consume_passive_attack(&mut self,_object:&mut crate::passive_object::PassiveObject,_source:Option<&CharacterRuntime>)->Result<()> {Ok(())}
    /// 5B85A0 等附加效果接收真实碰撞类的通知，不能从 ATK 路径反推对象类型。
    fn passive_contact(&mut self,_index:u32) {}
    /// 69F3C0 已消费标记球的首次有效碰撞后，把真实受体交给来源。
    fn mark_character(&mut self,_target:[u16;2],_position:[i32;3],_height:i32)->Result<()>{Ok(())}
    /// 碰撞、属性和 HP 必须是活动对象持有的同一个公共实例。
    fn runtime(&self) -> &CharacterRuntime;
    /// 公共扣血和动作请求修改同一个对象，不创建接收端影子状态。
    fn runtime_mut(&mut self) -> &mut CharacterRuntime;
    /// 63A0C0 在目标生命由正变为零时通知物件所有者，不对后续零伤害段重复交付。
    fn object_defeated_target(&mut self, _index: u32, _point: [i32; 3], _height: i32) {}
    /// 命中产生的附加对象使用攻击者此刻的技能与装备修正链。
    fn skill_source(&mut self) -> crate::skill::SkillSource<'_>;
    /// 946C70 对本体攻击的通知在六回调和目标附加效果之后，STUCK 也会到达。
    fn body_attack_appendages(&mut self,_target:[u16;2],_position:[i32;3],_bounds:CollisionBox)->Result<()> {Ok(())}
    /// 946C70 由实际碰撞物件的归属角色调用攻击附加效果。
    fn apply_object_appendages(&mut self,_object:&crate::passive_object::PassiveObject,
                               _target:&mut crate::action::appendage::Appendages,_now:i32) {}
    /// 原 +32C 的职业覆盖，公共基础响应仍由同一个防御对象计算。
    fn defense_response(&mut self, attacker: u32) -> Result<DefenseResponse>;
    /// 受击时传递碰撞源的实际攻击资料，没安装对应附加效果时沿用普通查询。
    fn defense_against(&mut self, attacker: u32, _attack: &crate::attack::AttackInfo) -> Result<DefenseResponse> {
        self.defense_response(attacker)
    }
    /// 9447B5 → 946CF0 在双方主回调和后置回调全部完成后通知目标附加对象。
    fn receive_hit_appendages(&mut self, attack: &crate::attack::AttackInfo, stuck: bool) -> Result<()>;
    /// 仅有使用受击回调的附加对象才要求取得本次实际攻击。
    fn has_hit_appendages(&self)->bool { self.runtime().common_skills.barrier.is_some() }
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
    /// 6E0323 在 +268 本体回调直接取触点，STUCK 也保留接触框和目标纵深。
    fn attack_contact_point(&mut self, _bounds: CollisionBox, _y: i32) -> Result<()> {
        Ok(())
    }
    /// +268 本体接触后处理受击方的附加对象，STUCK 按各自入口处理。
    fn body_status_contact(&mut self,_target:&mut dyn HitCharacter,_bounds:CollisionBox,_stuck:bool)->Result<()> {Ok(())}
    /// 命中成立时按原动作登记后续攻击。练习延迟只推迟交付，不改变本次攻击来源。
    fn follow_up(&mut self, _target: &CharacterRuntime, _bounds: CollisionBox) -> Result<()> {
        Ok(())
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
#[derive(Default)]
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

/// 本体碰撞使用判交时的职业和受体姿态修正，不能套用下一动作的修正。
fn adjust_body_attack(
    attacker: &dyn HitCharacter,
    target: &CharacterRuntime,
    attack: &mut crate::attack::AttackInfo,
) {
    attacker.adjust_contact_attack(attack, Some(&target.resources.statuses));
    if GetState(&target.action) == crate::character::state::CharacterState::Damage {
        attacker.adjust_damage_pose_attack(attack, GetZPos(target));
    }
}

/// 练习场把两个控制端放在同一实例内。13h 在线上只传接触，受击席此时已看见原动作。
/// 这里只保存本地延迟期间会被换招覆盖的攻击资料，不改变报文，也不复制 HP 或状态队列。
pub struct QueuedHit {
    pub packet: HitPacket,
    object: Option<std::sync::Arc<()>>,
    attack: crate::attack::AttackInfo,
    skill: i32,
    direction: crate::character::movement::MovementDirection,
    flags: u32,
}

impl QueuedHit {
    /// 按判交时的来源记录攻击，只有非 STUCK 本体触点能创建追击。此处不扣血、不确认抓取。
    pub fn capture(
        packet: HitPacket,
        attacker: &mut dyn HitCharacter,
        target: &CharacterRuntime,
        object: Option<&mut crate::passive_object::PassiveObject>,
    ) -> Result<Option<Self>> {
        let source = attacker.runtime();
        let (attack, direction, flags, object) = match object {
            Some(o) => {
                // 本地已判交的 13 在此核验一次。到达时攻击框可能已关闭或已用于下一击。
                if o.local_identity() != packet.attacker || !accept_object_hit(o, &packet) {
                    return Ok(None);
                }
                let token = o.queued_contacts.upgrade().unwrap_or_else(|| {
                    let token = std::sync::Arc::new(());
                    o.queued_contacts = std::sync::Arc::downgrade(&token);
                    token
                });
                let attack = o.attack_by_phase(packet.target)
                    .or_else(|| o.attack.clone()).context("missing queued attack")?;
                (attack, o.direction(GetXPos(target)), o.object_flags(), Some(token))
            }
            None => {
                let mut attack = source.resources.motions.attack.clone();
                adjust_body_attack(attacker, target, &mut attack);
                (attack, source.hit_direction_to(target), source.queue.object_flags, None)
            }
        };
        let skill = source.action.getCurrentSkillIndex();
        if object.is_none() && !packet.stuck {
            attacker.follow_up(target, super::hit_receive::hit_contact(&packet))?;
        }
        Ok(Some(Self { packet, object, attack, skill, direction, flags }))
    }

    /// 到达时走一次原接收链。+268 可按当前试探动作确认抓取，受击方仍使用判交帧的 ATK。
    pub fn deliver(
        mut self,
        attacker: &mut crate::jobs::player::PlayerCharacter,
        target: &mut dyn HitCharacter,
        rules: &DamageRules,
        now: i32,
    ) -> Result<CharacterHitResult> {
        let Some(token) = self.object.take() else {
            return receive_character_hit(&self.packet, Some(attacker), target, rules, None, true, Some(&self));
        };
        // 只在原施放者的实例中匹配。退场的来源不再参与判交，同号新物件也不能接管命中。
        let handle = std::sync::Arc::downgrade(&token);
        // 消费这一份通知后，单次直击可以正常收尾；弱引用仍唯一标识当时的实例。
        drop(token);
        let mut live = std::mem::take(&mut attacker.objects.instances);
        let mut retired = std::mem::take(&mut attacker.objects.retired_contacts);
        let result = if let Some(o) = live.iter_mut().chain(&mut retired)
            .find(|o| o.queued_contacts.ptr_eq(&handle))
        {
            let current = o.attack.replace(self.attack.clone());
            let native = o.native_contact_only();
            let result = receive_character_hit(&self.packet, Some(attacker), target, rules, Some(o), true, Some(&self));
            o.attack = current;
            result.and_then(|hit| {
                if native { o.finish_native_contact_attempt()?; }
                Ok(hit)
            })
        } else {
            Ok(CharacterHitResult::default())
        };
        attacker.objects.restore_hit_instances(live);
        attacker.objects.retired_contacts = retired;
        let hit = result?;
        if hit.received && !self.packet.stuck {
            attacker.objects.queued_projectile_contact(&handle, &self.packet, now)?;
        }
        Ok(hit)
    }
}

/// 物件资格与一次性命中次数在受理接触时检查。网络通知仍需通过全部校验。
fn accept_object_hit(o: &mut crate::passive_object::PassiveObject, packet: &HitPacket) -> bool {
    !o.dead && o.accepts_notified_attack() && o.attack.is_some() && !o.excludes_target(packet.target)
        && o.accepts_temporary_hit(packet) && o.consume_triggered_contact(packet.target)
        && o.accepts_local_pursuit(packet)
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
    receive_character_hit(packet, Some(attacker), target, rules, object, true, None)
}
/// 队友即使允许受击也不消耗敌方命中限定的感电次数。
pub fn receive_party_hit(
    packet: &HitPacket,
    attacker: &mut dyn HitCharacter,
    target: &mut dyn HitCharacter,
    rules: &DamageRules,
    object: Option<&mut crate::passive_object::PassiveObject>,
) -> Result<CharacterHitResult> {
    receive_character_hit(packet, Some(attacker), target, rules, object, false, None)
}
/// 即时伤害对象可能以受击者自身为归属，不为此复制角色和装备。
pub fn receive_status_hit(
    packet: &HitPacket,
    attacker: Option<&mut dyn HitCharacter>,
    target: &mut dyn HitCharacter,
    rules: &DamageRules,
    object: &mut crate::passive_object::PassiveObject,
) -> Result<CharacterHitResult> {
    receive_character_hit(packet, attacker, target, rules, Some(object), false, None)
}
/// 两种队伍关系共享六次回调与控制端属性结算。
fn receive_character_hit(
    packet: &HitPacket,
    attacker: Option<&mut dyn HitCharacter>,
    target: &mut dyn HitCharacter,
    rules: &DamageRules,
    mut object: Option<&mut crate::passive_object::PassiveObject>,
    enemy: bool,
    queued: Option<&QueuedHit>,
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
        || target.runtime().network_identity != Some(packet.target)
        || target.runtime().held_desperado_actor()
        || queued.is_none() && object.as_deref_mut().is_some_and(|o| !accept_object_hit(o, packet))
    {
        return Ok(CharacterHitResult::default());
    }
    let mut pair = Pair {
        queued,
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
    // 67657F 角色和 APC 用 +400 的实际死亡位。14 未到达时仅保留此次 13，不请求 HP。
    if received && !packet.stuck && !pair.intercepted && pair.object.as_ref().is_some_and(|o|o.desperado)
        && let Some(cast)=pair.attacker.as_deref().and_then(|a|a.runtime().desperado_cast.clone()) {
        pair.target.runtime_mut().note_desperado_actor(cast, packet.attacker);
    }
    if received && !pair.intercepted && !packet.stuck && let Some(a) = pair.attacker.as_deref_mut() {
        a.runtime_mut().kalla_contact(
            pair.object.as_deref(), packet.target, crate::combat::hit_receive::hit_contact(packet),
            pair.target.runtime().position(),
        );
    }
    if received
        && !pair.intercepted
        && let Some(object) = pair.object.as_deref_mut()
    {
        if let Some(status) = object.record_group_hit(packet.target, packet.stuck)
            && let Some(a) = pair.attacker.as_deref()
        {
            let source = ActiveStatusSource::character(a.runtime())?;
            sendSetActiveStatusPacket(pair.target.runtime_mut(), &status, source)?;
        }
        let t=pair.target.runtime();
        object.launcher_contact(packet.target,t.position(),t.height,crate::combat::hit_receive::hit_contact(packet),t.resources.now_ms)?;
        object.flash_contact(t.resources.now_ms)?;
        if IsMyControlObject(t) {
            object.local_flash_contact();
        }
        object.sniping_contact();
        object.frost_contact(t.position(),Some(packet.target),packet.stuck,t.resources.now_ms)?;
        if !packet.stuck {
            object.contact_effect(crate::combat::hit_receive::hit_contact(packet),crate::passive_object::ContactTarget{position:t.position(),height:t.height,identity:t.network_identity},t.resources.now_ms)?;
            object.record_hit(packet.target);
            object.peer_contact_ms = Some(t.resources.now_ms);
            object.ancient_pull_hit(packet.target, false, t.skill_effects.ungrabbable, t.resources.now_ms);
            // 690E30 的 +310 只在非 STUCK 且接受抓取时挂状态九，不覆盖受体的位移。
            object.collider_hold(packet.target, t.resources.now_ms, || crate::character::grab::Grab::eligible(t));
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
            // 角色取被动对象的实际攻击资料，动作仍进入角色状态请求队列。
            if let Some(args) = object.launch_reaction(
                IsMyControlObject(t), packet.stuck, object.direction(crate::global::object::GetXPos(t)) as i32, crate::global::object::GetZPos(t),
                || {
                    if !crate::character::grab::Grab::eligible(pair.target.runtime()) {
                        return Ok(None);
                    }
                    object.attack.as_ref().map(|attack| pair.target.defense_against(1, attack)).transpose()
                },
            )? {
                crate::global::state::AddSetStatePacketActiveObject(
                    &mut pair.target.runtime_mut().queue,
                    crate::character::state::CharacterState::Damage, args, 0, true,
                );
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
                IsSetActiveStatus(pair.target.runtime_mut(), &request, source)?;
            }
        }
    }
    if let Some(report) = pair.report {
        pair.target.runtime_mut().record_damage_report(report)?;
        if report.critical && pair.object.is_none() && let Some(source) = &mut pair.attacker {
            source.body_critical_report(&report, pair.target.runtime().position())?;
        }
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
    queued: Option<&'a QueuedHit>,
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
    if !IsMyControlObject(source) || !object.native_controls() || object.piercing_power.is_none() {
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
    /// 物件已临时装回该段 ATK，需保留 +264 在受击前施加的修正。本体才直接读取排队副本。
    fn attack(&self) -> &crate::attack::AttackInfo {
        self.object
            .as_deref()
            .and_then(|o| o.attack.as_ref())
            .or_else(|| self.queued.map(|hit| &hit.attack))
            .or_else(|| if !self.enemy && self.object.is_none() { self.attacker.as_deref()?.friendly_attack() } else {None})
            .unwrap_or(&self.source().resources.motions.attack)
    }
    /// 679D6A → 67A011 → 4AA706。STUCK 同样进入控制端贯穿判断，抽样早于目标特效和伤害。
    fn attacker_hit(&mut self, stuck: bool, contact: CollisionBox) -> Result<()> {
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
        // 69EAE1 在同一 +268 的基础贯穿与目标 +274 前请求解除束缚。
        if object.pluto_releases(stuck, &self.target.runtime().resources.statuses) {
            ReleaseActiveStatus(
                self.target.runtime_mut(),
                crate::character::active_status::ActiveStatus::Hold,
                true,
            )?;
        }
        if !stuck && self.enemy && object.anti_gravity_starter() {
            object.gravity_character(actor, self.target)?;
        }
        if object.gunner_bullet {
            // 679B63 在受体 +274 之前查询这发子弹的防御应答。弩箭即使 STUCK 也覆盖前一目标。
            let wall = self.target.runtime().common_skills.ice_wall;
            let silver = !stuck && object.elemental_bullet() && self.target
                .defense_against(1, object.attack.as_ref().context("missing gunner attack")?)?
                .with_ice_wall(wall, ObjectFlags(object.object_flags()).isMeleeAttack()).damage_percent > 0;
            let r = actor.runtime_mut();
            object.bullet_contact(
                self.packet.target, self.target.runtime().position(), contact,
                silver.then_some(&[]), r.resources.now_ms, || r.damage.random_value(),
            )?;
        }
        if !stuck && let Some(skill) = object.reinforcement(self.packet.target, actor.skill_source()) {
            object.record_reinforcement(skill, self.packet.target, self.target.runtime().position(), contact,
                || actor.runtime_mut().damage.random_value());
        }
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
        // 4EF50B 不把被动对象的所有者当成本体命中。4BFA08 继续检查实际受体控制权。
        if self.object.is_none() && let Some(attacker) = self.attacker.as_deref_mut()
            && let Some((slot,source))=self.target.runtime_mut().creature_counter(stuck)? {
            attacker.runtime_mut().request_active_status(&slot,source)?;
        }
        let target = self.target.runtime();
        let direction = self.object.as_deref().map_or_else(
            || self.source().hit_direction_to(target),
            |o| o.direction(GetXPos(target)),
        );
        let direction = self.queued.map_or(direction, |hit| hit.direction);
        let mut attack = self
            .object
            .as_deref()
            .and_then(|o| if self.queued.is_some() {
                o.attack_by_hit_count(self.packet.target)
            } else {
                o.shock_attack(self.packet.target)
            })
            .unwrap_or_else(|| self.attack().clone());
        if self.queued.is_none() && self.object.is_none()
            && let Some(attacker) = self.attacker.as_deref()
        {
            adjust_body_attack(attacker, target, &mut attack);
        }
        if self.object.as_deref().is_some_and(|o| o.suppress_blast_reaction(self.packet.target)) {
            SetCurrentAttackeDamageAct(&mut attack, 0);
        }
        let attacker_flags=self.object.as_deref().map_or_else(||self.source().queue.object_flags,|o|o.object_flags());
        let attacker_flags = self.queued.map_or(attacker_flags, |hit| hit.flags);
        let wall=self.target.runtime().common_skills.ice_wall;
        if let Some(id) = self.attacker.as_deref().and_then(|a| a.runtime().network_identity) {
            self.target.runtime_mut().follow_defense(&attack, crate::action::Key::Character(id));
        }
        self.target.before_defense(DefenseHit {
            attack: &attack,
            direction,
            contact,
            stuck,
            seed: Some(self.seed as u32),
            attacker_flags,
        })?;
        // 原 4FB830 在 STUCK 门之前也查询防御；普通命中在此安装目标的命中暂停。
        let feedback = self.target.defense_against(1, &attack)?.with_ice_wall(wall, ObjectFlags(attacker_flags).isMeleeAttack());
        self.target.runtime_mut().defense_wear(&attack, feedback, stuck);
        if attack.can_combo() && feedback.kind != 3
            && (feedback.kind != 2 || feedback.damage_percent > 0)
        {
            let target = self.target.runtime();
            self.combo_airborne = Some(
                GetState(&target.action) == crate::character::state::CharacterState::Damage
                    && GetZPos(target) > 0,
            );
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
                    contact,
                    GetYPos(self.target.runtime()),
                    direction,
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
                GetOppositeDirection(self.object.as_deref().map_or(
                    GetDirection(&source.resources),
                    |o| {
                        if o.motion.right {
                            crate::character::movement::MovementDirection::Right
                        } else {
                            crate::character::movement::MovementDirection::Left
                        }
                    }))
            } else {
                direction
            };
            let y = GetYPos(target);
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
            &attack,
            direction,
            GetDirection(&target.resources),
        );
        let counter_attack = character_counter_attack(&attack, GetState(&target.action));
        self.target.runtime_mut().record_hit_visuals(&attack, back_attack, counter_attack);
        self.back_attack = back_attack;
        self.counter_attack = counter_attack;
        // 场地物件没有角色属性来源。绝不能用受击者自身的武器、强化和暴击再次放大伤害。
        let field = self.attacker.is_none() && self.object.as_deref().is_some_and(|o| {
            o.device_attack() || o.map_append_hit_only()
                || crate::character::active_status::StatusAttack::native(o.definition.index as u16)
        });
        let mut shield_damage = 0;
        let shielded = feedback.kind != 3 && self.target.runtime().absorbs_hit(&attack);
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
            if self.object.is_none() && self.attacker.is_some() && IsMyControlObject(self.target.runtime()) {
                use crate::character::equipment_effects::damage::{target_request,TargetRequest};
                let weapon=self.source().resources.worn_ids[9];
                let skill = self.queued.map_or_else(|| self.source().action.getCurrentSkillIndex(), |hit| hit.skill);
                let target=self.target.runtime_mut();
                match target_request(weapon,skill,target.hp.value,||target.damage.random_value()) {
                    Some(TargetRequest::Hp(hp))=>{target.request_hp(hp,false)?;}
                    Some(TargetRequest::Status(kind, level, duration)) => {
                        target.apply_registered_status(kind, level, Some(duration), owner)?;
                    }
                    None=>{}
                }
            }
            self.target
                .runtime_mut()
                .apply_attack_statuses(&attack, owner)?;
            let response = self.target.defense_against(1, &attack)?.with_ice_wall(wall, ObjectFlags(attacker_flags).isMeleeAttack());
            let has_damage = attack.has_damage();
            let mut value = if (response.damage_percent > 0 || shielded) && has_damage {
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
                input.defender.critical_resistance -=
                    target.damage.physical_vulnerability(GetAttackType(&attack));
                input.event.hp_damage_addition = attack.weakness_damage(
                    target.resources.statuses.room_seed,
                    target.hp.value,
                    None,
                );
                let bullet = self.object.as_deref().is_some_and(|o| o.gunner_bullet);
                target.resources.equipment_damage.specific.defend(target, &mut input, self.object.is_some(), bullet);
                target
                    .resources
                    .equipment_damage
                    .defend(&mut input, target.hp.value, target.resources.statuses.mode, || {
                        target.attributes.integer("[hp max]")
                    })?;
                if !field {
                    source.apply_equipment_hit(&mut input, target.position(), self.object.is_none(), bullet, None);
                }
                if let Some(o) = self.object.as_deref() {
                    input.event.attacker_passive_template = o.definition.index as i32;
                    input.event.defender_has_appendage_6 = IsValidActiveStatus(
                        target,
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
                    let mut environment=BattleEnvironment {
                        mode: 4,
                        // 451B60 未在房间平衡表登记的 APC 和场地对象使用一倍。
                        source: source_row.unwrap_or([1.; 13]),
                        target: r.attributes.pvp.unwrap_or([1.; 13]),
                        live: Some(PvpDamageTarget {
                            object_flags: r.queue.object_flags,
                            active: Some(PvpActiveTarget {
                                state: GetState(&r.action),
                                height: GetZPos(r),
                            }),
                            character: Some(PvpCharacterTarget {
                                hp: r.hp.value,
                                maximum_hp: r.attributes.integer("[hp max]")?,
                            }),
                        }),
                    };
                    calculate_defended(self.target,&mut input,&mut environment)?
                } else {
                    let mut environment = input.event.room_environment(
                        r.attributes.war_room_level, source_row, r.attributes.pvp);
                    calculate_defended(self.target,&mut input,&mut environment)?
                }
            } else {
                DamageCalculationResult {
                    damage: 0,
                    critical: false,
                    recorded_additional_damage: 0,
                }
            };
            let before = self.target.runtime().hp.value;
            if shielded {
                shield_damage = value.damage;
                value.damage = 0;
                value.recorded_additional_damage = 0;
                value.critical = false;
            } else {
                let root = self.attacker.as_deref().and_then(|a| a.runtime().network_identity);
                value.damage = self.target.runtime_mut().apply_damage_from(&attack, value.damage, root)?;
            }
            let hp = self.target.runtime().hp.value;
            if attack.reports_hit_damage() {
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
        let reaction = if attack.reacts_to_hit(true) {
            let response = self.target.defense_against(1, &attack)?.with_ice_wall(wall, ObjectFlags(attacker_flags).isMeleeAttack());
            let rigidity = if field { 0 } else { self.source().attributes.hit_stun.integer() };
            self.target
                .runtime_mut()
                .receive_hit_reaction(&attack, response, direction, rigidity, counter_attack)?
        } else {
            None
        };
        // 13h 只登记真正进入普通地面硬直分支的命中，实扣由随后本机或对端的 14h 提供。
        self.target.runtime_mut().track_standing_contact(
            self.packet,
            self.enemy && attack.reports_hit_damage()
                && reaction == Some(crate::character::state::CharacterState::Knockback),
        );
        if shielded {
            self.target.runtime_mut().consume_shield(&attack, shield_damage, direction)?;
        }
        if let Some(a) = self.attacker.as_deref() {
            self.target.runtime_mut().counter_lightning(&attack, a.runtime().position(), self.seed as u32)?;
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
        if callback==HitCallback::Attacker && !stuck
            && let Some((duration,changes,(category,limit)))=self.object.as_deref().and_then(|o|o.acid_changes()) {
            let target=self.target.runtime_mut();
            target.common_skills.limited_foreign_changes(category,limit,99,target.resources.now_ms,duration,changes);
        }
        // 5F54AA 的第四项为一，指定由攻击方直接请求；已结算参数不再走 ATK 槽概率。
        if callback==HitCallback::Attacker && let Some(object)=self.object.as_deref_mut()
            && let Some(attacker)=self.attacker.as_deref_mut() {
            if !stuck && object.target_it_contact() {attacker.mark_character(self.packet.target,object.position(),self.target.runtime().height)?;}
            let target=self.target.runtime_mut();
            if let Some((source,slot))=object.void_contact(attacker.runtime_mut(),self.packet.target,target.queue.object_flags)? {
                let packet=source.packet(self.packet.target,&slot);
                target.install_status_packet(&packet,source)?;
                attacker.runtime_mut().resources.statuses.outgoing.push(packet);
            }
        }
        if let Some(phase) = callback.attack_modifier_phase()
            && let Some(object) = self.object.as_deref_mut()
        {
            let target = self.target.runtime();
            object.contact_modifiers(
                phase,
                crate::combat::target_kind::HitTarget::Character(ObjectFlags(target.queue.object_flags)),
                |attack| character_counter_attack(attack, GetState(&target.action)),
            );
        }
        if callback == HitCallback::AttackerBefore && let Some(object) = self.object.as_deref_mut() {
            object.adjust_contact_distance(contact);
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
                let blocked = callback == HitCallback::Attacker
                    && attacker.body_checks_defense()
                    && self
                        .target
                        .defense_against(1, self.queued.map_or(&attacker.runtime().resources.motions.attack, |hit| &hit.attack))?
                        .damage_percent
                        <= 0;
                if matches!(
                    callback,
                    HitCallback::AttackerBefore | HitCallback::AttackerAfter
                ) {
                    let t = self.target.runtime();
                    attacker.body_life_event(
                        callback,
                        self.packet.target,
                        t.position(),
                        t.hp.dead,
                        stuck,
                        IsMyControlObject(t),
                    )?;
                }
                if callback == HitCallback::Attacker && !stuck && !blocked {
                    let t = self.target.runtime();
                    let landed = GetState(&t.action)
                        == crate::character::state::CharacterState::Damage
                        && t.damage.landed_after_bounce(crate::global::state::GetDownState(&t.action));
                    attacker.landing_contact(self.packet.target, landed, GetZPos(t));
                }
                attacker.body_hit_callback(
                    callback,
                    self.packet.target,
                    self.target.runtime().position(),
                    *contact,
                    stuck || blocked,
                    Some(self.packet.target[1]),
                    IsMyControlObject(self.target.runtime()),
                )?;
                attacker.hit_notification(callback, stuck)?;
                if callback == HitCallback::AttackerAfter && !stuck {
                    use crate::character::state::CharacterState;
                    let target = self.target.runtime_mut();
                    if IsMyControlObject(target)
                        && target.queue.object_flags & 0x11 == 0x11
                        && target
                            .pending_request()
                            .is_some_and(|q| q.state == CharacterState::Damage)
                    {
                        let direction = attacker.runtime().hit_direction_to(target);
                        let previous = (GetState(&target.action) == CharacterState::Damage)
                            .then_some(crate::global::state::GetDownState(&target.action));
                        if let Some(args) = attacker.body_fall_arguments(direction, previous) {
                            AddSetStatePacketActiveObject(
                                &mut target.queue,
                                CharacterState::Damage,
                                args,
                                3,
                                true,
                            );
                        }
                    }
                }
                if callback == HitCallback::Attacker {
                    attacker.attack_contact_point(*contact, GetYPos(self.target.runtime()))?;
                    attacker.body_status_contact(self.target,*contact,stuck)?;
                    if !stuck {
                        if !self.enemy {attacker.friendly_contact(self.target.runtime_mut());}
                        attacker.contact(self.target,*contact)?;
                        if self.queued.is_none() {
                            attacker.follow_up(self.target.runtime(), *contact)?;
                        }
                    }
                }
            }
        } else if callback==HitCallback::TargetAfter {
            finish_target_hit(self.target,stuck)?;
        } else {
            self.target.hit_notification(callback, stuck)?;
        }
        match callback {
            HitCallback::Attacker => {
                if let Some(object)=self.object.as_deref_mut() {
                    // 657C2D 与怪物共用 +310，控制端只登记本次通过受击和防御检查的角色。
                    // 6B222C 的角色受体走 +310，未要求 +30C 的普通投技开关。
                    if object.spear_accepts_contact(stuck)
                        && crate::global::attack::IsHoldable(self.target,1)?
                        && self.target.runtime().hit_damage_type()==0 && self.target.defense_response(1)?.kind==0 {
                        object.pin_spear_target(self.packet.target);
                    }
                    object.release_extruder(self.packet.target);
                    if object.collecting_extruder(self.packet.target,stuck)
                        && crate::global::attack::IsHoldable(self.target,1)? {object.extruder_hit(self.packet.target);}
                    if object.collecting_typhoon(self.packet.target, stuck)
                        && crate::global::attack::IsHoldable(self.target, 1)? {
                        object.typhoon_hit(self.packet.target, false, false);
                    }
                    self.target.consume_passive_attack(object,self.attacker.as_deref().map(|a|a.runtime()))?;
                }
                self.attacker_hit(stuck, *contact)?;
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
        if !stuck
            && !self.intercepted
            && !self.target.runtime().hp.dead
            && let Some(object) = self.object.as_deref()
        {
            let t = self.target.runtime_mut();
            let at = t.position();
            let now = t.resources.now_ms;
            t.resources
                .statuses
                .attach_emp(object, self.packet.target, now);
            t.resources.statuses.object_hit_effects(
                self.packet,
                object.definition.index,
                now,
                at,
                t.height,
                IsMyControlObject(t),
            );
        }
        if self.target.has_hit_appendages() {
            let attack = self.object.as_deref().and_then(|o| o.attack.as_ref())
                .or_else(|| self.queued.map(|hit| &hit.attack))
                .or_else(||if !self.enemy && self.object.is_none() {self.attacker.as_deref()?.friendly_attack()} else {None})
                .or_else(|| self.attacker.as_deref().map(|a| &a.runtime().resources.motions.attack))
                .context("missing appendage attack")?;
            self.target.receive_hit_appendages(attack, stuck)?;
        }
        Ok(())
    }
    /// 5D6980 使用完成六回调后的实际物件和当前 ATK，双方通过同一份命中通知重放。
    fn character_hit_effects(&mut self,_character:u32,_attacker:u32,_target:u32,_contact:&mut CollisionBox,stuck:bool)->Result<()> {
        if self.object.is_none() && let Some(owner) = self.attacker.as_deref_mut() {
            owner.body_attack_appendages(self.packet.target,self.target.runtime().position(),*_contact)?;
        }
        // 5E0790 的攻击者必须是本人或 CNGunnerBullet，其他技能物件不会二次触发。
        if !stuck && self.attacker.as_deref().is_some_and(|a| a.runtime().has_revenge())
            && self.object.as_deref().is_none_or(|o| o.gunner_bullet)
            && self.target.runtime().queue.object_flags & 0x11 == 0x11
            && self.target.runtime().hit_damage_type() != 2 && self.attack().can_counter_attack()
        {
            let attack = self.attack().clone();
            if self.target.defense_against(1, &attack)?.damage_percent != 0 {
                let pos = self.target.runtime().position();
                self.attacker.as_deref_mut().unwrap().runtime_mut().trigger_lightning(true, pos, self.seed as u32)?;
            }
        }
        if !stuck && let (Some(owner),Some(object))=(self.attacker.as_deref_mut(),self.object.as_deref()) {
            let target=self.target.runtime_mut();
            if target.queue.object_flags&0x11==0x11 {
                owner.apply_object_appendages(object,&mut target.appendages,target.resources.now_ms);
                target.appendages.elemental_weak.project(&mut target.attributes.elemental_weak);
            }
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
    fn source_scaling(&mut self, category: usize) -> f64 {
        crate::global::stage::GetAbilityConvertRate(None, category)
    }
    /// 同一明确普通上下文的目标倍率。
    fn target_scaling(&mut self, category: usize) -> f64 {
        crate::global::stage::GetAbilityConvertRate(None, category)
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

pub(crate) struct BattleEnvironment {
    pub(crate) mode: i8,
    pub(crate) source: [f32; 13],
    pub(crate) target: [f32; 13],
    pub(crate) live: Option<PvpDamageTarget>,
}

impl DamageEvent {
    /// 936933、9369A5 从本档取伤害浮动与防御等级。451290 未登记的对象经 B27FE0 返回一倍。
    pub(crate) fn room_environment(
        &mut self,
        basis: Option<i16>,
        source: Option<[f32; 13]>,
        target: Option<[f32; 13]>,
    ) -> BattleEnvironment {
        if let Some(level) = basis {
            self.mode = 6;
            self.mode6_level = level;
        }
        // 44ABC0 在普通地下城也查询 5879C0。只有战场用档位替代伤害浮动和防御等级。
        BattleEnvironment {
            mode: self.mode,
            source: source.unwrap_or([1.; 13]),
            target: target.unwrap_or([1.; 13]),
            live: None,
        }
    }
}

impl DamageEnvironment for BattleEnvironment {
    /// 936772、937724、9377AC 从攻击来源取基础与无视防御攻击倍率。
    fn source_scaling(&mut self, category: usize) -> f64 {
        crate::global::stage::GetAbilityConvertRate(Some(&self.source), category)
    }
    /// 936A5D、9377E6 按被击者的登记等级取防御倍率。
    fn target_scaling(&mut self, category: usize) -> f64 {
        crate::global::stage::GetAbilityConvertRate(Some(&self.target), category)
    }
    /// 与普通玩家命中共用防御回调。
    fn on_defense_applied(&mut self) {
        InitialEnvironment.on_defense_applied()
    }
    /// 9373F0 的末段只在模式 4 追加决斗场减伤。
    fn live_mode(&self) -> i32 {
        i32::from(self.mode)
    }
    /// 受击控制端在扣血之前读取浮空和当前生命。
    fn pvp_target(&self) -> PvpDamageTarget {
        self.live.expect("PVP target missing")
    }
}
