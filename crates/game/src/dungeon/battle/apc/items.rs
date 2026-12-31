//! 4D5970 按原顺序建立物品实例。4D1200 的快捷键与 53BE6D 的冷却查询使用相同的格号。
use crate::global::animation::{GetAnimationFrameIndex, GetCurrentAnimation};
use crate::global::object::{GetState, IsMyControlObject, getJob};
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;
use crate::character::{
    equipment_effects::{AuraActor, EquipmentEffects, StatusProjection},
    item_cool_time::StackableCoolTimes,
};
use dnf_protocol::{inventory::QUICK_ITEM_SLOTS, peer::UseItemPacket};
use dnf_pvf::{
    equipment::{ChangeStatus, EquipmentEffect, RecoveryAmount, RecoveryItem, StackableCoolTime},
    monster::MonsterDocument,
};

#[derive(Clone)]
pub(super) struct Projectile {
    registered: bool,
    pub(super) values: [i32; 6],
    pub(super) particle: String,
    pub(super) style: i32,
}

use crate::jobs::common::throw_origin;

struct Stack {
    coin: Option<dnf_pvf::equipment::FortuneCoin>,
    summon: Option<dnf_pvf::equipment::ItemSummon>,
    projectile: Option<Projectile>,
    id: u32,
    count: u32,
    rule: StackableCoolTime,
    minimum: i32,
    unlimited: bool,
    usable: bool,
    recovery: Option<RecoveryItem>,
    restore: Vec<(bool, RecoveryAmount)>,
    changes: Vec<(EquipmentEffect, i32)>,
    enchantment: Option<dnf_pvf::equipment::WeaponPotion>,
    stats: Option<dnf_pvf::equipment::ItemStats>,
    clear: bool,
    sound: Option<String>,
}

/// 4D5970 和初装均从 EQU 取实际部位与初始耐久，换下的实例保留本身的字段。
pub(super) fn equipment_instance(catalog: &Catalog, id: u32) -> Result<EquippedItem> {
    let equ = catalog.get(id)?;
    Ok(EquippedItem {
        slot: equ.slot,
        id,
        additional: 0,
        attribute: 0,
        durability: equ.max_durability.unwrap_or_default().try_into()?,
        look: 0,
        enchant: 0,
        enhance_type: 0,
        enhance_value: 0,
        avatar_sockets: Vec::new(),
    })
}

#[derive(Default)]
pub(super) struct QuickItems {
    gear: BTreeMap<usize, EquippedItem>,
    pending_gear: Option<usize>,
    wear_times: crate::character::equipment::EquipmentCoolTimes,
    slots: Vec<Option<Stack>>,
    times: StackableCoolTimes,
    effects: EquipmentEffects,
    aura_changes: Vec<ChangeStatus>,
    projection: StatusProjection,
    last: Option<(u16, u32)>,
    pressed: u8,
    preparing: Option<usize>,
    summon: Option<dnf_pvf::equipment::ItemSummon>,
    /// 硬币奇偶由 18h 时钟给出。ANI 起点使用本端应用该次使用的场景时钟。
    coins: Vec<(dnf_pvf::equipment::FortuneCoin, u32, i32)>,
    circle: Option<(UseItemPacket, u16, [i32; 3])>,
    pub(super) released: Option<Projectile>,
    pub(super) mastery_target: Option<[u16;2]>,
}

impl QuickItems {
    /// 4D59A5 在背包第三格开始安装，非 STK 保留原位置，不把装备编号当作消耗品。
    pub(super) fn load(pvf: &Archive, catalog: &Catalog, rows: &[[i32; 2]]) -> Result<Self> {
        let mut items = Self::default();
        let mut objects = None;
        for &[index, count] in rows.iter().take(QUICK_ITEM_SLOTS.len()) {
            let id = u32::try_from(index)?;
            let Some(stk) = catalog.1.stackables.get(&id) else {
                if count > 0 && id != 0 {
                    items
                        .gear
                        .insert(items.slots.len(), equipment_instance(catalog, id)?);
                }
                items.slots.push(None);
                continue;
            };
            let doc = MonsterDocument::parse(&pvf.read(&stk.path)?)?;
            let kind = doc.field("[stackable type]")?.values[0].as_str();
            let mut restore = Vec::new();
            let recovery = stk.recovery.as_deref().copied();
            if recovery.is_none() {
                // APC 另有带属性变化等效果的复合物品，仍按各自的声明安装。
                for (hp, tag) in [(true, "[hp recovery]"), (false, "[mp recovery]")] {
                    if let Some(row) = doc.get(tag) {
                        restore.push((hp, RecoveryAmount::read(&row.values)?));
                    }
                }
            }
            let mut changes = Vec::new();
            let consumable = stk.consumable.as_deref();
            let stats = consumable.and_then(|c| c.stats.clone());
            // 595D30、595D79 → 4770B0 → 592350。两项独立的百分比附加属性。
            if id == 6502 {
                for kind in [11, 10] {
                    changes.push((EquipmentEffect::Stat(crate::global::status::CreateChangeStatus(
                        kind,
                        true,
                        10.,
                    )), 1_800_000));
                }
            }
            let sound = stk.use_wav.clone();
            let enchantment = consumable.and_then(|c| c.enchant);
            if stats.is_none() && let Some(row) = doc.get("[buff]") {
                changes.push((EquipmentEffect::Buff(row.values[0].clone()), row.integer(1)?));
            }
            let clear = doc
                .get("[active status recovery]")
                .is_some_and(|r| r.values.first().is_some_and(|v| v == "all"));
            let mut projectile = stk.projectile.as_ref().map(|v|Projectile{registered:false,style:v.style,values:v.values,particle:v.particle.clone()});
            if let Some(object) = &mut projectile {
                // 610BCD 的通用工厂查询。每组快捷格只读一次 LST，缺号不生成创建许可。
                if objects.is_none() {
                    objects = Some(dnf_pvf::appearance::numbered_paths(
                        &pvf.read("passiveobject/passiveobject.lst")?,
                    )?);
                }
                let index = u32::try_from(object.values[0])?;
                object.registered = objects.as_ref().is_some_and(|list| list.contains_key(&index));
            }
            let summon = stk.consumable.as_ref().and_then(|v|v.summon);
            items.slots.push(Some(Stack {
                coin: consumable.and_then(|c| c.coin),
                summon,
                projectile,
                id,
                count: count.try_into()?,
                rule: stk.cool_time,
                minimum: doc
                    .get("[minimum level]")
                    .map(|r| r.integer(0))
                    .transpose()?
                    .unwrap_or_default(),
                unlimited: kind == "[unlimited waste]",
                usable: matches!(kind, "[waste]" | "[unlimited waste]" | "[throw]" | "[set]"),
                recovery,
                restore,
                changes,
                clear,
                enchantment,
                stats,
                sound,
            }));
        }
        Ok(items)
    }
    /// 4D20B0 空槽及越界均返回假，组冷却和物品冷却由公共实现分别处理。
    pub(super) fn cooling(&self, n: i32, now: i32) -> bool {
        if let Ok(i) = usize::try_from(n.wrapping_sub(1))
            && let Some(piece) = self.gear.get(&i)
        {
            return self.wear_times.cooling(piece.slot.into(), now);
        }
        usize::try_from(n.wrapping_sub(1))
            .ok()
            .and_then(|i| self.slots.get(i))
            .and_then(Option::as_ref)
            .is_some_and(|s| s.count > 0 && self.times.cooling(s.id, s.rule, now))
    }
    /// 换主时原控制者的未出手动作和网络创建许可随键盘失效，库存和冷却继续保留。
    pub(super) fn change_master(&mut self, taking_over: bool) {
        // 接管时副本可能仍按住装备键，重新生成按下边沿会将旧件换回。
        if !taking_over {
            self.pending_gear = None;
            self.pressed = 0;
        }
        self.preparing = None;
        self.released = None;
        self.circle = None;
        self.summon = None;
    }

    /// 4D1200…4D1225 每帧只提交第一个新按下的数字键，按住不重复消费。
    pub(super) fn edge(&mut self, mask: u8) -> Option<usize> {
        let pressed = mask & !self.pressed;
        self.pressed = mask;
        (pressed != 0).then_some(pressed.trailing_zeros() as usize)
    }
    /// 4D1220 → 48A75B → 488CB8。控制席与跟随按键的观察席均在按下时判定，拒绝后不延至收招补穿。
    fn request_equipment(&mut self, n: usize, player: &PlayerCharacter, now: i32) {
        if let Some(piece) = self.gear.get(&n)
            && !player.runtime.hp.dead
            && !self.wear_times.cooling(piece.slot.into(), now)
            && player.can_change_equipment(piece.slot.into())
        {
            self.pending_gear = Some(n);
        }
    }
    /// 4DC7D0、58B520。投掷时先请求准备动作，4E8D23 在准备阶段登记冷却。
    pub(super) fn input(
        &mut self,
        mask: u8,
        p: &mut PlayerCharacter,
        now: i32,
    ) -> Result<Option<u32>> {
        use crate::character::state::{CastingPhase, CharacterState};
        // 副本只允许 advance_equipment 推进已验证的装备键，拒绝输入时也不能占用按下边沿。
        if !IsMyControlObject(&p.runtime) {
            return Ok(None);
        }
        let key = self.edge(mask);
        if let Some(cast) = p.runtime.casting.filter(|c| c.item_style != 0)
            && GetState(&p.runtime.action) == CharacterState::Casting
        {
            if cast.phase == CastingPhase::Preparing {
                return Ok(None);
            }
            let frame = GetCurrentAnimation(&p.runtime.resources.motions)
                .and_then(|(_, a)| GetAnimationFrameIndex(a));
            let (_, _, threshold) = throw_origin(getJob(&p.skill_environment));
            if cast.item_style == 1 && frame.is_none_or(|v| v < threshold) {
                return Ok(None);
            }
            if let Some(n) = self.preparing.take()
                && self.slots[n]
                    .as_ref()
                    .is_some_and(|s| s.id == cast.skill as u32)
            {
                return self.use_stack(n, p, now, true, now as u32);
            }
            return Ok(None);
        }
        self.preparing = None;
        let Some(n) = key else { return Ok(None) };
        if self.gear.contains_key(&n) {
            self.request_equipment(n, p, now);
            return Ok(None);
        }
        let Some(Some(s)) = self.slots.get(n) else {
            return Ok(None);
        };
        let Some(projectile) = s.projectile.as_ref().filter(|o| o.style != 0) else {
            return self.commit(n, p, now);
        };
        if !p.can_throw_item() || s.count == 0
            || s.minimum > i32::from(p.runtime.level)
            || self.cooling(n as i32 + 1, now)
            || p.runtime.hp.dead
        {
            return Ok(None);
        }
        let [_, _, prepare, release, _, percent] = projectile.values;
        let rate = p
            .runtime
            .attributes
            .action_speed("[attack speed]")?
            .wrapping_mul(percent)
            / 100;
        if rate > 0
            && AddSetStatePacketActiveObject(
                &mut p.runtime.queue,
                CharacterState::Casting,
                vec![
                    0,
                    projectile.style,
                    s.id as i32,
                    prepare,
                    release,
                    0,
                    0,
                    0,
                    rate,
                    rate,
                ],
                0,
                p.runtime.controlling,
            )
        {
            self.preparing = Some(n);
            self.times.start(s.id, s.rule, now, true, false);
        }
        Ok(None)
    }
    /// 普通消耗品和已由控制者确认的远端投掷消息使用相同的库存扣减入口。
    pub(super) fn commit(
        &mut self,
        n: usize,
        p: &mut PlayerCharacter,
        now: i32,
    ) -> Result<Option<u32>> {
        self.use_stack(n, p, now, false, now as u32)
    }
    /// 远端只接受在本地 STK 中声明并已使用的投掷物，成功创建后撤销该次许可。
    pub(super) fn take_projectile(&mut self) -> Option<Projectile> {
        self.released.take()
    }
    /// 核对 APC 表中确实含有投掷动作。
    #[cfg(test)]
    pub(super) fn throws(&self) -> bool {
        self.slots.iter().flatten().any(|s| s.projectile.as_ref().is_some_and(|o| o.style != 0))
    }
    /// 489233 → 487620 仅在成功使用后消耗一件，11h 类型不扣数量。远端按来源模板回放并保留库存镜像供换主。
    fn use_stack(
        &mut self,
        n: usize,
        p: &mut PlayerCharacter,
        now: i32,
        releasing: bool,
        time: u32,
    ) -> Result<Option<u32>> {
        let Some(Some(item)) = self.slots.get(n) else {
            return Ok(None);
        };
        if p.runtime.hp.dead
            || item.count == 0
            || !item.usable
            || item.minimum > i32::from(p.runtime.level)
            || (!releasing && self.times.cooling(item.id, item.rule, now))
            || (IsMyControlObject(&p.runtime)
                && !releasing
                && item.projectile.as_ref().is_some_and(|o| o.style != 0))
        {
            return Ok(None);
        }
        if let Some(rule) = item.recovery {
            for (hp, amount) in rule.select(|| p.runtime.damage.random_value()).amounts() {
                self.effects.restore_item(hp, amount, now, p)?;
            }
            crate::character::recovery::apc_item_status(&mut p.runtime, rule)?;
        }
        for &(hp, amount) in &item.restore {
            self.effects.restore_item(hp, amount, now, p)?;
        }
        if let Some(coin) = item.coin {
            self.coins.push((coin, time, now));
        }
        if let Some(dnf_pvf::equipment::WeaponPotion::Circle { index, data }) = item.enchantment {
            let identity = p.runtime.network_identity.context("missing APC item user")?;
            self.circle = Some((UseItemPacket { identity, item: item.id, time }, index, data));
        }
        if let Some(summon) = item.summon {
            self.summon = Some(summon);
        }
        if item.clear {
            p.runtime.clear_active_statuses(false)?;
        }
        if let Some(dnf_pvf::equipment::WeaponPotion::Direct { element: Some(element), duration_ms, category }) = item.enchantment {
            p.runtime.enchant_weapon_category(element, duration_ms, now, category);
        }
        if let Some(stats) = &item.stats {
            let stats = crate::character::recovery::select_stats(&mut p.runtime, stats.clone())?;
            if let Some((key, duration)) = &stats.buff {
                self.effects.buffs.apply(key, now, *duration);
            }
            if self.projection.use_stats(&mut p.runtime.attributes, item.id, &stats, now)? {
                p.on_attributes_changed(true, false)?;
            }
        }
        for (effect, duration) in &item.changes {
            self.effects.apply_change(effect, *duration, now);
        }
        if let Some(sound) = &item.sound {
            p.runtime.resources.play(sound);
        }
        let id = item.id;
        if !releasing {
            self.times.start(id, item.rule, now, true, false);
        }
        if let Some(projectile) = &item.projectile {
            self.released = projectile.registered.then(|| projectile.clone());
        }
        if !item.unlimited {
            let item = self.slots[n].as_mut().unwrap();
            item.count -= 1;
            if item.count == 0 {
                self.slots[n] = None;
            }
        }
        Ok(Some(id))
    }
    /// 47E6A0 的恢复复用 472690/472880。临时属性到期后由原投影恢复基线。
    pub(super) fn advance(
        &mut self,
        p: &mut PlayerCharacter,
        team: u16,
        pvf: &Archive,
        now: i32,
    ) -> Result<()> {
        for (coin, time, start) in self.coins.drain(..) {
            self.effects.start_fortune_coin(p, pvf, coin, time, start)?;
        }
        self.effects.advance_fortune_coins(p, pvf, now)?;
        if self.projection.expire_stats(&mut p.runtime.attributes, now)? {
            p.on_attributes_changed(true, false)?;
        }
        if self.slots.is_empty() && p.runtime.pvp_group.is_none() {
            return self.sync_attributes(p);
        }
        let actor = AuraActor {
            identity: p.runtime.network_identity.context("missing item owner")?,
            position: p.runtime.position(),
            team,
            excluded: p.runtime.hp.dead,
        };
        self.effects.advance(now, actor, &[]);
        self.effects.advance_restores(p, now)?;
        self.effects.buffs.sync(p, pvf, now)?;
        self.sync_attributes(p)
    }

    /// 道具和外部光环共用一次投影，任一来源离开都应保留另一来源。
    fn sync_attributes(&mut self, p: &mut PlayerCharacter) -> Result<()> {
        let changes = self.effects
                .changes
                .iter()
                .map(|(c, _)| c.clone())
                .chain(self.aura_changes.iter().cloned())
                .chain(p.runtime.common_skills.actor_changes(&p.runtime.appendages).cloned())
                .collect();
        if self.projection.sync_character(p, changes)? {
            p.on_attributes_changed(true, false)?;
        }
        Ok(())
    }
}

impl Apc {
    /// 队员的 05、1A 在场景扫描之外也可送达 APC，按实际控制权处理上限附加。
    pub fn sync_maximum_bonus(&mut self) -> Result<()> {
        self.party.items.projection.sync_maximum_bonus(&mut self.player)?;
        Ok(())
    }

    /// 47F815 只把队伍属性分派给存活且仍在场的同队 APC。
    pub fn receive_party_stats(&mut self, group: u16, id: u32, stats: &dnf_pvf::equipment::ItemStats, now: i32) -> Result<()> {
        if self.team == group && !self.acknowledged && !self.unsummoning() && !self.player.runtime.hp.dead
            && self.party.items.projection.use_stats(&mut self.player.runtime.attributes, id, stats, now)? {
            self.player.on_attributes_changed(true, false)?;
        }
        Ok(())
    }

    /// 636370 组队精灵与快捷栏道具共用角色恢复、状态和能力时钟。
    pub fn receive_group_fairy(
        &mut self, effect: &crate::passive_object::fairy::Effect,
        source: [u16; 2], group: u16, rules: &crate::combat::damage::DamageRules, pvf: &Archive, now: i32,
    ) -> Result<()> {
        if self.team == group && !self.acknowledged && !self.unsummoning() && !self.player.runtime.hp.dead {
            effect.apply(&mut self.player, &mut self.party.items.effects, source, rules, pvf, now)?;
        }
        Ok(())
    }

    /// 没有快捷道具栏的 APC 同样参与 578320 的范围检查。
    pub(in crate::dungeon::battle) fn sync_equipment_auras(&mut self, changes: Vec<ChangeStatus>) -> Result<()> {
        let items = &mut self.party.items;
        if items.aura_changes != changes {
            items.aura_changes = changes;
        }
        // 公共主动增益也会变化，不能仅凭外部光环空→空跳过；StatusProjection 自己去重全量来源。
        items.sync_attributes(&mut self.player)
    }

    /// 按穿戴表生成外观，初装和交换后共用实际实例。
    pub fn appearance(&self) -> Vec<dnf_protocol::Appearance> {
        self.worn
            .iter()
            .map(|e| dnf_protocol::Appearance {
                slot: e.slot,
                item: e.id,
                attribute: e.attribute,
                look: e.look,
                enchant: e.enchant,
            })
            .collect()
    }

    /// 供离屏回放核对原格返回的装备与部位冷却，格号沿用 4D121C 的背包编号。
    pub fn quick_equipment(&self) -> Vec<(u16, u32, bool)> {
        let items = &self.party.items;
        let now = self.player.runtime.resources.now_ms;
        items
            .gear
            .iter()
            .map(|(&i, piece)| {
                (
                    QUICK_ITEM_SLOTS.start + i as u16,
                    piece.id,
                    items.wear_times.cooling(piece.slot.into(), now),
                )
            })
            .collect()
    }

    /// 从 14h 已确认的生命变化和本地 AIC 恢复装备输入。副本不运行思考、施法、消耗品或创建。
    pub(in crate::dungeon::battle) fn mirror_equipment(&mut self, previous: i32) -> Result<()> {
        let r = &self.player.runtime;
        let items = &self.party.items;
        if !IsMyControlObject(r) && !r.hp.dead && !items.gear.is_empty() {
            self.ai.mirror_equipment(
                r.resources.now_ms,
                previous,
                [r.hp.value, r.attributes.integer("[hp max]")?],
                |id| ActiveStatus::ai_matches(id, |s| r.resources.statuses.has(s)),
                |slot| items.gear.contains_key(&slot),
            );
        }
        Ok(())
    }

    /// 只允许从已校验的按键流提取的装备输入在副本上推进，使用与控制端相同的时间、状态和按键边沿。
    pub(super) fn advance_equipment(&mut self, now: i32) -> Result<()> {
        let r = &mut self.player.runtime;
        let items = &mut self.party.items;
        if !self.ai.playing() || r.hp.dead {
            items.pressed = 0;
            return Ok(());
        }
        let input = self
            .ai
            .advance_input(now, GetState(&r.action).native_code(), || {
                r.damage.random_value()
            })?;
        let mask = self
            .ai
            .press(now, input, false, None, || r.damage.random_value())
            .filter(|key| (0x2e..=0x33).contains(key))
            .fold(0u8, |mask, key| mask | (1 << (key - 0x2e)));
        if let Some(n) = items.edge(mask) {
            items.request_equipment(n, &self.player, now);
        }
        Ok(())
    }

    /// 48A74D → 488A20 → 487750。APC 自有背包不提交玩家频道命令 19，旧件回到原快捷格。
    pub fn apply_pending_equipment(
        &mut self,
        pvf: &Archive,
        catalog: &Catalog,
        rules: &EquipmentRules,
        now: i32,
    ) -> Result<bool> {
        let items = &mut self.party.items;
        let Some(n) = items.pending_gear.take() else {
            return Ok(false);
        };
        let Some(piece) = items.gear.get(&n) else {
            return Ok(false);
        };
        let p = &mut self.player;
        let profile = &self.ai.scripts.character.profile;
        let job = profile.identity.job;
        let equ = catalog.get(piece.id)?;
        let slot = u16::from(piece.slot);
        // 4C7507 仅本机玩家继续检查所需技能，APC 经 4C75F0 检查等级。
        if p.runtime.hp.dead
            || items.wear_times.cooling(slot, now)
            || crate::inventory::check_worn(equ, slot, job, p.runtime.level.try_into()?).is_err()
        {
            return Ok(false);
        }
        let mut worn = self.worn.clone();
        let old = match worn.binary_search_by_key(&piece.slot, |e| e.slot) {
            Ok(i) => Some(std::mem::replace(&mut worn[i], piece.clone())),
            Err(i) => {
                worn.insert(i, piece.clone());
                None
            }
        };
        let mut bonuses = rules.collect(pvf, catalog, job, &worn)?;
        let mut attributes = crate::character::attributes::CharacterAttributes::from_apc_scaled(
            pvf,
            p.runtime.level,
            profile,
            self.tower_hp.unwrap_or(1.),
        )?;
        let (_, doc) = dnf_pvf::character::Document::for_job(pvf, job)?;
        p.change_weapon(pvf, &doc, bonuses.weapon_index()?)?;
        bonuses.install_modifiers(&mut p.skill_environment.modifier);
        p.install_skills_with_equipment(pvf, &self.learned, &bonuses.common.skills)?;
        if slot == 9 {
            // 同一武器子类也会更换十列参数及 LAY 中的主体，change_weapon 只负责切换职业表。
            EquipmentRules::install_worn_weapon_data(catalog, &worn, p)?;
            bonuses.install_motion_layers(pvf, catalog, &mut p.runtime.resources)?;
        }
        bonuses.refresh_mastery(p)?;
        bonuses.apply(&mut attributes)?;
        bonuses.install_attacks(&mut p.runtime.resources);
        items.projection.rebase(&mut attributes)?;
        p.runtime.attributes = attributes;
        p.on_attributes_changed(true, false)?;
        self.worn = worn;
        if let Some(old) = old {
            items.gear.insert(n, old);
        } else {
            items.gear.remove(&n);
        }
        items
            .wear_times
            .start(slot, p.equipment_cool_time(equ), now);
        Ok(true)
    }

    /// 594FF0 → 4FA8F0 与玩家共用场景的范围物件创建及受体检查。每次使用只交付一次。
    pub fn take_item_circle(&mut self) -> Option<(UseItemPacket, u16, [i32; 3])> {
        self.party.items.circle.take().filter(|(_, index, _)| {
            self.ai.scripts.character.profile.permits_object(u32::from(*index))
        })
    }

    /// 47D390…47D52C 仅控制端抽取等级。当前物品两端等级相等，阵和出生沿用 4FAB70 的方式二。
    pub fn install_item_summon(
        &mut self,
        pvf: &Archive,
        summons: &mut crate::character::equipment_effects::summon::Summons,
        seat: u8,
        now: i32,
    ) -> Result<()> {
        let Some(rule) = self.party.items.summon.take() else { return Ok(()) };
        let Some(master) = self.master else { return Ok(()) };
        let source = self.identity();
        summons.from_item(pvf, &mut self.player.runtime, rule, [dnf_protocol::peer::APC_NETWORK, master],
            source, seat, i32::from(self.team), now)
    }
}

impl Battle {
    /// 945A97 按角色身份和控制席位检查物品。发送时钟用于去重并保留 5924D0 的原始分支。
    pub fn receive_apc_item(
        &mut self,
        sender: u16,
        packet: UseItemPacket,
        now: i32,
    ) -> Result<bool> {
        let Some(a) = self.remote_apc(sender, packet.identity) else {
            return Ok(false);
        };
        let items = &mut a.party.items;
        if items.last.is_some_and(|(actor, time)| {
            actor == sender && packet.time.wrapping_sub(time) as i32 <= 0
        }) {
            return Ok(false);
        }
        let Some(i) = items
            .slots
            .iter()
            .position(|v| v.as_ref().is_some_and(|s| s.id == packet.item))
        else {
            return Ok(false);
        };
        if items.use_stack(i, &mut a.player, now, false, packet.time)?.is_none() {
            return Ok(false);
        }
        items.last = Some((sender, packet.time));
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 18h 的发送时钟与接收时钟奇偶相反。动画未完时换主，只有新控制席可结算一次。
    #[test]
    fn apc_fortune_and_weapon_circle() -> Result<()> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let pvf = Archive::open(root.join("dnf-client/Script.pvf"), &Default::default())?;
        let catalog = Catalog::load_runtime(&pvf)?;
        let mut p = PlayerCharacter::load_job(&pvf, 1, [300., 200., 0.], 0, 0, 60, 0)?;
        p.runtime.network_identity = Some([0x111, 10000]);
        p.skill_environment.network_identity = p.runtime.network_identity;
        let max = p.runtime.attributes.integer("[hp max]")?;
        for (clock, good) in [(1, true), (2, false)] {
            p.runtime.controlling = false;
            p.skill_environment.controlling = false;
            let begin = max / 2;
            p.runtime.assign_hp(begin, true);
            let mut items = QuickItems::load(&pvf, &catalog, &[[1047, 1]])?;
            let start = 13 - clock as i32;
            assert_eq!(items.use_stack(0, &mut p, start, false, clock)?, Some(1047));
            let path = if good { "common/etc/animation/fortunecoingood.ani" }
                       else { "common/etc/animation/fortunecoinbad.ani" };
            let end = start + crate::passive_object::EffectClip::load(&pvf, path)?.duration();
            items.advance(&mut p, 100, &pvf, start)?;
            items.change_master(true);
            p.runtime.controlling = true;
            p.skill_environment.controlling = true;
            items.advance(&mut p, 100, &pvf, end)?;
            assert_eq!(p.runtime.hp.value, begin);
            for tick in [end+1, end+101, end+2200] {
                items.advance(&mut p, 100, &pvf, tick)?;
            }
            let rate = if good { 0.2_f32 } else { -0.15_f32 };
            assert_eq!(p.runtime.hp.value, begin + (f64::from(max) * f64::from(rate)) as i32);
        }
        for (id, element) in [(1017, 0), (1018, 1)] {
            let mut items = QuickItems::load(&pvf, &catalog, &[[id, 1]])?;
            assert_eq!(items.input(1, &mut p, 30)?, Some(id as u32));
            let (packet, index, data) = items.circle.take().context("missing weapon circle")?;
            assert_eq!(packet.identity, p.runtime.network_identity.unwrap());
            assert_eq!((packet.item, index, data), (id as u32, 48018, [60000, element, 93]));
            assert!(items.input(1, &mut p, 31)?.is_none() && items.circle.is_none());
        }
        Ok(())
    }

    /// 投掷许可随控制权失效，接管中的装备键仍需等到松开后才可再次触发。
    #[test]
    fn ai_equipment_held_on_takeover() {
        let mut items = QuickItems::default();
        items.pending_gear = items.edge(2);
        items.change_master(true);
        assert_eq!(items.pending_gear, Some(1));
        assert_eq!(items.edge(2), None);
        items.change_master(false);
        assert_eq!(items.pending_gear, None);
        assert_eq!(items.edge(2), Some(1));
    }

    /// 对照比例、定量和附带睡眠的恢复。换主时只接管未交付部分。
    #[test]
    fn ai_stackable_recovery() -> Result<()> {
        let pvf = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &dnf_pvf::KeyMaterial::default(),
        )?;
        let catalog = Catalog::load_runtime(&pvf)?;
        let mut p = PlayerCharacter::load_initial(&pvf, [300., 200., 0.], 0, 0)?;
        p.runtime.network_identity = Some([0x111, 10000]);
        p.skill_environment.network_identity = p.runtime.network_identity;
        p.skill_environment.maximum_mp = 1000;
        for (id, duration, total) in [
            (8, 1000, 300), (1085, 100, 299), (7102, 1000, 300), (1061, 1000, 150),
        ] {
            // 睡眠贝肉为 25 级睡眠，60 级使用者的持续时间经等级差换算后为零。
            p.runtime.level = if id == 1061 { 25 } else { 60 };
            for mirror in [false, true] {
                let mut items = QuickItems::load(&pvf, &catalog, &[[id, 1]])?;
                p.runtime.controlling = !mirror;
                p.skill_environment.controlling = !mirror;
                p.usage.mp.value = 0;
                p.runtime.assign_hp(1, false);
                p.runtime.clear_active_statuses(false)?;
                assert_eq!(items.commit(0, &mut p, 0)?, Some(id as u32));
                assert_eq!(
                    p.runtime.has_active_status(crate::character::active_status::ActiveStatus::Sleep),
                    id == 1061 && !mirror
                );
                assert!(items.commit(0, &mut p, 0)?.is_none());
                items.advance(&mut p, 0, &pvf, duration / 2)?;
                if mirror {
                    assert_eq!(p.usage.mp.value, 0);
                    p.runtime.controlling = true;
                    p.skill_environment.controlling = true;
                    items.change_master(true);
                }
                items.advance(&mut p, 0, &pvf, duration)?;
                assert_eq!(
                    p.usage.mp.value,
                    if mirror { total - total / 2 } else { total }
                );
                assert_eq!(p.runtime.hp.value > 1, id != 1085);
                items.advance(&mut p, 0, &pvf, duration + 1)?;
                assert_eq!(
                    p.usage.mp.value,
                    if mirror { total - total / 2 } else { total }
                );
            }
        }
        p.runtime.level = 60;
        let mut items = QuickItems::load(&pvf, &catalog, &[[6502, 1]])?;
        let speeds = |p: &PlayerCharacter| -> Result<_> {
            Ok([
                p.runtime.attributes.integer("[attack speed]")?,
                p.runtime.attributes.integer("[move speed]")?,
            ])
        };
        let before = speeds(&p)?;
        assert_eq!(items.commit(0, &mut p, 0)?, Some(6502));
        items.advance(&mut p, 0, &pvf, 1_799_999)?;
        let after = speeds(&p)?;
        assert!(after[0] > before[0] && after[1] > before[1]);
        items.advance(&mut p, 0, &pvf, 1_800_000)?;
        assert_eq!(before, speeds(&p)?);

        // 1082 的抗性即时生效，只有应用武器伤害的 ATK 在延迟后才会得到元素。
        for remote in [false, true] {
            p.runtime.controlling = !remote;
            let mut items = QuickItems::load(&pvf, &catalog, &[[1082, 1]])?;
            let resistance = p.runtime.attributes.integer("[dark resistance]")?;
            assert_eq!(items.commit(0, &mut p, 0)?, Some(1082));
            items.advance(&mut p, 0, &pvf, 100)?;
            assert_eq!(p.runtime.attributes.integer("[dark resistance]")?, resistance + 10);
            let effect = *p.runtime.resources.enchantments.last().unwrap();
            let mut attack = crate::attack::AttackInfo::default();
            effect.install(&mut attack, 100);
            assert!(attack.elemental_properties.is_empty());
            attack.weapon_damage_apply = true;
            effect.install(&mut attack, 100);
            assert!(attack.elemental_properties.contains(&2));
            assert!(effect.color(59_999).is_some());
            assert!(effect.color(60_000).is_none());
            p.runtime.resources.advance_enchantments(60_000);
            items.advance(&mut p, 0, &pvf, 60_000)?;
            assert_eq!(p.runtime.attributes.integer("[dark resistance]")?, resistance);
        }
        Ok(())
    }
}

/// 快捷道具耗尽的APC仍须投影主动技能能力，空道具槽不能使共用附加对象失去消费者。
#[cfg(test)]
#[test]
fn noirpera_fighter_empty_items_common_projection()->Result<()> {
    let pvf=Archive::open(concat!(env!("CARGO_MANIFEST_DIR"),"/../../dnf-client/Script.pvf"),&dnf_pvf::KeyMaterial::default())?;
    let mut p=PlayerCharacter::load_job(&pvf,1,[0.;3],0,0,60,2)?;
    p.runtime.network_identity=Some([0x111,10000]);
    let mut items=QuickItems::default();
    let base=p.runtime.attributes.integer("[jump power]")?;
    p.runtime.common_skills.timed_change(175,0,1000,crate::global::status::CreateChangeStatus(
        8,
        false,
        50.,
    ));
    items.advance(&mut p,100,&pvf,0)?;
    assert_eq!(p.runtime.attributes.integer("[jump power]")?,base+50);
    items.advance(&mut p,100,&pvf,1)?;
    assert_eq!(p.runtime.attributes.integer("[jump power]")?,base+50);
    p.runtime.common_skills.remove_effect(175);
    items.advance(&mut p,100,&pvf,2)?;
    assert_eq!(p.runtime.attributes.integer("[jump power]")?,base);
    Ok(())
}
