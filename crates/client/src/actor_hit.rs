//! 共用碰撞资格、历史、敌我关系、接触框量化与命中通知。
use dnf_game::global::animation::CurrentAnimationProc;
use dnf_game::global::attack::AddHitObject;
use dnf_game::global::object::{GetDirection, GetXPos, IsMyControlObject};
use dnf_game::global::status::IsValidActiveStatus;
use anyhow::{Context, Result};
use dnf_game::character::active_status::ActiveStatus;
use dnf_game::{
    character::{movement::MovementDirection, runtime::CharacterRuntime},
    collision::{CollisionBox, intersect_animation_boxes},
    combat::{
        hit_attempt::{AttackPermissions, HitAttempt, HitEnvironment, attempt_hit},
        hit_dispatch::{
            HitDispatchEnvironment, HitDispatchRequest, StuckAttackValues, dispatch_hit,
            quantize_hit_contact,
        },
        hit_history::CollisionHitHistories,
        relation::EnemyRelationContext,
    },
    jobs::player::PlayerCharacter,
    passive_object::PassiveObject,
    random::{SeededRandom, next_time_random},
};
use dnf_protocol::peer::HitPacket;

use std::collections::BTreeMap;
#[cfg(test)]
mod noirpera;
/// 按目标保留命中和 STUCK 时刻，时钟由当前会话提供。
pub(crate) struct HitTiming<'a> {
    pub last_hit: Option<i32>,
    pub last_stuck: &'a mut i32,
    pub clock: &'a mut fn() -> u32,
}

/// 模拟场地创建消息到达后由受击角色检查 4FB700、计时器和本轮历史。
#[test]
fn swordman_saya_player_hit() -> Result<()> {
    use dnf_game::character::{StateRequest, state::CharacterState};
    let pvf = dnf_pvf::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let mut caster = PlayerCharacter::load_job(&pvf, 0, [300., 100., 0.], 1, 0, 60, 2)?;
    let mut target = PlayerCharacter::load_job(&pvf, 0, [300., 100., 0.], 1, 0, 60, 4)?;
    caster.runtime.network_identity = Some([0x111, 11]);
    target.runtime.network_identity = Some([0x111, 22]);
    caster.install_skills(&pvf, &[[36, 1]])?;
    for arguments in [vec![0, 0, 36, 500, 600, 0, 4, 0], vec![1]] {
        caster.receive_state(&StateRequest {
            state: CharacterState::Casting,
            arguments,
            priority: 1,
            sent: true,
        })?;
    }
    caster.runtime.controlling = false;
    let mut last_stuck = -1;
    let mut clock: fn() -> u32 = || 0;
    for (now, local, teams, expected) in [
        (37, false, [1, 2], false),
        (37, true, [1, 1], false),
        (37, true, [1, 2], true),
        (37, true, [1, 2], false),
        (1036, true, [1, 2], false),
        (1037, true, [1, 2], true),
        (4200, true, [1, 2], true),
        (4201, true, [1, 2], true),
        (4202, true, [1, 2], true),
        (4203, true, [1, 2], false),
    ] {
        if caster.runtime.resources.now_ms != now {
            caster.objects.advance(now, [0; 3], true)?;
            caster.runtime.resources.now_ms = now;
        }
        target.runtime.controlling = local;
        let mut instances = std::mem::take(&mut caster.objects.instances);
        let packet = attempt_player_hit(
            &mut caster,
            &mut target,
            instances.first_mut(),
            None,
            teams,
            HitTiming {
                last_hit: None,
                last_stuck: &mut last_stuck,
                clock: &mut clock,
            },
        )?;
        assert_eq!(
            packet.is_some(),
            expected,
            "time {now} teams {teams:?} local {local}"
        );
        if let Some(hit) = packet {
            assert_eq!(hit.attacker, instances[0].local_identity());
            assert_eq!(hit.target, [0x111, 22]);
        }
        caster.objects.instances = instances;
    }
    Ok(())
}

/// 4F91F7 → ADABE0 首次命中可能早于绘制，先选定当前帧再检查受击框及 +32C 防御响应。
fn can_receive_contact(
    target: &mut PlayerCharacter,
    attacker: u32,
    attack: Option<&dnf_game::attack::AttackInfo>,
) -> Result<bool> {
    use dnf_game::combat::character_hit::HitCharacter;
    let res = &mut target.runtime.resources;
    if res.motions.current_frame().is_none() {
        CurrentAnimationProc(&mut res.motions, res.now_ms)?;
    }
    if !target.runtime.can_receive_checked_hit() {
        return Ok(false);
    }
    let Some(attack) = attack else { return Ok(true); };
    let response = target.defense_against(attacker, attack)?;
    Ok(response.kind != 3 && response.damage_percent != 0)
}

/// 已按发包席验证施放者。先检查实际受体及两项开关，再消费当前动作的直击次数。
pub(crate) fn accept_direct_hit(
    source: &mut PlayerCharacter,
    target: &mut PlayerCharacter,
    packet: &HitPacket,
) -> Result<bool> {
    if target.runtime.network_identity != Some(packet.target) {
        return Ok(false);
    }
    if source.home_run_confirmation(packet.target)
        && (packet.stuck || !can_receive_contact(target, 1, Some(&source.runtime.resources.motions.attack))?)
    {
        return Ok(false);
    }
    Ok(source.receive_direct(packet.target))
}

/// 同一碰撞源针对房间内不同目标分别记忆命中，对等身份只在封送时使用。
pub(crate) fn attempt_player_hit(
    attacker: &mut PlayerCharacter,
    target: &mut PlayerCharacter,
    mut object: Option<&mut PassiveObject>,
    direct: Option<CollisionBox>,
    teams: [i32; 2],
    HitTiming {
        last_hit,
        last_stuck,
        clock,
    }: HitTiming<'_>,
) -> Result<Option<HitPacket>> {
    // +24 附加回调已经在命中派发时提交指定受体；扫描场地不可再生成第二次直击。
    if object.as_deref().is_some_and(PassiveObject::triggered_contact) {
        return Ok(None);
    }
    // 68E780的手动4FAF50已选定受体；两flags属于+308/STUCK，不得借用队伍参数或ANI判交。
    let native=if direct.is_none() && let Some(o)=object.as_deref_mut()
        && (o.native_contact_only() || target.runtime.network_identity.is_some_and(|id|o.pending_character_contact(id))) {
        // 6BF1CA 的指定接触只取一次，落雷仍可用原 ANI 接触周围的其他角色。
        let hit=target.runtime.network_identity
            .and_then(|id|o.take_native_contact_for(dnf_game::action::Key::Character(id)));
        if hit.is_none() && o.native_contact_only(){return Ok(None)}
        hit
    }else{None};
    use dnf_game::combat::character_hit::HitCharacter;
    // 指定受体的 13 只由施放端发出。相同受体的自动判交不可再由决斗场受击端提交。
    if object.is_none() && direct.is_none() && target.runtime.network_identity
        .is_some_and(|id| attacker.home_run_confirmation(id))
    {
        return Ok(None);
    }
    let source = &attacker.runtime;
    if let (Some(o),Some(id)) = (object.as_deref(),target.runtime.network_identity)
        && o.excludes_target(id) {
        return Ok(None);
    }
    // 4FAF50 指定的直接接触不经过 51D8C0 的攻击框登记，抓取确认后本体已关闭普通碰撞。
    if direct.is_none() && object.is_none() && !source.attack_enabled {
        return Ok(None);
    }

    let now = source.resources.now_ms;
    let target_id = if source.regeneration_scene.pvp_elapsed_ms.is_some() || teams[0] == teams[1] || source.combat_team()!=target.runtime.combat_team() || target.skill_environment.modifier.ai.is_some() || attacker.skill_environment.modifier.ai.is_some() {
        dnf_game::combat::hit_history::HitHistory::party_target(
            target.runtime.network_identity.context("target missing")?,
        )
    } else {
        2
    };
    let mut histories =
        CollisionHitHistories::from_owners(BTreeMap::from([(1, 1), (target_id, target_id)]))?;
    histories
        .objects
        .get_mut(&1)
        .expect("registered attacker")
        .history = object
        .as_deref()
        .map_or_else(||source.resources.motions.hit_history.clone(), |o|o.with_collision_history(Clone::clone));
    let history_count = histories.objects[&1].history.objects.len() as i32;
    let shared = source.damage.random.clone();
    let mut random = shared.borrow_mut();
    let mut environment = Environment {
        object: object.as_deref(),
        friendly: if object.is_none() && teams[0]==teams[1]
            && !source.damage.enemy_relation(teams[0] as u16,teams[1] as u16,false) {
            attacker.friendly_attack()
        }else{None},
        source: Some(source),
        target,
        teams,
        contact: None,
        packet: None,
        history_count,
        now,
        last_hit,
        last_stuck,
        random: &mut random,
        clock,
    };
    let slash=if environment.object.is_none() {
        let t=&environment.target.runtime;
        t.network_identity.and_then(|id|source.ghost_slash_contact(id,t.position(),t.height))
    } else {None};
    let hit = if let Some((contact,flags))=native {
        if !environment.is_controlled(1)? {false}else {
            environment.dispatch_hit(1,target_id,contact,flags[0]!=0,flags[1]!=0)?;
            environment.packet.is_some()
        }
    } else if let Some(contact) = slash.or_else(||environment.object.and_then(|o| {
        let t=&environment.target.runtime;
        let id=t.network_identity?;
        o.kalla_contact_point(id).or_else(||{
            if o.definition.index==20042{return o.rasa_contact(id,t.position(),t.height);}
            if o.definition.index!=20021 && !o.gravity_direct(){return None;}
            // 647EF9 直接攻击的碰撞中心取目标 Z 加主体高度的一半。
            o.shock_contact(id,t.position(),t.height)
        })
    })) {
        // 646DC0 由攻击方控制端发起直击，复用 4FAF50 的 STUCK 和通知。
        let controller = if environment
            .object
            .is_some_and(|o| o.definition.index == 20021)
        {
            target_id
        } else {
            1
        };
        if !environment.is_controlled(controller)?
            || !environment.is_enemy(1, target_id)?
            || !environment.target.runtime.hit_enabled
            || environment.target.runtime.hp.dead
            || !AddHitObject(
                &mut histories.objects.get_mut(&1).unwrap().history,
                target_id,
            )
        {
            return Ok(None);
        }
        // 788B08、788B50 鬼影闪由施法者发起，+308 仍检查，但不再次抽取 STUCK。
        let check_stuck=slash.is_none() && !environment.object.is_some_and(|o|o.gravity_direct());
        environment.dispatch_hit(1, target_id, contact, true, check_stuck)?;
        true
    } else if let Some(area) = environment.object.filter(|o|
        environment.target.runtime.network_identity.is_some_and(|id|o.target_controls_contact(id))) {
        if !environment.is_enemy(1, target_id)? {
            return Ok(None);
        }
        let target = &environment.target.runtime;
        if !IsMyControlObject(target)
            || !target.hit_enabled
            || target.hp.dead
            || histories.objects[&1].history.objects.contains(&target_id)
        {
            return Ok(None);
        }
        let Some(id)=target.network_identity else{return Ok(None)};
        let Some(contact) = area.area_contact_for(id, target.position(), target.height, false) else {
            return Ok(None);
        };
        AddHitObject(&mut histories.objects.get_mut(&1).unwrap().history, target_id);
        let [check_target, check_stuck] = area.area_contact_flags(id);
        environment.dispatch_hit(1, target_id, contact, check_target, check_stuck)?;
        true
    } else if let Some(contact) = direct {
        let [check_target, check_stuck] = if environment.object.is_none() {
            attacker.direct_hit_flags()
        } else {
            [false; 2]
        };
        environment.dispatch_hit(1, target_id, contact, check_target, check_stuck)?;
        true
    } else {
        attempt_hit(
            AttackPermissions::from(environment.attack()),
            HitAttempt {
                attacker: 1,
                target: target_id,
                execute: true,
                copy_contact: true,
                collision_mode: 0,
                now_ms: now,
            },
            &mut histories,
            &mut environment,
        )?
        .hit
    };
    let packet = environment.packet;
    drop(random);
    let history = histories
        .objects
        .remove(&1)
        .expect("registered attacker")
        .history;
    if let Some(o)=object.as_deref_mut(){o.with_collision_history_mut(|h|*h=history);}
    else{attacker.runtime.resources.motions.hit_history=history;}

    if native.is_some() && packet.is_none() && let Some(o)=object {o.finish_native_contact_attempt()?;}

    Ok(if hit { packet } else { None })
}
/// AEF913直接传递接触点并开启受击检查及 STUCK，跳过动画相交和历史写入。
pub(crate) fn checked_object_hit(
    source: Option<&PlayerCharacter>,
    target: &mut PlayerCharacter,
    object: &PassiveObject,
    contact: CollisionBox,
    last_hit: Option<i32>,
    last_stuck: &mut i32,
) -> Result<Option<HitPacket>> {
    dispatch_object_hit(source, target, object, contact, last_hit, last_stuck, [true, true])
}

/// 4FAF50 的直击保留原调用点的两个开关，按实际碰撞源取攻击资料、随机数和身份。
pub(crate) fn dispatch_object_hit(
    source: Option<&PlayerCharacter>,
    target: &mut PlayerCharacter,
    object: &PassiveObject,
    contact: CollisionBox,
    last_hit: Option<i32>,
    last_stuck: &mut i32,
    [require_target_control, check_stuck]: [bool; 2],
) -> Result<Option<HitPacket>> {
    let actor = &source.unwrap_or(&*target).runtime;
    let shared = actor.damage.random.clone();
    let mut clock = actor.damage.clock;
    let mut random = shared.borrow_mut();
    let mut env = Environment {
        object: Some(object),
        friendly: None,
        source: source.map(|s| &s.runtime),
        now: actor.resources.now_ms,
        target,
        contact: None,
        packet: None,
        history_count: object.history.objects.len() as i32,
        last_hit,
        last_stuck,
        random: &mut random,
        clock: &mut clock,
        teams: [0, 1],
    };
    dispatch_hit(
        HitDispatchRequest {
            attacker: Some(1),
            target: Some(2),
            contact,
            require_target_control,
            check_stuck,
        },
        &mut env,
    )?;
    Ok(env.packet)
}
struct Environment<'a> {
    teams: [i32; 2],
    /// 739698 在计算 STUCK 和防御前选定本次友军攻击，不影响对象的独立攻击表。
    friendly: Option<&'a dnf_game::attack::AttackInfo>,
    object: Option<&'a PassiveObject>,
    source: Option<&'a CharacterRuntime>,
    target: &'a mut PlayerCharacter,
    contact: Option<CollisionBox>,
    packet: Option<HitPacket>,
    history_count: i32,
    now: i32,
    last_hit: Option<i32>,
    last_stuck: &'a mut i32,
    random: &'a mut SeededRandom,
    clock: &'a mut fn() -> u32,
}
impl Environment<'_> {
    /// 即时物件没有第二个角色时从目标取得归属。
    fn source(&self) -> &CharacterRuntime {
        self.source.unwrap_or(&self.target.runtime)
    }
    /// 公共资格和 STUCK 都读取当前碰撞源的 ATK。
    fn attack(&self) -> &dnf_game::attack::AttackInfo {
        self.object
            .and_then(|o| o.attack.as_ref())
            .or(self.friendly)
            .unwrap_or(&self.source().resources.motions.attack)
    }
}
impl HitEnvironment for Environment<'_> {
    /// 控制权取自角色自身。
    fn is_controlled(&mut self, object: u32) -> Result<bool> {
        Ok(if object == 1 {
            IsMyControlObject(self.source())
        } else {
            IsMyControlObject(&self.target.runtime)
        })
    }
    /// 两个主体都没有附加攻击对象，碰撞与攻击归属为本体。
    fn attack_owner(&mut self, object: u32) -> Result<u32> {
        Ok(object)
    }
    /// 本地普通角色未装入友方过滤覆盖效果。
    fn bypass_friend_filter(&self, _target: u32) -> Result<bool> {
        Ok(false)
    }
    /// 队伍关系与混乱交给同一敌我消费者。
    fn is_enemy(&mut self, _attacker: u32, _target: u32) -> Result<bool> {
        Ok(EnemyRelationContext {
            target_present: true,
            attribute_source_present: true,
            attribute_source_is_target: false,
            attribute_source_confused: IsValidActiveStatus(self.source(), ActiveStatus::Confuse),
            target_flags: self.target.runtime.queue.object_flags,
            mode: if self.source().regeneration_scene.pvp_elapsed_ms.is_some(){4}else{0},
            attacker_character_present: true,
            target_character_present: true,
            mode6_relation_flag: false,
            attacker_team: self.object.and_then(|o| o.candidate().team).unwrap_or(self.teams[0]),
            target_team: self.teams[1],
        }
        .is_enemy(|enemy| {
            if let Some(source)=self.source
                && let [Ok(team), Ok(target)] = self.teams.map(u16::try_from) {
                *enemy=source.damage.enemy_relation(team,target,*enemy);
            }
        }))
    }
    /// 每次资格查询读取当前主体帧，不合并所有帧，也不把距离阈值作为命中框。
    fn intersect_hit(&mut self, _attacker: u32, _target: u32) -> Result<Option<CollisionBox>> {
        if !self.target.runtime.hit_enabled || !self.target.runtime.damage_box_active() {
            return Ok(None);
        }
        let source = if let Some(o) = self.object {
            o.attack_boxes()
        } else {
            self.source().resources.motions.current_attack_boxes()
        };
        let target = self.target.runtime.resources.motions.current_frame();
        self.contact = match target {
            Some(target) => intersect_animation_boxes(
                &source,
                self.object
                    .map_or_else(|| self.source().position(), PassiveObject::position),
                self.object.map_or(
                    GetDirection(&self.source().resources) == MovementDirection::Right,
                    |o| o.motion.right,
                ),
                &target.damage_boxes,
                self.target.runtime.position(),
                GetDirection(&self.target.runtime.resources) == MovementDirection::Right,
            ),
            _ => None,
        };
        Ok(self.contact)
    }
    /// 几何和历史检查之后才查询目标的真实防御及上挑霸体。
    fn defense_response(&mut self, _target: u32, attacker: u32, _percent: i32) -> Result<i32> {
        Ok(self.target.defense_response(attacker)?.kind)
    }
    /// 资格入口已记录本次命中，再进入实际公共 STUCK 和通知消费者。
    fn dispatch_hit(
        &mut self,
        attacker: u32,
        target: u32,
        contact: CollisionBox,
        require_target_control: bool,
        check_stuck: bool,
    ) -> Result<()> {
        self.history_count += 1;
        dispatch_hit(
            HitDispatchRequest {
                attacker: Some(attacker),
                target: Some(target),
                contact,
                require_target_control,
                check_stuck,
            },
            self,
        )?;
        Ok(())
    }
}
impl HitDispatchEnvironment for Environment<'_> {
    /// 普通角色主体就是直接碰撞归属。
    fn collision_owner(&mut self, object: u32) -> Result<u32> {
        Ok(object)
    }
    /// 4FAF94 → 4F91C0 的受击门含主体、受击框、当前帧类别和保护。
    fn can_receive_hit(&mut self, _target: u32, attacker: u32) -> Result<bool> {
        let attack = self.object.and_then(|o|o.attack.as_ref()).or(self.friendly)
            .or_else(||self.source.map(|r|&r.resources.motions.attack));
        can_receive_contact(self.target, attacker, attack)
    }
    /// 原角色类型位包含 0x11，执行实际 STUCK 计算。
    fn target_checks_stuck(&mut self, _target: u32) -> Result<bool> {
        Ok(true)
    }
    /// 463902 已在攻击安装时逐来源追加；被动对象使用自己的 ATK，不再借来源角色二次叠加。
    fn stuck_attack_values(&mut self, _attacker: u32) -> Result<StuckAttackValues> {
        Ok(self.attack().into())
    }
    /// 本次命中资格已经向同一本体历史记入目标。
    fn hit_history_count(&mut self, _attacker: u32) -> Result<i32> {
        Ok(self.history_count)
    }
    /// 未发生命中时不触发最近五十毫秒的另一攻击者修正。
    fn since_target_hit_ms(&mut self, _target: u32) -> Result<i32> {
        // 43E50C 对未命中目标返回 3B9ACA00，不能用 -1 进入小于 50 的分支。
        Ok(self.last_hit.map_or(0x3b9aca00, |last| self.now.wrapping_sub(last)))
    }
    /// 4FAF50 区分上次碰撞的物件身份，同一角色的不同攻击物件不能合并。
    fn same_previous_attacker(&mut self, _target: u32, _attacker: u32) -> Result<bool> {
        Ok(self.target.runtime.damage.last_collision.is_none_or(|id| {
            Some(id) == self.object.map(PassiveObject::local_identity).or(self.source().network_identity)
        }))
    }
    /// 原共同背击判定，包括伤害存在门。
    fn is_back_attack(&mut self, _target: u32, _attacker: u32) -> Result<bool> {
        Ok(self.object.map_or_else(
            || self.source().hit_direction_to(&self.target.runtime),
            |o| o.direction(GetXPos(&self.target.runtime)),
        ) != GetDirection(&self.target.runtime.resources)
            && (self.attack().weapon_damage_apply
                || self.attack().damage > 0.
                || self.attack().absolute_damage > 0))
    }
    /// 4FB0EE 单独读 +338，不能重复应用已经进 ATK 的装备值。
    fn attacker_stuck_modifier(&mut self, _attacker: u32) -> Result<f32> {
        // 场地机关和精灵没有角色攻击源，不能把受击者的装备当成机关的命中修正。
        if self.source.is_none() && self.object.is_some_and(|o| o.device_attack() || o.fairy().is_some()) {
            return Ok(0.);
        }
        Ok(self.source().attributes.stuck_on_attack)
    }
    /// 受击动作累计只在决斗场生效，和抗性点数一起交给公共 STUCK 分派。
    fn target_stuck_modifier(&mut self, target: u32, attacker: u32) -> Result<f64> {
        let back = self.is_back_attack(target, attacker)?;
        self.target.runtime.stuck_defense(back)
    }
    /// 4FB124 按实际战斗场景选择恢复插值。
    fn scale_stuck_modifiers(&mut self) -> bool {
        self.target.runtime.regeneration_scene.pvp_elapsed_ms.is_some()
    }
    /// 保留实际发生 STUCK 的本体时钟。
    fn since_target_stuck_ms(&mut self, _target: u32) -> Result<i32> {
        Ok(if *self.last_stuck == -1 {
            -1
        } else {
            self.now.wrapping_sub(*self.last_stuck)
        })
    }
    /// 与受击随机相同的原系统时钟随机入口；自动回放可以注入固定来源。
    fn random_value(&mut self) -> u32 {
        next_time_random(None, self.random, self.clock)
    }
    /// STUCK 消费更新本地目标记录。
    fn record_target_stuck(&mut self, _target: u32) -> Result<()> {
        *self.last_stuck = self.now;
        Ok(())
    }
    /// 当前没有注册攻击前置附加效果。
    fn before_attacker_hit(
        &mut self,
        _attacker: u32,
        _target: u32,
        _contact: &mut CollisionBox,
        _stuck: bool,
    ) -> Result<()> {
        Ok(())
    }
    /// 当前没有注册受击前置附加效果。
    fn before_target_hit(
        &mut self,
        _target: u32,
        _attacker: u32,
        _contact: &mut CollisionBox,
        _stuck: bool,
    ) -> Result<()> {
        Ok(())
    }
    /// 编码前复用公共接触框量化，不改变原 f32/i16/u16 宽度。
    fn send_hit(
        &mut self,
        _attacker: u32,
        _target: u32,
        contact: CollisionBox,
        stuck: bool,
        random_seed: u16,
    ) -> Result<()> {
        let (contact_x_bits, contact_remaining) = quantize_hit_contact(contact);
        self.packet = Some(HitPacket {
            attacker: self
                .object
                .map(PassiveObject::local_identity)
                .or(self.source().network_identity)
                .context("missing collision identity")?,
            target: self
                .target
                .runtime
                .network_identity
                .context("missing target identity")?,
            contact_x_bits,
            contact_remaining,
            stuck,
            random_seed,
        });
        Ok(())
    }
}

use crate::hit_layers::HitLayers;

#[derive(Default)]
pub(crate) struct Impacts {
    pub numbers: crate::damage_number::Numbers,
    pub impacts: HitLayers,
    pub pending: Vec<dnf_game::combat::hit_effect::HitEffect>,
    pub last_status_object: Option<dnf_protocol::peer::StatusObjectPacket>,
}
/// 本机根据网络号创建并发送命中，受控端只消费已收到的命中。
pub(crate) enum StatusHit {
    Mark(dnf_game::jobs::mage::MarkContact, Option<HitPacket>),
    Local(dnf_protocol::peer::StatusObjectPacket, u16),
    Received(dnf_protocol::peer::StatusObjectPacket, HitPacket),
    Native(dnf_protocol::peer::StatusObjectPacket, dnf_game::combat::damage::AttackerDamageProperties, Option<HitPacket>, bool),
}

impl Impacts {
    /// 6BEAA7 生成一次对指定目标的命中。生成端和远端使用同一 OBJ、接触框和六次回调。
    pub fn status_hit(
        &mut self,
        pvf: &dnf_pvf::Archive,
        rules: &dnf_game::combat::damage::DamageRules,
        mut source: Option<&mut PlayerCharacter>,
        target: &mut PlayerCharacter,
        event: StatusHit,
        outgoing: &mut Vec<dnf_protocol::nudp::PeerMessage>,
    ) -> Result<Option<(dnf_game::dungeon::score::ScoringHit, bool)>> {
        use dnf_game::{
            character::active_status::StatusAttack,
            combat::character_hit::{HitCharacter, receive_status_hit},
        };
        use dnf_protocol::{nudp::PeerMessage, peer::HIT};
        let now = target.runtime.resources.now_ms;
        let mut mark = None;
        let (mut packet, network, received, native, right) = match event {
            StatusHit::Mark(m, hit) => {
                if hit.as_ref().is_some_and(|p| !m.matches(p)) { return Ok(None); }
                let packet = m.status();
                mark = Some(m);
                (packet, None, hit, None, true)
            }
            StatusHit::Local(packet, network) => (packet, Some(network), None, None, true),
            StatusHit::Received(packet, hit) => (packet, None, Some(hit), None, true),
            StatusHit::Native(packet, stats, hit, right) => (packet, None, hit, Some(stats), right),
        };
        // 4FA3A0 的 15 由发送席取号。攻击方创建的追加段若用对手的计数器，会与仍在场的母弹重号。
        let world = match source.as_deref_mut() {
            Some(actor) if network.is_some() && IsMyControlObject(&actor.runtime)
                && actor.runtime.network_identity == packet.owner => &mut actor.objects,
            _ => &mut target.objects,
        };
        let mut object = StatusAttack::create(pvf, world, &mut packet, network, now)?;
        object.motion.right = right;
        if let Some(m) = &mark {
            m.bind_character(&mut object)?;
        }
        if let Some(stats)=native && packet.owner.is_some() { object.inherit_monster(&stats); }
        let hit = if let Some(p) = received {
            p
        } else {
            let shared = target.runtime.damage.random.clone();
            let mut clock = target.runtime.damage.clock;
            let mut last_stuck = -1;
            let mut random = shared.borrow_mut();
            let mut env = Environment {
                object: Some(&object),
                friendly: None,
                source: source.as_deref().map(|s| &s.runtime),
                target,
                contact: None,
                packet: None,
                history_count: 1,
                now,
                last_hit: None,
                last_stuck: &mut last_stuck,
                random: &mut random,
                clock: &mut clock,
                teams: [0, 1],
            };
            let [x, y, z, w, d, h] = packet.contact.map(f32::from);
            env.dispatch_hit(
                1,
                2,
                CollisionBox {
                    origin: [x, y, z],
                    size: [w, d, h],
                },
                true,
                true,
            )?;
            let Some(p) = env.packet else { return Ok(None) };
            outgoing.push(mark.as_ref().map_or_else(|| packet.directed_message(right.into()), |m| m.message()));
            outgoing.push(PeerMessage {
                kind: 2,
                opcode: HIT,
                body: p.encode_body(),
            });
            p
        };
        let result = receive_status_hit(
            &hit,
            source.map(|s| s as &mut dyn HitCharacter),
            target,
            rules,
            &mut object,
        )?;
        let scoring = result.received.then(|| (result.scoring_hit(), hit.stuck));
        self.pending.extend(result.effect);
        if let Some(report) = result.report {
            outgoing.push(report.message());
        }
        if result.received && !hit.stuck {
            self.numbers.remember(&packet);
        }
        self.last_status_object = Some(packet);
        object.destroy()?;
        Ok(scoring)
    }
    /// 真实命中特效按场景时钟推进，物件销毁不影响已经发出的 ANI。
    pub fn advance(&mut self, assets: &mut crate::assets::Assets, now: i32) -> Result<()> {
        self.numbers.advance(assets, now)?;
        self.impacts.advance(self.pending.drain(..), assets, now)
    }
    /// 测试与组队共用相同投影和动画绘制。
    pub fn draw(
        &self,
        scene: &mut crate::scene::Scene,
        assets: &mut crate::assets::Assets,
        world: &crate::town::MapScene,
    ) -> Result<()> {
        self.impacts.draw(scene, world);
        self.numbers.draw(scene, assets, world)
    }
}
