//! 共用碰撞资格、历史、敌我关系、接触框量化与命中通知。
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
/// 按目标保留命中和 STUCK 时刻，时钟由当前会话提供。
pub(crate) struct HitTiming<'a> {
    pub last_hit: Option<i32>,
    pub last_stuck: &'a mut i32,
    pub clock: &'a mut fn() -> u32,
}

/// 同一碰撞源针对房间内不同目标分别记忆命中，对等身份只在封送时使用。
pub(crate) fn attempt_player_hit(
    attacker: &mut PlayerCharacter,
    target: &mut PlayerCharacter,
    object: Option<&mut PassiveObject>,
    direct: Option<CollisionBox>,
    same_team: bool,
    HitTiming {
        last_hit,
        last_stuck,
        clock,
    }: HitTiming<'_>,
) -> Result<Option<HitPacket>> {
    let source = &mut attacker.runtime;
    if object.is_none() && !source.attack_enabled {
        return Ok(None);
    }

    let now = source.resources.now_ms;
    let target_id = if same_team {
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
        .map_or(&source.resources.motions.hit_history, |o| &o.history)
        .clone();
    let history_count = histories.objects[&1].history.objects.len() as i32;
    let shared = source.damage.random.clone();
    let mut random = shared.borrow_mut();
    let mut environment = Environment {
        object: object.as_deref(),
        source: Some(source),
        target,
        same_team,
        contact: None,
        packet: None,
        history_count,
        now,
        last_hit,
        last_stuck,
        random: &mut random,
        clock,
    };
    let hit = if let Some(contact) = direct {
        environment.dispatch_hit(1, target_id, contact, false, false)?;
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
    *object.map_or(&mut source.resources.motions.hit_history, |o| {
        &mut o.history
    }) = histories
        .objects
        .remove(&1)
        .expect("registered attacker")
        .history;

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
    let actor = &source.unwrap_or(&*target).runtime;
    let shared = actor.damage.random.clone();
    let mut clock = actor.damage.clock;
    let mut random = shared.borrow_mut();
    let mut env = Environment {
        object: Some(object),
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
        same_team: false,
    };
    dispatch_hit(
        HitDispatchRequest {
            attacker: Some(1),
            target: Some(2),
            contact,
            require_target_control: true,
            check_stuck: true,
        },
        &mut env,
    )?;
    Ok(env.packet)
}
struct Environment<'a> {
    same_team: bool,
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
            .unwrap_or(&self.source().resources.motions.attack)
    }
}
impl HitEnvironment for Environment<'_> {
    /// 控制权取自角色自身。
    fn is_controlled(&mut self, object: u32) -> Result<bool> {
        Ok(if object == 1 {
            self.source().controlling
        } else {
            self.target.runtime.controlling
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
            attribute_source_confused: self.source().has_active_status(ActiveStatus::Confuse),
            target_flags: self.target.runtime.queue.object_flags,
            mode: 0,
            attacker_character_present: true,
            target_character_present: true,
            mode6_relation_flag: false,
            attacker_team: 0,
            target_team: i32::from(!self.same_team),
        }
        .is_enemy(|_| {}))
    }
    /// 每次资格查询读取当前主体帧，不合并所有帧，也不把距离阈值作为命中框。
    fn intersect_hit(&mut self, _attacker: u32, _target: u32) -> Result<Option<CollisionBox>> {
        if !self.target.runtime.hit_enabled || !self.target.runtime.damage_box_enabled {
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
                    self.source().resources.facing == MovementDirection::Right,
                    |o| o.motion.right,
                ),
                &target.damage_boxes,
                self.target.runtime.position(),
                self.target.runtime.resources.facing == MovementDirection::Right,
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
    /// 原死亡动作关闭的受击门来自同一个活动对象。
    fn can_receive_hit(&mut self, _target: u32, _attacker: u32) -> Result<bool> {
        Ok(self.target.runtime.hit_enabled)
    }
    /// 原角色类型位包含 0x11，执行实际 STUCK 计算。
    fn target_checks_stuck(&mut self, _target: u32) -> Result<bool> {
        Ok(true)
    }
    /// 463902 已在攻击安装时逐来源追加；被动对象使用自己的 ATK，不再借来源角色二次叠加。
    fn stuck_attack_values(&mut self, _attacker: u32) -> Result<StuckAttackValues> {
        let a = self.attack();
        Ok(StuckAttackValues {
            rate: a.stuck,
            increase_by_hits: a.stuck_prob_increase,
        })
    }
    /// 本次命中资格已经向同一本体历史记入目标。
    fn hit_history_count(&mut self, _attacker: u32) -> Result<i32> {
        Ok(self.history_count)
    }
    /// 未发生命中时不触发最近五十毫秒的另一攻击者修正。
    fn since_target_hit_ms(&mut self, _target: u32) -> Result<i32> {
        Ok(self.last_hit.map_or(-1, |last| self.now.wrapping_sub(last)))
    }
    /// 本场景只有一个攻击者。
    fn same_previous_attacker(&mut self, _target: u32, _attacker: u32) -> Result<bool> {
        Ok(self.last_hit.is_some())
    }
    /// 原共同背击判定，包括伤害存在门。
    fn is_back_attack(&mut self, _target: u32, _attacker: u32) -> Result<bool> {
        Ok(self.object.map_or_else(
            || self.source().hit_direction_to(&self.target.runtime),
            |o| o.direction(self.target.runtime.position()[0]),
        ) != self.target.runtime.resources.facing
            && (self.attack().weapon_damage_apply
                || self.attack().damage > 0.
                || self.attack().absolute_damage > 0))
    }
    /// 4FB0EE 单独读 +338，不能重复应用已经进 ATK 的装备值。
    fn attacker_stuck_modifier(&mut self, _attacker: u32) -> Result<f32> {
        Ok(self.source().attributes.stuck_on_attack)
    }
    /// 初始角色的 STUCK 点数仍查询当前属性，普通模式无受击保护及背击追加。
    fn target_stuck_modifier(&mut self, _target: u32, _attacker: u32) -> Result<f64> {
        Ok(f64::from(
            (f64::from(
                self.target
                    .runtime
                    .attributes
                    .integer("[stuck resistance]")?,
            ) * f64::from(0.1_f32)) as f32,
        ))
    }
    /// 本地普通场景未开启 PvP STUCK 恢复缩放。
    fn scale_stuck_modifiers(&mut self) -> bool {
        false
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

/// 已解码的命中特效沿用碰撞时坐标，生命周期不依赖受击者切帧或子弹回收。
pub struct Impact {
    pub position: [i32; 3],
    pub mirrored: bool,
    pub path: String,
    pub animation: dnf_game::animation::CNRDAnimation,
}

#[derive(Default)]
pub(crate) struct Impacts {
    pub impacts: Vec<Impact>,
    pub pending: Vec<dnf_game::combat::hit_effect::HitEffect>,
    pub last_status_object: Option<dnf_protocol::peer::StatusObjectPacket>,
}
/// 本机根据网络号创建并发送命中，受控端只消费已收到的命中。
pub(crate) enum StatusHit {
    Local(dnf_protocol::peer::StatusObjectPacket, u16),
    Received(dnf_protocol::peer::StatusObjectPacket, HitPacket),
}

impl Impacts {
    /// 6BEAA7 生成一次对指定目标的命中。生成端和远端使用同一 OBJ、接触框和六次回调。
    pub fn status_hit(
        &mut self,
        pvf: &dnf_pvf::Archive,
        rules: &dnf_game::combat::damage::DamageRules,
        source: Option<&mut PlayerCharacter>,
        target: &mut PlayerCharacter,
        event: StatusHit,
        outgoing: &mut Vec<dnf_protocol::nudp::PeerMessage>,
    ) -> Result<()> {
        use dnf_game::{
            character::active_status::StatusAttack,
            combat::character_hit::{HitCharacter, receive_status_hit},
        };
        use dnf_protocol::{nudp::PeerMessage, peer::HIT};
        let now = target.runtime.resources.now_ms;
        let (mut packet, network, received) = match event {
            StatusHit::Local(packet, network) => (packet, Some(network), None),
            StatusHit::Received(packet, hit) => (packet, None, Some(hit)),
        };
        let mut object = StatusAttack::create(pvf, &mut target.objects, &mut packet, network, now)?;
        let hit = if let Some(p) = received {
            p
        } else {
            let shared = target.runtime.damage.random.clone();
            let mut clock = target.runtime.damage.clock;
            let mut last_stuck = -1;
            let mut random = shared.borrow_mut();
            let mut env = Environment {
                object: Some(&object),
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
                same_team: false,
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
            let Some(p) = env.packet else { return Ok(()) };
            outgoing.push(packet.message());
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
        self.pending.extend(result.effect);
        if let Some(report) = result.report {
            outgoing.push(report.message());
        }
        self.last_status_object = Some(packet);
        object.destroy()?;
        Ok(())
    }
    /// 真实命中特效按场景时钟推进，物件销毁不影响已经发出的 ANI。
    pub fn advance(&mut self, assets: &mut crate::assets::Assets, now: i32) -> Result<()> {
        for effect in self.pending.drain(..) {
            for path in effect.paths {
                let animation =
                    dnf_game::animation::CNRDAnimation::new(assets.game_animation(&path)?, now)?;
                self.impacts.push(Impact {
                    path,
                    position: effect.position,
                    mirrored: effect.mirrored,
                    animation,
                });
            }
        }
        for effect in &mut self.impacts {
            effect.animation.advance(now)?;
        }
        self.impacts.retain(|e| !e.animation.finished);

        Ok(())
    }
    /// 测试与组队共用相同投影和动画绘制。
    pub fn draw(
        &self,
        scene: &mut crate::scene::Scene,
        assets: &mut crate::assets::Assets,
        world: &crate::town::MapScene,
    ) -> Result<()> {
        use dnf_pvf::{
            town::Layer,
            ui::{Control, Parameters},
        };
        for (i, impact) in self.impacts.iter().enumerate() {
            let screen = world.screen_position(impact.position, Layer::Normal);
            let id = scene.add_control(
                Control::new(
                    format!("action-test-hit-{i}"),
                    screen,
                    Parameters::Animation {
                        path: impact.path.clone(),
                    },
                )?,
                assets,
            )?;
            scene.sync_game_animation(id, &impact.animation, impact.mirrored, 1.)?;
        }

        Ok(())
    }
}
