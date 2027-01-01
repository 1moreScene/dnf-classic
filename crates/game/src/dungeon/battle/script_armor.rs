//! IRDMonster 的事件及攻击霸体。模板保存原表序号，耐久、触发时钟及受击动画属于实例。
use super::*;
use crate::passive_object::{AttachedAnimation, EffectClip};
use dnf_protocol::peer::MonsterArmorPacket;
use dnf_pvf::monster::additional::Field;

// 9069F2、906B86 事件与攻击使用同一组种类，攻击表在编码时加偏移。
const BREAKABLE: i32 = 0;
const HALF: i32 = 1;
const UNBREAKABLE: i32 = 2;
const ATTACK_OFFSET: i32 = 13;
const ATTACK_BREAKABLE: i32 = ATTACK_OFFSET + BREAKABLE;
const ATTACK_HALF: i32 = ATTACK_OFFSET + HALF;
const ATTACK_UNBREAKABLE: i32 = ATTACK_OFFSET + UNBREAKABLE;

#[derive(Clone, Copy)]
struct Entry {
    condition: i32,
    slot: i32,
    argument: i32,
    duration: i32,
    repeat: bool,
    kind: i32,
    parameters: [i32; 4],
    index: i32,
}
pub(super) struct Parameters {
    rows: Vec<Entry>,
    effects: Vec<EffectClip>,
}
impl Parameters {
    /// 9069F2、906B86 读取独立序号，514530…514A51 装载通用受击层。
    pub(super) fn load(pvf: &Archive, doc: &Doc) -> Result<Option<Box<Self>>> {
        if doc.last("[event super on scr]").is_none() && doc.last("[atk super on scr]").is_none() {
            return Ok(None);
        }
        let mut rows = Vec::new();
        let mut count = [0; 2];
        for item in doc.additional() {
            let (_, Field::Super(entries)) = item? else {
                continue;
            };
            for row in entries {
                let (condition, slot, argument, duration, repeat) =
                    match (row.condition, row.arguments.as_slice()) {
                        ("[attack index]", &[slot]) => (-1, slot, 0, -1, 0),
                        ("[on time]", &[t, d, r]) => (0, -1, t, d, r),
                        ("[on hp]", &[hp, d, r]) => (1, -1, hp, d, r),
                        ("[always]", &[t, r]) => (2, -1, t, -1, r),
                        ("[counter]", &[n, d, r]) => (3, -1, n, d, r),
                        _ => anyhow::bail!("invalid MOB super armor condition"),
                    };
                let attack = usize::from(condition < 0);
                let kind = match row.kind {
                    "[breakable]" => BREAKABLE,
                    "[half]" => HALF,
                    "[unbreakable]" => UNBREAKABLE,
                    _ => anyhow::bail!("invalid MOB super armor type"),
                } + if attack != 0 { ATTACK_OFFSET } else { 0 };
                rows.push(Entry {
                    condition,
                    slot,
                    argument,
                    duration,
                    repeat: repeat != 0,
                    kind,
                    parameters: row.parameters,
                    index: count[attack],
                });
                count[attack] += 1;
            }
        }
        if rows.is_empty() {
            return Ok(None);
        }
        let effects = [
            "common/commoneffect/animation/newsuperarmorlarge.ani",
            "common/commoneffect/animation/newsuperarmorsmall.ani",
            "common/commoneffect/animation/newsuperarmorsmalleff.ani",
            "common/commoneffect/animation/newsuperarmorsmallback.ani",
            "common/commoneffect/animation/newsuperarmorsmalleffback.ani",
        ]
        .into_iter()
        .map(|p| EffectClip::load(pvf, p))
        .collect::<Result<Vec<_>>>()?;
        Ok(Some(Box::new(Self { rows, effects })))
    }
}

struct Status {
    active: bool,
    stage: i32,
    next: Option<i32>,
    since: i32,
    maximum: i32,
    remaining: i32,
    recovery: i32,
    fraction: f32,
    last: i32,
}

impl Status {
    /// 5070A4、5070E5 在生命上限确定后调用 7B1B40，两次整数除法分别截断。
    fn new(row: Entry, hp: i32, now: i32) -> Self {
        let maximum = hp.wrapping_mul(row.parameters[0]) / 100;
        Self {
            active: row.condition == 2,
            stage: 1,
            next: (row.condition == 0).then_some(now),
            since: now,
            maximum,
            remaining: maximum,
            recovery: maximum.wrapping_mul(row.parameters[1]) / 100,
            fraction: 0.,
            last: now,
        }
    }
    /// 7B1B90 清空累计恢复量并恢复耐久，7B1BE0 在时间事件激活时重启持续时钟。
    fn set(&mut self, row: Entry, active: bool, now: i32) {
        self.active = active;
        self.since = now;
        self.last = now;
        if active {
            self.next = None;
        } else {
            self.next = row.repeat.then_some(now);
            self.remaining = self.maximum;
            self.fraction = 0.;
        }
    }
    /// 7B1D00 按原整数顺序计算两段消耗，前两次除以一百均发生在乘伤害以前。
    fn hit(&mut self, row: Entry, damage: i32) {
        if !matches!(row.kind, BREAKABLE | ATTACK_BREAKABLE) {
            return;
        }
        let [a, _, b, c] = row.parameters.map(|n| n.min(100) / 100);
        let first = damage.wrapping_mul(1i32.wrapping_sub(a.wrapping_mul(b)));
        let second = damage.wrapping_sub(c.wrapping_mul(a).wrapping_mul(damage) / 2);
        self.remaining = self.remaining.wrapping_sub(first).wrapping_sub(second);
    }
    /// 7B1F60、7B21A0 按原严格大于判时。生命事件以损失的最大生命百分比为步长。
    fn advance(
        &mut self,
        row: Entry,
        hp: i32,
        max: i32,
        now: i32,
        controller: bool,
    ) -> Option<bool> {
        if row.condition == 1 {
            let step = (f64::from(row.argument.wrapping_mul(max)) * f64::from(0.01_f32)) as i32;
            if step > 0 {
                let stage = 1 + max.saturating_sub(hp).saturating_sub(1).max(0) / step;
                if stage > self.stage {
                    self.stage = if row.repeat { stage } else { 100 };
                    self.set(row, true, now);
                }
            }
        }
        if !self.active
            && self
                .next
                .is_some_and(|start| now.wrapping_sub(start) > row.argument)
            && (row.condition == 2 || row.condition == 0 && controller)
        {
            self.set(row, true, now);
            if row.condition == 0 {
                return Some(true);
            }
        }
        if !self.active {
            return None;
        }
        let broken = matches!(row.kind, BREAKABLE | ATTACK_BREAKABLE) && self.remaining <= 0;
        let expired = matches!(row.condition, 0 | 1)
            && row.duration != -1
            && now.wrapping_sub(self.since) > row.duration;
        if broken || expired {
            if matches!(row.kind, BREAKABLE | ATTACK_BREAKABLE) && !controller {
                return None;
            }
            self.set(row, false, now);
            return matches!(row.kind, BREAKABLE | ATTACK_BREAKABLE).then_some(false);
        }
        // 7B1C30 达到一个整数点时丢弃余数，不能将每帧的小数直接截为零。
        if matches!(row.kind, BREAKABLE | ATTACK_BREAKABLE) && self.remaining != self.maximum {
            self.fraction += self.recovery.wrapping_mul(now.wrapping_sub(self.last)) as f32 * 0.001;
            if self.fraction.abs() >= 1. {
                self.remaining = self
                    .remaining
                    .wrapping_add(self.fraction as i32)
                    .min(self.maximum);
                self.fraction = 0.;
            }
        }
        self.last = now;
        None
    }
}

pub(super) struct Instance {
    statuses: Vec<Status>,
    layers: AttachedLayers,
    controller: bool,
    large: Option<i32>,
    small: Option<i32>,
}
impl Instance {
    /// 7B1AC6 在构造时直接开启 always，计时条件从创建时刻起算。
    pub(super) fn new(data: &Parameters, hp: i32, now: i32) -> Box<Self> {
        Box::new(Self {
            statuses: data.rows.iter().map(|&r| Status::new(r, hp, now)).collect(),
            layers: vec![],
            controller: false,
            large: None,
            small: None,
        })
    }
    /// 4FCB50 先查攻击表，再查事件表。4FF1D0 用 4F8F20 选择最大种类，同值保留第一行。
    fn selected(&self, p: &Parameters) -> Option<usize> {
        self.statuses
            .iter()
            .enumerate()
            .filter(|(_, s)| s.active)
            .min_by_key(|(i, _)| -p.rows[*i].kind)
            .map(|(i, _)| i)
    }
}

impl Monster {
    /// 50F136 和 50FB5B 用原槽解除旧攻击、再安装新攻击，独立于 ANI 文件名。
    pub(super) fn enter_script_armor(&mut self, now: i32) {
        if self.script_armor.is_none() {
            return;
        }
        let identity = self.identity();
        let master = self.master();
        let (Some(p), Some(instance)) = (&self.data.script_armor, &mut self.script_armor) else {
            return;
        };
        let slot = match self.state {
            State::Attack(i) => Some(self.data.skills[i].index as i32),
            _ => None,
        };
        for (&row, status) in p.rows.iter().zip(&mut instance.statuses) {
            if row.condition == -1 {
                if status.active {
                    // 7B1ED9…7B1EFA 已激活的可破攻击霸体在正常退招时也要通知。
                    if row.kind == ATTACK_BREAKABLE
                        && instance.controller
                        && let Some(actor) = master
                    {
                        self.sync.armor.push(MonsterArmorPacket {
                            identity,
                            actor,
                            condition: row.condition,
                            kind: row.kind,
                            index: row.index,
                            active: false,
                        });
                    }
                    status.set(row, false, now);
                }
                if Some(row.slot) == slot {
                    status.set(row, true, now);
                }
            }
        }
        if self.state == State::Down {
            instance.layers.clear();
        }
    }
    /// 4BE5E5、4BE612 在半霸体下额外检查实际攻击者的 +1C4。
    pub(super) fn script_protects(&self, character: bool) -> bool {
        let (Some(p), Some(instance)) = (&self.data.script_armor, &self.script_armor) else {
            return false;
        };
        instance
            .selected(p)
            .is_some_and(|i| !character || !matches!(p.rows[i].kind, HALF | ATTACK_HALF))
    }
    /// 控制端按 501980 发送时间触发和破甲，攻击进入退出和生命阶段在两端独立推进。
    pub(super) fn advance_script_armor(&mut self, now: i32, controller: bool) -> Result<()> {
        if self.script_armor.is_none() || self.hp <= 0 {
            return Ok(());
        }
        let max = self.max_hp();
        let identity = self.identity();
        let master = self.master();
        let (Some(p), Some(instance)) = (&self.data.script_armor, &mut self.script_armor) else {
            return Ok(());
        };
        let active = instance.selected(p).is_some();
        instance.controller = controller;
        Motion::advance_layers(&mut instance.layers, now)?;
        for (&row, status) in p.rows.iter().zip(&mut instance.statuses) {
            if let Some(active) = status.advance(row, self.hp, max, now, controller)
                && let Some(actor) = master
            {
                self.sync.armor.push(MonsterArmorPacket {
                    identity,
                    actor,
                    condition: row.condition,
                    kind: row.kind,
                    index: row.index,
                    active,
                });
            }
        }
        // 4FD196 → 4F9038 → 804156。只在从无生效段到霸体时调 +34C。
        if self.info.monster_index == 3001 && !active && instance.selected(p).is_some() {
            self.request_speech(24, Some(0), false);
        }
        Ok(())
    }
    /// 5074E0 使用计算出的伤害，生命扣减与破甲耐久消耗互不抵消。
    pub(super) fn damage_script_armor(&mut self, damage: i32) {
        let (Some(p), Some(instance)) = (&self.data.script_armor, &mut self.script_armor) else {
            return;
        };
        if let Some(i) = instance.selected(p) {
            instance.statuses[i].hit(p.rows[i], damage);
        }
    }
    /// 50AB3D…50B14B 按攻击者、正背面和两只独立时钟挂接受击动画。
    pub(super) fn armor_contact(&mut self, character: bool, x: i32, now: i32) -> Result<()> {
        if self.script_armor.is_none() || self.hp <= 0 || matches!(self.state, State::Knockback(_))
        {
            return Ok(());
        }
        let h = self.hit_height();
        let front = if self.right {
            x > self.position()[0]
        } else {
            x < self.position()[0]
        };
        let (Some(p), Some(instance)) = (&self.data.script_armor, &mut self.script_armor) else {
            return Ok(());
        };
        let Some(i) = instance.selected(p) else {
            return Ok(());
        };
        let kind = p.rows[i].kind;
        if matches!(kind, UNBREAKABLE | ATTACK_UNBREAKABLE) {
            return Ok(());
        }
        let large = character
            && !matches!(kind, HALF | ATTACK_HALF)
            && instance.large.is_none_or(|t| now.wrapping_sub(t) >= 400);
        let range = if large {
            instance.large = Some(now);
            0..1
        } else {
            if instance.small.is_some_and(|t| now.wrapping_sub(t) < 200) {
                return Ok(());
            }
            instance.small = Some(now);
            if front { 1..3 } else { 3..5 }
        };
        for (n, i) in range.enumerate() {
            let effect = &p.effects[i];
            instance.layers.retain(|(a, _)| a.path != effect.path);
            let y = if n == 0 {
                h / 8
            } else {
                h / (now.rem_euclid(7) + 5)
            };
            instance.layers.push((
                AttachedAnimation {
                    offset: [0; 2],
                    scale: h as f32 / 100.,
                    ground: false,
                    path: effect.path.into(),
                    clock: effect.start(now)?,
                    layer: n as i32 + 1,
                },
                [0, -y],
            ));
        }
        instance.layers.sort_by_key(|(a, _)| a.layer);
        Ok(())
    }
    /// 绘制端复用普通附层的时钟和翻面，缩放按 108C9A8 的百分比除数。
    pub fn script_armor_layers(&self) -> impl Iterator<Item = &(AttachedAnimation, [i32; 2])> {
        self.script_armor.iter().flat_map(|v| &v.layers)
    }
}

impl Battle {
    /// 94339B → 505200 以完整身份和控制者校验分表序号，接收时不回发。
    pub fn receive_monster_armor(
        &mut self,
        sender: u16,
        packet: MonsterArmorPacket,
        now: i32,
    ) -> bool {
        if sender == self.roster.local
            || sender != packet.actor
            || !self.roster.members.contains(&Some(sender))
        {
            return false;
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            m.identity() == packet.identity
                && m.master() == Some(sender)
                && m.hp > 0
                && !m.acknowledged
        }) else {
            return false;
        };
        let (Some(p), Some(instance)) = (&m.data.script_armor, &mut m.script_armor) else {
            return false;
        };
        let Some(i) = p.rows.iter().position(|r| {
            r.kind == packet.kind && r.condition == packet.condition && r.index == packet.index
        }) else {
            return false;
        };
        let row = p.rows[i];
        if (packet.active && row.condition != 0) || (!packet.active && !matches!(row.kind, BREAKABLE | ATTACK_BREAKABLE))
        {
            return false;
        }
        if instance.statuses[i].active == packet.active {
            return false;
        }
        let active = instance.selected(p).is_some();
        instance.statuses[i].set(row, packet.active, now);
        if m.info.monster_index == 3001 && !active && instance.selected(p).is_some() {
            m.request_speech(24, Some(0), false);
        }
        true
    }
}
