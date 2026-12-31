//! 独立本地双角色验证；几何、去重、资格与 STUCK 仍调用真实公共消费者。
use anyhow::{Context, Result, ensure};
use dnf_game::character::active_status::{ActiveStatus, ActiveStatusSource};
use dnf_game::{
    character::runtime::CharacterRuntime,
    collision::CollisionBox,
    combat::{
        character_hit::receive_attack_hit,
        damage::{DamageCalculationResult, DamageRules},
        hit_receive::HitCallback,
    },
    jobs::player::PlayerCharacter,
    passive_object::PassiveObject,
    random::SeededRandom,
};
use dnf_protocol::peer::HitPacket;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::{cell::RefCell, rc::Rc};

pub struct HitTest {
    pub impacts: crate::actor_hit::Impacts,
    pub(crate) status_hud: crate::game_ui::ActiveStatusHud,
    select_self: bool,
    selected_status: i32,
    test_level: i32,
    pub target: PlayerCharacter,
    pub(crate) appearance: crate::action_test::TestAppearance,
    pub notifications: Vec<HitPacket>,
    pub last_hit_ms: Option<i32>,
    last_object_hit: Option<Value>,
    pub last_damage: Option<DamageCalculationResult>,
    pub callbacks: Vec<HitCallback>,
    pub(crate) rules: DamageRules,
    pub(crate) ui: crate::game_ui::GameUi,
    last_stuck_ms: i32,
    random: Rc<RefCell<SeededRandom>>,
    pub clock: fn() -> u32,
}
impl HitTest {
    /// 身份与敌我队伍只属于隔离测试场景，资源和动作使用两个真实角色实例。
    pub(crate) fn new(
        target: PlayerCharacter,
        appearance: crate::action_test::TestAppearance,
        rules: DamageRules,
        ui: crate::game_ui::GameUi,
    ) -> Self {
        let random = target.runtime.damage.random.clone();
        Self {
            target,
            appearance,
            notifications: Vec::new(),
            impacts: Default::default(),
            status_hud: Default::default(),
            select_self: false,
            selected_status: ActiveStatus::Slow as i32,
            // 测试等级沿用 7F6BF8 的五级调用样本。
            test_level: 5,

            last_hit_ms: None,
            last_object_hit: None,
            last_damage: None,
            callbacks: Vec::new(),
            rules,
            ui,
            last_stuck_ms: -1,
            random,
            clock: dnf_game::character::damage::system_milliseconds,
        }
    }
    /// B930B4 的无编辑框组合框，原词条 149D..14AE 与状态编号一一对应。
    pub(crate) fn draw_status_buttons(
        &self,
        scene: &mut crate::scene::Scene,
        assets: &mut crate::assets::Assets,
        actor: &CharacterRuntime,
    ) -> Result<()> {
        use crate::scene::Item;
        use dnf_pvf::ui::{
            Control, Parameters,
            parameters::{ComboBox, ListBox},
        };
        let mut items = Vec::new();
        for kind in ActiveStatus::ALL {
            let text = assets
                .strings
                .get(&(0x149d + kind as i32))
                .context("status label missing")?
                .clone();
            items.push(Item {
                text,
                value: kind as i64,
                enabled: true,
            });
        }
        let all = ActiveStatus::ALL.len() as i32;
        items.push(Item {
            text: assets
                .strings
                .get(&5506)
                .context("all label missing")?
                .clone(),
            value: all.into(),
            enabled: true,
        });
        let levels = self.levels();
        let level_items = levels
            .into_iter()
            .map(|value| Item {
                text: value.to_string(),
                value: value.into(),
                enabled: true,
            })
            .collect();
        let current = levels
            .iter()
            .position(|&l| l == self.test_level)
            .context("missing level")? as i32;
        let mut recipients = Vec::new();
        // 原词条 6105、6104 分别为敌人和自身。
        for (index, id) in [6105, 6104].into_iter().enumerate() {
            recipients.push(Item {
                text: assets
                    .strings
                    .get(&id)
                    .context("recipient label missing")?
                    .clone(),
                value: index as i64,
                enabled: true,
            });
        }
        for (name, x, width, selection, items) in [
            ("status-select", 8, 90, self.selected_status, items),
            ("status-level", 100, 60, current, level_items),
            (
                "status-recipient",
                284,
                74,
                i32::from(self.select_self),
                recipients,
            ),
        ] {
            let list = ListBox {
                width,
                rows: items.len() as i32,
                alignment: 0,
                scroll_bar: false,
                selection,
            };
            let id = scene.add_control(
                Control::new(
                    name,
                    [x, 8],
                    Parameters::BasicComboBox(ComboBox {
                        list,
                        editable: false,
                        max_units: 30,
                    }),
                )?,
                assets,
            )?;
            scene.set_items(id, items)?;
        }
        let apply = scene.add_control(
            Control::new(
                "status-apply",
                [162, 8],
                Parameters::BasicButton { string_id: 19068 },
            )?,
            assets,
        )?;
        let clear = scene.add_control(
            Control::new(
                "status-clear",
                [223, 8],
                Parameters::BasicButton { string_id: 19075 },
            )?,
            assets,
        )?;
        let target = if self.select_self {
            actor
        } else {
            &self.target.runtime
        };
        let states = &target.resources.statuses;
        scene.set_disabled(apply, self.selected_status == all || target.hp.dead)?;
        let active = if self.selected_status == all {
            states.active().next().is_some()
        } else {
            states.has(ActiveStatus::from_id(self.selected_status)?)
        };
        scene.set_disabled(clear, !active)?;
        Ok(())
    }
    /// 提供表两端和已定位的五级调用，等级切换不会重启正在计时的实例。
    fn levels(&self) -> [i32; 3] {
        [1, 5, self.target.runtime.resources.statuses.table.max_level]
    }
    /// 组合框选择只更新面板，按确定时才向目标发请求。
    pub(crate) fn select_status(&mut self, name: &str, index: i32) {
        if name == "status-recipient" && matches!(index, 0 | 1) {
            self.select_self = index == 1;
        }
        if name == "status-select" && (0..=ActiveStatus::ALL.len() as i32).contains(&index) {
            self.selected_status = index;
        }
        if name == "status-level"
            && let Some(&level) = self.levels().get(index as usize)
        {
            self.test_level = level;
        }
    }
    /// 全部只用于解除，单项的参数和持续时间均走公共调用。
    pub(crate) fn click_status(&mut self, name: &str, actor: &mut CharacterRuntime) -> Result<()> {
        if !matches!(name, "status-apply" | "status-clear") {
            return Ok(());
        }
        let source = ActiveStatusSource::character(actor)?;
        let target = if self.select_self {
            actor
        } else {
            &mut self.target.runtime
        };
        if self.selected_status == ActiveStatus::ALL.len() as i32 {
            if name == "status-clear" {
                target.clear_active_statuses(true)?;
            }
            return Ok(());
        }
        let kind = ActiveStatus::from_id(self.selected_status)?;
        if name == "status-clear" {
            target.remove_active_status(kind, true)?;
        } else {
            let mut slot = kind.parameters(
                &target.resources.statuses.table,
                self.test_level,
                target.queue.object_flags,
            );
            // Element 无公共默认时长。仅在手动测试中以 icewave1.atk 的三秒作为观测窗口。
            if kind == ActiveStatus::Element {
                slot.duration = 3000;
            }
            target.request_active_status(&slot, source)?;
        }
        Ok(())
    }
    /// 从两个主体的当前 ANI 帧取框，公共资格通过后再编码和解码真正的 25 字节通知正文。
    pub fn check_attack(
        &mut self,
        attacker: &mut PlayerCharacter,
        map: &dnf_game::world::CNRDMap,
    ) -> Result<()> {
        let direct = attacker.sync_target(&mut self.target, 2, map)?;
        self.check_source(attacker, None, direct)?;
        if attacker.runtime.pending_request().is_some() {
            attacker.apply_local_notifications()?;
            attacker.sync_target(&mut self.target, 2, map)?;
        }
        // 67846B、6769F1 同一帧消费指定接触和派生的银弹。不能让直击等普通框或下一帧。
        let mut index = 0;
        let now = attacker.runtime.resources.now_ms;
        while index < attacker.objects.instances.len() {
            let i = index;
            index += 1;
            let o = &attacker.objects.instances[i];
            if o.dead || !o.attack_enabled || o.attack.is_none() {
                continue;
            }
            let single = o.is_single_contact();
            let silver = o.silver_bullet();
            let before = self.notifications.len();
            let mut instances = std::mem::take(&mut attacker.objects.instances);
            let result = self.check_source(attacker, Some(&mut instances[i]), None);
            attacker.objects.instances = instances;
            result?;
            if single {
                attacker.objects.instances[i].finish_native_contact_attempt()?;
            }
            if silver && let Some(packet) = self.notifications.get(before).filter(|p| !p.stuck) {
                attacker.objects.shoot_bullet_impact(i, packet.target, now, &mut Vec::new())?;
            }
        }
        Ok(())
    }
    /// 身份、命中历史、当前帧和攻击资料统一取自本次碰撞源。
    fn check_source(
        &mut self,
        attacker: &mut PlayerCharacter,
        mut object: Option<&mut PassiveObject>,
        direct: Option<CollisionBox>,
    ) -> Result<()> {
        let now = attacker.runtime.resources.now_ms;
        attacker.runtime.damage.random = self.random.clone();
        let Some(packet) = crate::actor_hit::attempt_player_hit(
            attacker,
            &mut self.target,
            object.as_deref_mut(),
            direct,
            [0, 1],
            crate::actor_hit::HitTiming {
                last_hit: self.last_hit_ms,
                last_stuck: &mut self.last_stuck_ms,
                clock: &mut self.clock,
            },
        )?
        else {
            return Ok(());
        };
        let packet = HitPacket::decode_body(&packet.encode_body())?;
        ensure!(packet.target == [0, 2], "local hit target mismatch");
        let result = receive_attack_hit(
            &packet,
            attacker,
            &mut self.target,
            &self.rules,
            object.as_deref_mut(),
        )?;
        self.last_object_hit = None;
        if result.received
            && let Some(o) = object
        {
            // 未贯穿时对象在下一帧即回收，记录实际通知时的碰撞源以供回放核对。
            self.last_object_hit = Some(
                json!({"id":o.id,"index":o.definition.index,"hits":o.history.objects,
                "velocity":o.motion.velocity,"power":o.piercing_power,"destroyed":o.dead}),
            );
        }
        self.impacts.pending.extend(result.effect);
        self.last_damage = result.damage;
        self.callbacks = result.callbacks;
        self.target.apply_local_notifications()?;
        if result.damage.is_some() {
            self.last_hit_ms = Some(now);
        }
        self.notifications.push(packet);
        Ok(())
    }
    /// 不给目标输入指令；更新和落地仍执行所属职业与公共角色的同一条链。
    pub fn update(&mut self, now: i32, map: &dnf_game::world::CNRDMap) -> Result<()> {
        self.target.update(now, &BTreeSet::new(), Some(map))?;
        self.target.apply_local_notifications()?;
        Ok(())
    }
    /// 同一测试场景只包含两个敌对主体，分别查询状态宿主和邻近对象。
    pub fn status_attacks(
        &mut self,
        actor: &mut PlayerCharacter,
        pvf: &dnf_pvf::Archive,
    ) -> Result<()> {
        for from_self in [false, true] {
            let (origin, other) = if from_self {
                (&mut *actor, &mut self.target)
            } else {
                (&mut self.target, &mut *actor)
            };
            for attack in std::mem::take(&mut origin.runtime.resources.statuses.attacks) {
                let mut local = vec![];
                if attack.affects(&origin.runtime, &origin.runtime, false)? {
                    let packet = attack.packet(&origin.runtime)?;
                    let source =
                        (packet.owner == other.runtime.network_identity).then_some(&mut *other);
                    self.impacts.status_hit(
                        pvf,
                        &self.rules,
                        source,
                        origin,
                        crate::actor_hit::StatusHit::Local(packet, 1),
                        &mut local,
                    )?;
                } else if attack.affects(&origin.runtime, &other.runtime, false)? {
                    let packet = attack.packet(&other.runtime)?;
                    self.impacts.status_hit(
                        pvf,
                        &self.rules,
                        Some(origin),
                        other,
                        crate::actor_hit::StatusHit::Local(packet, 1),
                        &mut local,
                    )?;
                }
            }
        }
        Ok(())
    }
    /// 碰撞回调完成后统一建立附加 ANI，独立时钟推进并回收已结束实例。
    pub fn advance_effects(&mut self, assets: &mut crate::assets::Assets, now: i32) -> Result<()> {
        self.impacts.advance(assets, now)?;
        self.target.advance_particles(&assets.pvf)?;
        Ok(())
    }
    /// 导出真实物理、动作与通知，不能用截图存在代替命中或落地验收。
    pub fn snapshot(&self) -> Value {
        let base = &self.target.runtime;
        json!({"job":self.appearance.character.job,"pause_until":base.hit_pause.map(|p|p.until_ms),"state":base.action.state.native_code(),"state_name":format!("{:?}",base.action.state),"damage_phase":base.action.damage_phase.native_code(),
            "position":base.physics.axes.map(|axis|axis.position),"velocity":base.physics.axes.map(|axis|axis.velocity),"facing":base.resources.facing,
            "frame":base.resources.motions.motion_snapshot().map(|motion|motion.frame),"motion":base.resources.motions.current_path(),
            "paused":base.hit_pause.is_some(),"state_started_ms":base.resources.state_started_ms,"recovery_duration_ms":base.damage.knockback_duration_ms,
            "status_object":self.impacts.last_status_object.as_ref().map(|p|p.index),
            "statuses":base.resources.statuses.active().map(|(k,s)|(k.name(),&s.instances)).collect::<BTreeMap<_,_>>(),
            "status_layers":base.resources.statuses.layers().map(|layer|layer.path.as_str()).collect::<Vec<_>>(),
            "stats":base.attributes.primary_stats().ok(),"fire":base.attributes.integer("[fire resistance]").ok(),
            "frozen":base.resources.statuses.frozen(),"hp":base.hp,"maximum_hp":base.attributes.integer("[hp max]").ok(),"callbacks":self.callbacks,
            "damage":self.last_damage.map(|value|json!({"damage":value.damage,"critical":value.critical})),"death_outputs":base.death_outputs,
            "impacts":self.impacts.impacts.inspect(),
            "particles":self.target.particles.particles.len(),"speed":base.resources.animation_percent,
            "hits":self.notifications,"last_hit_ms":self.last_hit_ms,"object_hit":self.last_object_hit})
    }
}
