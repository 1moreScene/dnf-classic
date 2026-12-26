//! CNRebirthBase 的召唤表、计时、离场和派生技能。原下标和网络身份均保留至对象注销。
use super::*;
use crate::{
    character::{equipment_effects::AuraActor, native_aura::CNAuraChangeStatusMaster},
    particle_scene::GraphicSource,
};
use dnf_protocol::peer::{ObjectDirection, StationaryObjectPacket};
use dnf_pvf::equipment::ChangeStatus;

pub(super) struct Parameters {
    values: Vec<i32>,
    basis: i32,
    children: Vec<(u16, usize)>,
    attempts: i32,
    interval: i32,
    chance: i32,
    power_down: Option<Arc<GraphicSource>>,
}

impl Parameters {
    /// 823240…82332B 先读取数量 N，继而读取 N 组模板、数量，以及次数、间隔和百分比。
    pub(super) fn load(
        pvf: &Archive,
        id: u16,
        basis: i32,
        doc: &Doc,
    ) -> Result<Option<Arc<Self>>> {
        if !matches!(id, 1038..=1043) {
            return Ok(None);
        }
        let row = doc.field("[int data]")?;
        let values = (0..row.values.len())
            .map(|i| row.integer(i))
            .collect::<Result<Vec<_>>>()?;
        let mut children = vec![];
        let (attempts, interval, chance) = if id >= 1040 {
            let n = usize::try_from(row.integer(0)?)?;
            for i in 0..n {
                children.push((
                    row.integer(2 * i + 1)?.try_into()?,
                    row.integer(2 * i + 2)?.try_into()?,
                ));
            }
            (
                row.integer(2 * n + 1)?,
                row.integer(2 * n + 2)?,
                row.integer(2 * n + 3)?,
            )
        } else {
            (0, 0, 0)
        };
        // 821E83、821B06、821753、82257E、823908、823998、822823 访问的最后一列。
        let required = match id {
            1038 => 4,
            1039 => 3,
            1040 => 2 * children.len() + 3,
            1041 => 2 * children.len() + 5,
            1042 => 2 * children.len() + 7,
            _ => 0,
        };
        ensure!(values.len() >= required, "short rebirth parameters {id}");
        let power_down = matches!(id, 1040 | 1041)
            .then(|| GraphicSource::load(pvf, "common/commoneffect/particle/monsterpowerdown.ptl"))
            .transpose()?;
        Ok(Some(Arc::new(Self {
            values,
            basis,
            children,
            attempts,
            interval,
            chance,
            power_down,
        })))
    }
}

#[derive(Default)]
pub(super) struct Instance {
    remaining: i32,
    pending: bool,
    checked: i32,
    found: bool,
    pub(super) released: i32,
    pub(super) partner: Option<[u16; 2]>,
    boost: bool,
    pub(super) ignite: bool,
    exploded: bool,
    weakened: bool,
    emission: Option<crate::particle::Emitter>,
    aura: Option<CNAuraChangeStatusMaster>,
}
impl Instance {
    /// 8232D1 和 821571 分别启动召唤和抓取时钟。每个对象独立记账。
    pub(super) fn new(data: &Template, now: i32) -> Option<Box<Self>> {
        let p = data.rebirth.as_ref()?;
        Some(Box::new(Self {
            remaining: p.attempts,
            checked: now,
            released: now,
            ..Default::default()
        }))
    }
}
impl Monster {
    /// 82256E 入场或上次离开状态 17 之后，参数一规定的间隔满才能再抓。
    pub(super) fn sister_ready(&self, now: i32) -> bool {
        now.wrapping_sub(self.rebirth.as_ref().unwrap().released)
            >= self.data.rebirth.as_ref().unwrap().values[1]
    }
    /// 822B60 和 822CA0 在首次失去召唤来源时缩小本体和装备，独立的准备层不受影响。
    pub(super) fn instance_scale(&self) -> f32 {
        if self.rebirth.as_ref().is_some_and(|s| s.weakened) {
            1. - 0.1
        } else {
            self.knight_scale()
        }
    }
    /// 8229E0 离开动作零才扣次数，受击打断也扣。切入时只提交语音和台词，召唤由控制者执行。
    pub(super) fn enter_rebirth(&mut self, previous: State, now: i32) -> Result<()> {
        let id = self.info.monster_index;
        if id >= 1040 && matches!(previous,State::Attack(i) if self.data.skills[i].index==0) {
            self.rebirth.as_mut().unwrap().remaining -= 1;
        }
        if matches!(id, 1038 | 1040..=1042) && self.state == State::Down && previous != State::Down
        {
            self.native.sounds.push("BELIEVER_DIE");
        }
        if let State::Attack(i) = self.state {
            let slot = self.data.skills[i].index;
            if id >= 1040 && slot == 0 {
                self.rebirth.as_mut().unwrap().pending = true;
            }
            // 4CB7EE 在安装攻击资料之前播放 +20E4。领主在 823F30 的构造路径中覆盖它。
            if id >= 1040 {
                self.native.sounds.push(if id == 1043 {
                    "R_KATANAA_HIT"
                } else {
                    "KNIFE_HIT"
                });
            }
            if matches!(id, 1040..=1042) {
                self.request_speech(24, Some(usize::from(slot == 0)), false);
            }
        }
        if id == 1038 && self.state == State::Custom(1) {
            for (slot, layer) in [(0, 100), (1, -100), (2, -100)] {
                self.native_layer(slot, layer, [0; 2], now)?;
            }
            self.rebirth.as_mut().unwrap().checked = now;
        }
        Ok(())
    }

    /// 821CA0、820F10、822640、823A70 使用同一组普通模式。兄弟在模式 25 仍有有效目标时不改目的地。
    pub(super) fn rebirth_mode(&mut self, target: bool, now: i32) -> Result<()> {
        let id = self.info.monster_index;
        if id == 1038 && matches!(self.native_ai_mode.mode, 7 | 25) {
            return Ok(());
        }
        if id >= 1040 {
            self.advance_native_ai_mode_base(target, now)?;
        }
        match self.native_ai_mode.mode {
            0 => self.initialize_native_ai_mode(now)?,
            4 | 5 if !target => self.change_native_ai_mode(13, now)?,
            13..=15 if target => self.change_native_ai_mode(4, now)?,
            _ => {}
        }
        if id < 1040 {
            self.advance_native_ai_mode_base(target, now)?;
        }
        Ok(())
    }

    /// 822EE0 数房间里登记的 211 对象。召唤者自己也计数，召唤阵和已注销但保留弹体的实例不计。
    fn rebirth_count(&self, party: &PartyFrame<'_>) -> Option<usize> {
        let state = self.rebirth.as_ref().unwrap();
        if state.remaining == 0
            || state.pending
            || party
                .summons
                .circles
                .iter()
                .any(|c| c.pending_owner() == Some(self.identity()))
        {
            return None;
        }
        let mut count = 1;
        for m in party
            .before
            .iter()
            .chain(party.after)
            .filter(|m| m.active() && !(m.acknowledged && m.death_ready()))
        {
            count += 1;
            if m.source() == Some(self.identity()) {
                return None;
            }
        }
        Some(count)
    }

    /// 7B17D1 传入非空七字节块，三个标志和持续时间均为零，沿用完整法阵和 16h。
    fn rebirth_summon(
        &self,
        index: u16,
        position: [i32; 3],
        right: bool,
    ) -> crate::action::SpawnSummon {
        crate::action::SpawnSummon {
            index: index.into(),
            level: self.data.rebirth.as_ref().unwrap().basis,
            kind: dnf_pvf::summon::Kind::Monster,
            team: self.team().into(),
            duration: 0,
            circle: true,
            jump: None,
            position,
            right,
        }
    }

    /// 除共享声明外，按同一七字节扩展、朝向和继承资料重建接收的单行 16h。
    pub(super) fn permits_rebirth_summon(
        &self,
        p: &dnf_protocol::peer::SummonPacket,
        basis: i32,
    ) -> bool {
        let [row] = p.monsters.as_slice() else {
            return false;
        };
        if self.acknowledged || !self.rebirth_child(row.index, basis) || row.position[2] != 0 {
            return false;
        }
        let child = self.rebirth_summon(row.index, row.position.map(i32::from), row.direction != 0);
        let Ok(mut expected) = last_action::packet(self.identity(), &child) else {
            return false;
        };
        expected.inherited = self.inheritance();
        expected.monsters[0].identity = row.identity;
        *p == expected
    }

    /// 7B1730 的随机偏移开关为零。7B179B 与 7B17B7 在原点各尝试一次 4A6830，失败只终止本组。
    fn summon_rebirth_children(&mut self, map: &CNRDMap) -> Result<bool> {
        let p = self.data.rebirth.clone().unwrap();
        let [x, y, _] = self.position();
        let mut queued = false;
        for &(index, count) in &p.children {
            for _ in 0..count {
                let Some(point) = self
                    .summon_position(map, [x, y])
                    .or_else(|| self.summon_position(map, [x, y]))
                else {
                    break;
                };
                self.act_summons
                    .push(self.rebirth_summon(index, point, self.right));
                queued = true;
            }
        }
        Ok(queued)
    }

    /// 7B1808…7B1816 沿用队伍、地下城基准等级和方式二。15h 可对应任一组，不能只承认首组。
    pub(super) fn rebirth_child(&self, id: u16, basis: i32) -> bool {
        self.data
            .rebirth
            .as_ref()
            .is_some_and(|p| p.basis == basis && p.children.iter().any(|&(i, n)| i == id && n > 0))
    }

    /// 823730 只在第一次成功召出时安装。5E4A70 的派生筛选只允许来源本身。
    pub(super) fn install_bishop_aura(&mut self) {
        let p = self.data.rebirth.as_ref().unwrap();
        let s = self.rebirth.as_mut().unwrap();
        let i = p.children.len() * 2;
        s.aura.get_or_insert_with(|| {
            CNAuraChangeStatusMaster::owner(
                p.values[i + 6],
                vec![
                    ChangeStatus {
                        kind: 3,
                        percent: true,
                        value: p.values[i + 5] as f32,
                    },
                    ChangeStatus {
                        kind: 2,
                        percent: true,
                        value: p.values[i + 4] as f32,
                    },
                ],
            )
        });
    }

    /// 主教只有成功召唤后才需要场景成员表。
    pub(super) fn has_bishop_aura(&self) -> bool {
        self.rebirth.as_ref().is_some_and(|r| r.aura.is_some())
    }

    /// 823855 后通过公共范围附加结算，死亡或注销时撤销。
    pub(super) fn advance_bishop_aura(
        &mut self,
        now: i32,
        owner: AuraActor,
        actors: &[AuraActor],
        out: &mut Vec<([u16; 2], ChangeStatus)>,
    ) {
        if let Some(aura) = self.rebirth.as_mut().and_then(|r| r.aura.as_mut()) {
            aura.advance(now, owner, actors, out);
        }
    }

    /// 823400 全部派生类在普通移动决策前检查召唤。未到间隔、尚有子代或次数耗尽均不抽签。
    pub(super) fn advance_rebirth(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        now: i32,
    ) -> Result<()> {
        let id = self.info.monster_index;
        let p = self.data.rebirth.clone().unwrap();
        let s = self.rebirth.as_mut().unwrap();
        if matches!(id, 1038 | 1040..=1042) && !s.found && self.control.target.is_some() {
            self.native.sounds.push("BELIEVER_FIND");
            s.found = true;
        }
        if let (Some(clock), Some(g)) = (&mut s.emission, &p.power_down)
            && !player.particles.emit_following(
                g,
                clock,
                self.position.map(|v| v as i32),
                now,
                None,
            )?
        {
            s.emission = None;
        }
        if id == 1038 {
            return self.advance_brother(party, now);
        }
        if id == 1039 || !party.controller || !matches!(self.state, State::Waiting | State::Moving)
        {
            return Ok(());
        }
        if id == 1043 && self.try_rebirth_leader_cast(player, now)? {
            return Ok(());
        }
        if now.wrapping_sub(self.rebirth.as_ref().unwrap().checked) <= p.interval {
            return Ok(());
        }
        let Some(count) = self.rebirth_count(party) else {
            return Ok(());
        };
        self.rebirth.as_mut().unwrap().checked = now;
        if (player.runtime.damage.random_value() % 100) as i32 >= p.chance
            || self.control.target.is_none()
            || count >= 20
        {
            return Ok(());
        }
        let slot = self.data.attack_slot(0).context("missing rebirth cast")?;
        self.switch(State::Attack(slot), now)
    }
}

impl Monster {
    /// 821B30 叠绘追赶中的白色层，前一秒按 BC7400 插值，从 100 升到 220。
    pub(super) fn rebirth_tint(&self, now: i32) -> Option<[u8; 4]> {
        let s = self.rebirth.as_ref()?;
        if s.partner.is_none() || self.hp <= 0 {
            return None;
        }
        let alpha = 100 + 120 * now.wrapping_sub(s.checked).clamp(0, 1000) / 1000;
        Some([255, 255, 255, alpha as u8])
    }

    /// 821860 先复核原目标，失效当帧不重选。没有目标时按对象顺序找同队正在抓取的姐妹。
    fn advance_brother(&mut self, party: &PartyFrame<'_>, now: i32) -> Result<()> {
        let p = self.data.rebirth.clone().unwrap();
        if self.state == State::Custom(1) {
            // 821980 以附加槽零的结束位为准。首帧已在 +104 挂入。
            let bg = &self.data.attack_motion.extra[&0].clip;
            if let Some((a, _)) = self
                .attached
                .iter_mut()
                .find(|(a, _)| Arc::ptr_eq(&a.clock.clip, bg))
            {
                a.clock.advance(now)?;
                if a.clock.finished && !self.rebirth.as_ref().unwrap().exploded {
                    self.rebirth.as_mut().unwrap().ignite = true;
                }
            }
            if self.rebirth.as_ref().unwrap().ignite {
                return Ok(());
            }
        }
        let team = self.team();
        let old = self.rebirth.as_ref().unwrap().partner;
        let target = party.before.iter().chain(party.after).find(|m| {
            m.info.monster_index == 1039
                && m.team() == team
                && m.hp > 0
                && !m.acknowledged
                && m.bite_target().is_some()
                && old.is_none_or(|id| id == m.identity())
        });
        self.rebirth.as_mut().unwrap().partner = target.map(Monster::identity);
        if !party.controller {
            return Ok(());
        }
        if self.state == State::Custom(1) {
            if target.is_none() && self.rebirth.as_ref().unwrap().boost {
                self.rebirth_boost(false, now)?;
            }
        } else if let Some(partner) = target {
            let [x, y, _] = partner.position();
            if old.is_some() && object_distance(self.position(), partner.position()) < p.values[1] {
                self.change_native_ai_mode(7, now)?;
                self.switch(State::Custom(1), now)?;
            } else if self.native_ai_mode_due(now)
                && matches!(self.native_ai_mode.mode, 4 | 5 | 13 | 24)
            {
                if !self.rebirth.as_ref().unwrap().boost {
                    self.rebirth_boost(true, now)?;
                }
                self.set_native_ai_destination([x, y], now)?;
            }
        } else if self.rebirth.as_ref().unwrap().boost {
            self.rebirth_boost(false, now)?;
            if self.native_ai_mode.mode == 25 {
                self.change_native_ai_mode(15, now)?;
            }
        }
        Ok(())
    }

    /// 821C36、821F1E 加减同一移速倍率，保留装备和异常的独立贡献。
    fn rebirth_boost(&mut self, start: bool, now: i32) -> Result<()> {
        let amount = self.data.rebirth.as_ref().unwrap().values[2] as f32 * 0.001;
        let rate = self.native_multipliers.get(&11).copied().unwrap_or(1.);
        self.set_native_attribute_multiplier(11, rate + if start { amount } else { -amount });
        self.rebirth.as_mut().unwrap().boost = start;
        if self.state == State::Moving
            && let Some(speed) = self.motion_speed(self.state)
        {
            self.animation.change_speed(speed, now)?;
        }
        Ok(())
    }

    /// 821720 和 8217C0 各用自己的攻击参数列，爆点为当前位置上方五十，方向四按创建者解析。
    fn rebirth_explosion(&self) -> Option<(i32, [i32; 3])> {
        let index = explosion_column(self.info.monster_index)?;
        let [x, y, z] = self.position();
        Some((self.data.rebirth.as_ref()?.values[index], [x, y, z + 50]))
    }
}

/// 821720、8217C0 的自爆入口及攻击参数列。频道校验无击杀者的 42 时使用同一份范围。
pub(super) fn explosion_column(index: u16) -> Option<usize> {
    match index {
        1038 => Some(0),
        1039 => Some(2),
        _ => None,
    }
}

impl Battle {
    /// 8235CF、8236CF 交付本体脚本姓名，频道收发和 UI 重绘不重放降级消息。
    pub fn take_power_down_notices(&mut self) -> Vec<dnf_pvf::character::TextValue> {
        std::mem::take(&mut self.summons.power_down_notices)
    }

    /// 8219F2、821ACC、821B0C 向锁定姐妹和范围内同队兄弟姐妹分别发一次，含自身，不递归扩散。
    pub(super) fn resolve_rebirth_blast(
        &mut self,
        i: usize,
        player: &mut PlayerCharacter,
        seat: u8,
        online: bool,
        now: i32,
    ) -> Result<()> {
        let local = self.local_actor();
        let source = &mut self.monsters[i];
        source.rebirth.as_mut().unwrap().ignite = false;
        let partner = source.rebirth.as_ref().unwrap().partner;
        let range = source.data.rebirth.as_ref().unwrap().values[3];
        let origin = source.position();
        let team = source.team();
        let first = partner.and_then(|id| self.monsters.iter().position(|m| m.identity() == id));
        for j in first.into_iter().chain(0..self.monsters.len()) {
            let m = &mut self.monsters[j];
            if explosion_column(m.info.monster_index).is_none()
                || m.hp <= 0
                || m.acknowledged
                || m.team() != team
                || m.master() != Some(local)
                || m.rebirth.as_ref().unwrap().exploded
                || (Some(m.identity()) != partner && object_distance(origin, m.position()) >= range)
            {
                continue;
            }
            let (power, position) = m.rebirth_explosion().unwrap();
            let def = m.data.attack_motion.stationary[&30523].clone();
            m.publish_stationary(
                player,
                &mut self.summons,
                seat,
                online,
                now,
                m.identity(),
                def,
                position,
                ObjectDirection::from(m.right),
                power,
                false,
            )?;
            m.rebirth.as_mut().unwrap().exploded = true;
            m.die_from_script()?;
        }
        Ok(())
    }
    /// 15h 和频道死亡通知分属不同连接，主体未退出时允许登记尚未到达的爆炸。
    pub(super) fn receive_rebirth_blast(
        &mut self,
        sender: u16,
        p: &StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<bool> {
        if p.index != 30523 || !self.accepts_stationary(sender, p) || !p.direction.horizontal() {
            return Ok(false);
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            Some(m.identity()) == p.owner
                && m.master() == Some(sender)
                && !(m.acknowledged && m.death_ready())
        }) else {
            return Ok(false);
        };
        let Some((power, point)) = m.rebirth_explosion() else {
            return Ok(false);
        };
        if p.parameter != power
            || p.position.map(i32::from) != point
            || m.rebirth.as_ref().unwrap().exploded
        {
            return Ok(false);
        }
        m.install_stationary(p, m.data.attack_motion.stationary[&30523].clone(), now)?;
        // 同一爆点下各怪物可能分属不同控制席，15h 早于本地附层末帧时也要触发本席范围结算。
        if m.info.monster_index == 1038 && m.state == State::Custom(1) {
            m.rebirth.as_mut().unwrap().ignite = true;
        }
        m.rebirth.as_mut().unwrap().exploded = true;
        Ok(true)
    }

    /// 8229E0 的进招请求由控制席交付一次。823530、823630 仅非地图且 +37C 为空时重算能力。
    pub(super) fn resolve_rebirth_summons(
        &mut self,
        pvf: &Archive,
        map: &CNRDMap,
        player: &mut PlayerCharacter,
        now: i32,
    ) -> Result<()> {
        let local = self.local_actor();
        for m in &mut self.monsters {
            if let Some(s) = m.rebirth.as_mut()
                && std::mem::take(&mut s.pending)
                && m.master() == Some(local)
                && !m.acknowledged
                && m.summon_rebirth_children(map)?
                && m.info.monster_index == 1042
            {
                m.install_bishop_aura();
            }
            if !matches!(m.info.monster_index, 1040 | 1041)
                || m.hp <= 0
                || m.acknowledged
                || m.is_map_monster()
                || m.source().is_some()
                || m.rebirth.as_ref().unwrap().weakened
            {
                continue;
            }
            let p = m.data.rebirth.as_ref().unwrap();
            let col = 2 * p.children.len() + if m.info.monster_index == 1040 { 2 } else { 4 };
            let old_level = m.info.monster_level;
            let adjusted = i32::from(old_level) - p.values[col];
            let level = u8::try_from(if adjusted < 0 { 1 } else { adjusted })?;
            let previous = m.max_hp();
            let s = m.summon.as_ref().unwrap();
            let growth = summon::Growth {
                inherited: s.inherited,
                rates: self.summons.growth_rates,
                level: s.row.parameters.map_or(0, |v| v.skill_level),
            };
            let mob = Doc::parse(&pvf.read("monster/zealotrebirth/rebirthgbl.mob")?)?;
            let mut info = m.info.clone();
            info.monster_level = level;
            let mut data = Template::load_with_abilities(
                pvf,
                &self.monster_resources.paths,
                &info,
                &self.tables,
                &self.monster_resources,
                Origin::Summon(growth, self.monster_difficulty),
                Some(&mob),
            )?;
            data.attacker.final_damage_multiplier = m.data.attacker.final_damage_multiplier;
            m.data = Arc::new(data);
            m.info = info;
            let new_max = m.max_hp();
            m.hp = (m.hp
                + if level < old_level {
                    0
                } else {
                    new_max - previous
                })
            .min(new_max);
            let s = m.rebirth.as_mut().unwrap();
            s.weakened = true;
            s.emission = Some(player.particles.emitter(now));
            m.native.sounds.push("POWER_DOWN");
            self.summons
                .power_down_notices
                .push(m.display().name.clone());
            m.refresh_instance_clip();
            if let Some(speed) = m.motion_speed(m.state) {
                m.animation.change_speed(speed, now)?;
            }
        }
        Ok(())
    }
}
