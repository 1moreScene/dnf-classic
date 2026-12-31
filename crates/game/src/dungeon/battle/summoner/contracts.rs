//! 83BD40、7F3DC0。契约火球、精灵王波动与两种 48012 的原始创建数据。
use crate::global::animation::GetAnimationFrameIndex;
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetLevelData, GetSkill};
use super::super::*;
use super::{ELEMENTAL_KING, KING_SKILL, SkillData, WAVE_INTERVAL};
use dnf_protocol::peer::{StationaryObjectPacket, WarningData};

/// 83BE7E、7F3ECE、7F3FFB、7F4185 的 +37C 来源快照。与 16h 交付时确定的攻击冷却分开。
#[derive(Clone, Copy)]
pub(in crate::dungeon::battle) struct ContractAttack {
    levels: [i32; 3],
    interval: u16,
}

impl Monster {
    /// 发射前按当前装备重读召唤人。902 的 83BEBA 直接调用 562690，904 用 4D9B00 的 13 分支。
    pub fn refresh_contract_attack<'a>(
        &mut self,
        owners: impl Iterator<Item = &'a PlayerCharacter>,
    ) {
        let id = match self.info.monster_index {
            902 => crate::jobs::constants::mage::SUMMON_LUIS,
            ELEMENTAL_KING => KING_SKILL,
            _ => return,
        };
        if self.data.summon_skill.is_none() {
            return;
        }
        let Some(s) = self.summon.as_mut() else {
            return;
        };
        let Some(owner) = s.source else { return };
        let Some(p) = owners
            .into_iter()
            .find(|p| p.runtime.network_identity == Some(owner))
        else {
            return;
        };
        let Some(skill) = GetSkill(&p.runtime.skills, id) else {
            return;
        };
        let mut modifier = &p.skill_environment.modifier;
        s.attack = Some(if id == KING_SKILL {
            ContractAttack {
                levels: std::array::from_fn(|i| {
                    GetAttackBonusRate(skill, 10 + i as i32, Some(&mut modifier))
                }),
                interval: GetIntData(skill, WAVE_INTERVAL, Some(&mut modifier)) as u16,
            }
        } else {
            ContractAttack {
                levels: [
                    GetLevelData(skill, 10, skill.level, Some(&mut modifier)),
                    0,
                    0,
                ],
                interval: 0,
            }
        });
    }

    /// 05 和 15 可以连续抵达。已交付而当前帧尚未更新时保留工厂首次读取的参数。
    fn contract_attack(&self) -> Option<ContractAttack> {
        let skill = self.data.summon_skill.as_ref()?;
        Some(
            self.summon
                .as_ref()
                .and_then(|s| s.attack)
                .unwrap_or_else(|| skill.initial_attack()),
        )
    }
}

impl SkillData {
    /// 工厂首次读取的 L10、L11、L12 和 S9，只作为尚未换装的初值。
    fn initial_attack(&self) -> ContractAttack {
        ContractAttack {
            levels: [self.columns[6], self.columns[7], self.columns[8]],
            interval: self.wave_interval,
        }
    }

    /// 83BDED 读取路易丝 MOB 的第一个整数作为火球工厂参数。
    pub(in crate::dungeon::battle) fn fire_level(&self) -> i32 {
        self.fire_level
    }

    /// 7F3F41、7F3F56 连写浮点伤害加成、无符号短间隔。其余三枚只写固定伤害。
    pub(in crate::dungeon::battle) fn shot_data(
        &self,
        id: u32,
        attack: Option<ContractAttack>,
    ) -> Vec<u8> {
        if id == 30553 {
            let current = attack.unwrap_or_else(|| self.initial_attack());
            let mut data = ((current.levels[0] - 100) as f32).to_le_bytes().to_vec();
            data.extend(current.interval.to_le_bytes());
            return data;
        }
        self.projectile_damage(id)
            .map_or_else(Vec::new, |v| v.to_le_bytes().to_vec())
    }

    /// 两端共用同一份字段和安装路径，接收方先比较 15h 的完整附加数据。
    pub(in crate::dungeon::battle) fn apply_shot(
        &self,
        o: &mut crate::passive_object::PassiveObject,
        attack: Option<ContractAttack>,
        now: i32,
    ) -> Result<Vec<u8>> {
        let id = o.definition.index;
        let data = self.shot_data(id, attack);
        if let Some(v) = self.projectile_damage(id) {
            o.attack.get_or_insert_default().damage = f32::from(v);
        }
        if id == 30553 {
            let current = attack.unwrap_or_else(|| self.initial_attack());
            o.spike_king_wave(current.levels[0] - 100, current.interval, now)?;
        }
        Ok(data)
    }
}

impl Monster {
    /// 83C3C2 共用一次性开关。主动退出读 M7，死亡读 M8，不能按剩余 HP 推断是哪条路径。
    pub(in crate::dungeon::battle) fn luis_departure_limit(&self) -> Option<usize> {
        if self.state != State::Down || self.info.monster_index != 902 {
            return None;
        }
        let index = usize::from(!self.summon.as_ref()?.exiting);
        Some(self.data.summon_skill.as_ref()?.departure_limit[index])
    }

    /// 7F3E39 由主体触发音效，7F3E8F 则检查 ETC5 第四帧。主体总共四帧，不能用它的帧号发波。
    pub(in crate::dungeon::battle) fn king_attack_layers(
        &mut self,
        now: i32,
        controller: bool,
    ) -> Result<()> {
        let State::Attack(i) = self.state else {
            return Ok(());
        };
        let slot = self.data.skills[i].index;
        if slot == 0 && self.attack_motion.emitted == 0 {
            if controller && self.attached.iter().all(|(layer, _)| layer.layer != 100) {
                let clip = &self.data.attack_motion.extra[&0];
                Self::attach_layer_at_speed(
                    &mut self.attached,
                    clip,
                    100,
                    [0; 2],
                    now,
                    self.animation.speed_percent,
                )?;
            }
            if GetAnimationFrameIndex(&self.animation).is_some_and(|f| f >= 1) {
                self.native.sounds.push("ECHEVERRA_ARM_ATK");
                self.attack_motion.emitted = 1;
            }
        }
        if slot == 1
            && self.attack_motion.emitted == 0
            && self
                .attached
                .iter()
                .any(|(layer, _)| layer.layer == 2 && GetAnimationFrameIndex(&layer.clock).is_some_and(|f| f >= 4))
        {
            Self::attach_layer_at_speed(
                &mut self.attached,
                &self.data.attack_motion.extra[&6],
                1,
                [0; 2],
                now,
                self.animation.speed_percent,
            )?;
            self.attack_motion.emitted = 1;
        }
        Ok(())
    }

    /// 7F4174、7F41CE 的原槽五只发一份激光管理器。4FA927 将方向四展开为当前朝向。
    fn king_laser(&self, id: [u16; 2]) -> Option<StationaryObjectPacket<4>> {
        let State::Attack(i) = self.state else {
            return None;
        };
        if self.info.monster_index != ELEMENTAL_KING
            || self.data.skills[i].index != 5
            || self.attack_motion.emitted != 0
        {
            return None;
        }
        let [x, y, z] = self.position();
        let bonus = self.contract_attack()?.levels[2] - 100;
        Some(StationaryObjectPacket {
            owner: Some(self.identity()),
            identity: id,
            index: 30555,
            position: [x + if self.right { 100 } else { -100 }, y, z + 60].map(|n| n as i16),
            parameter: 0,
            direction: self.right.into(),
            data: (bonus as f32).to_le_bytes(),
        })
    }

    /// 6CFCF0 读取四字节浮点数并更新刚创建的攻击体，不改 MOB 模板。
    fn apply_king_laser(&mut self, p: &StationaryObjectPacket<4>) -> Result<()> {
        let o = self
            .objects
            .instances
            .last_mut()
            .context("missing SpikeKing laser")?;
        o.attack
            .as_mut()
            .context("missing SpikeKing laser ATK")?
            .damage_bonus = f32::from_le_bytes(p.data) as i32;
        self.attack_motion.emitted = 1;
        Ok(())
    }

    /// 7F41F9 只在第三帧及以后发出。没有其他席位时也使用同一身份登记和附加区安装。
    pub(in crate::dungeon::battle) fn launch_king_laser(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        now: i32,
    ) -> Result<()> {
        if GetAnimationFrameIndex(&self.animation).unwrap_or_default() < 3 {
            return Ok(());
        }
        let Some(mut packet) = self.king_laser([0; 2]) else {
            return Ok(());
        };
        let def = self.data.attack_motion.stationary[&30555].clone();
        let (_, identity) = self.bind_stationary(
            player,
            party.summons,
            party.seat,
            now,
            def,
            packet.position.map(i32::from),
            packet.direction,
            0,
        )?;
        packet.identity = identity;
        self.apply_king_laser(&packet)?;
        if !party.others.is_empty() {
            party.summons.created.push(packet.message());
        }
        Ok(())
    }

    /// 83C32C 冰针在入态时瞄准，83BE42 冰柱在第三帧复查目标。7F3FC7 的雷列以自身为原点。
    pub(in crate::dungeon::battle) fn contract_warnings(&mut self) {
        let State::Attack(i) = self.state else { return };
        if self.attack_motion.emitted != 0 {
            return;
        }
        let Some(s) = &self.data.summon_skill else {
            return;
        };
        let slot = self.data.skills[i].index;
        let frame = GetAnimationFrameIndex(&self.animation).unwrap_or_default();
        match (self.info.monster_index, slot) {
            (902, 1 | 3) if slot == 1 || frame >= 3 => {
                let Some(c) = self
                    .vapor
                    .scene
                    .iter()
                    .find(|c| Some(c.key) == self.control.target && c.alive)
                else {
                    return;
                };
                let [x, y, _] = c.position;
                self.native.lotus.push(WarningData {
                    index: if slot == 1 { 30364 } else { 30554 },
                    level: if slot == 1 { 0 } else { 100 },
                    position: [x as i16, y as i16, 0],
                    direction: 4,
                    speed: if slot == 1 && self.low_health_condition() {
                        130
                    } else {
                        100
                    },
                });
                self.attack_motion.emitted = 1;
            }
            (ELEMENTAL_KING, 2) if frame >= 3 => {
                let [origin, y, _] = self.position();
                let [first, delta, level] = s.thunder;
                for ordinal in 0..3 {
                    let dx = first + delta * ordinal;
                    let x = origin + if self.right { dx } else { -dx };
                    self.native.lotus.push(WarningData {
                        index: 30498,
                        level,
                        position: [x as i16, y as i16, 0],
                        direction: self.right as u8,
                        speed: ((10 - ordinal) * 10) as i16,
                    });
                }
                self.attack_motion.emitted = 3;
            }
            _ => {}
        }
    }

    /// 6CADF0 读固定伤害，6C2170 读比例及一个扩展标记。与上位精灵共用延迟生成和 17h。
    pub(in crate::dungeon::battle) fn contract_warning_data(&self, index: u16) -> Option<Vec<u8>> {
        let cols = self.contract_attack()?.levels;
        match (self.info.monster_index, index) {
            (902, 30554) => Some((cols[0] as u16).to_le_bytes().to_vec()),
            (ELEMENTAL_KING, 30498) => {
                let mut data = ((cols[1] - 100) as f32).to_le_bytes().to_vec();
                data.push(0);
                Some(data)
            }
            _ => None,
        }
    }

    /// 4FAB37 外层方向取施法者，内层方向四由实际预警物件继承。
    pub(in crate::dungeon::battle) fn contract_marker(
        &self,
        id: [u16; 2],
        d: WarningData,
    ) -> StationaryObjectPacket<24> {
        StationaryObjectPacket {
            direction: self.right.into(),
            parameter: if d.index == 30554 { 2 } else { 1 },
            ..zealot::lotus_warning(self.identity(), id, d)
        }
    }

    /// 每次攻击分开计数。雷列可以因地图边缘漏掉末段，已经消费的序号不能回放。
    pub(in crate::dungeon::battle) fn receive_contract_marker(
        &mut self,
        pvf: &Archive,
        id: [u16; 2],
        target: [i32; 2],
        body: &[u8],
        map: &CNRDMap,
        now: i32,
    ) -> Result<bool> {
        let State::Attack(i) = self.state else {
            return Ok(false);
        };
        if !self.warning_in_bounds(map, target[0], target[1]) {
            return Ok(false);
        }
        let Some(skill) = self.data.summon_skill.as_ref() else {
            return Ok(false);
        };
        let [x, y] = target.map(|n| n as i16);
        let (index, level, speed, direction, ordinal) =
            match (self.info.monster_index, self.data.skills[i].index) {
                (902, 1) if self.attack_motion.emitted == 0 => (
                    30364,
                    0,
                    if self.low_health_condition() {
                        130
                    } else {
                        100
                    },
                    4,
                    0,
                ),
                (902, 3) if self.attack_motion.emitted == 0 => (30554, 100, 100, 4, 0),
                (ELEMENTAL_KING, 2) => {
                    let [first, delta, level] = skill.thunder;
                    let [origin, row, _] = self.position();
                    let Some(n) = (self.attack_motion.emitted..3).find(|n| {
                        let dx = first + delta * (*n as i32);
                        target == [origin + if self.right { dx } else { -dx }, row]
                    }) else {
                        return Ok(false);
                    };
                    (30498, level, ((10 - n) * 10) as i16, self.right as u8, n)
                }
                _ => return Ok(false),
            };
        let d = WarningData {
            index,
            level,
            position: [x, y, 0],
            direction,
            speed,
        };
        let p = self.contract_marker(id, d);
        let extra = self.contract_warning_data(index).unwrap_or_default();
        let msg = if extra.is_empty() {
            p.message()
        } else {
            p.message_with_additional_data(&d.with_additional_data(None, &extra))
        };
        if msg.body != body {
            return Ok(false);
        }
        self.objects
            .monster_warning_with_data(pvf, self.identity(), &p, extra, true, now)?;
        self.attack_motion.emitted = ordinal + 1;
        Ok(true)
    }
}

impl Battle {
    /// 接收席不等待本地副本进入发射帧，按 05h 的方向、原位置和创建者期望的全包比对。
    pub fn receive_king_laser(
        &mut self,
        sender: u16,
        p: &StationaryObjectPacket<4>,
        now: i32,
    ) -> Result<bool> {
        if !self.accepts_stationary(sender, p) {
            return Ok(false);
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            m.master() == Some(sender)
                && Some(m.identity()) == p.owner
                && m.hp > 0
                && !m.acknowledged
        }) else {
            return Ok(false);
        };
        let Some(expected) = m.king_laser(p.identity) else {
            return Ok(false);
        };
        if expected.message().body != p.message().body {
            return Ok(false);
        }
        m.install_stationary(p, m.data.attack_motion.stationary[&30555].clone(), now)?;
        m.apply_king_laser(p)?;
        Ok(true)
    }
}
