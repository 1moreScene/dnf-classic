//! 610710 登记的场地机关。生成者保留 MAP 行号，子物件使用控制席位的实例号。
use dnf_pvf::equipment::change_status as stat;
use crate::global::motion::IsMovablePosCollisionObject;
use crate::global::object::{GetXPos, GetZPos, IsMyControlObject};
use crate::global::status::{IsSetActiveStatus, IsValidActiveStatus};
use super::*;
use dnf_protocol::peer::{ObjectDirection, StationaryObjectPacket, WarningData};

/// 606AB0 给两份声明安装同一张 D916C4 虚表，单轮上限由各自的整数槽三提供。
fn snow_manager(index: u32) -> bool {
    matches!(index, 48046 | 48047)
}

/// 同版工厂分派，不按地图编号、脚本路径或显示名称猜测类型。
pub fn field_object(index: u32) -> bool {
    matches!(index, 1014 | 8107 | 4650..=4652 | 4613)
        || snow_manager(index)
        || movement_field(index)
        || index
            .checked_sub(2000)
            .and_then(fairy::Fairy::from_index)
            .is_some_and(|f| !f.deathmatch())
}

/// MAP 常驻池和风扇需要每轮重投影。海星残液由蛋所属的控制席单独推进。
pub fn movement_field(index: u32) -> bool {
    matches!(index, 269 | 1020) || (index != 1031 && swamp_object(index))
}

/// 60AD68、60ADED 继承 CNSwamp。海星残液在主体结束前也使用 632080。
pub(crate) fn swamp_object(index: u32) -> bool {
    matches!(index, 1008..=1013 | 1031 | 1056 | 1057)
}

#[derive(Default)]
pub(super) struct FieldState {
    last: i32,
    occupied: bool,
    warned: bool,
    notices: u8,
    gems: [i32; 2],
}

/// 一名角色只安装一份 CNSlowAndLowJump。每台风扇单独拥有目标和计时器。
#[derive(Default)]
pub struct FieldContact {
    swamp: Option<(Identity, i32, i32)>,
    next_scan: Option<i32>,
    still: Option<i32>,
    winds: BTreeMap<Identity, i32>,
    needle: Option<i32>,
    vehemos: Option<i32>,
    walking: bool,
}

/// 6BCAC0 和 862FD0 都经 6BCD50 打乱 11h 列表，后者额外排除来源队伍。
pub(crate) fn choose_snow_targets(
    scene: &[Candidate], exclude: Option<i32>, count: usize, seed: &mut u32,
) -> Vec<[i32; 3]> {
    let mut positions: Vec<_> = scene.iter().filter(|c| {
        c.alive && !matches!(c.key, Key::Summon(_))
            && matches!(c.kind, Kind::Character(_) | Kind::Monster(_) | Kind::Apc)
            && exclude.is_none_or(|team| c.team.is_some_and(|other| other != team))
    }).map(|c| c.position).collect();
    for i in 1..positions.len() {
        let other = crate::random::next_15_bits(seed) as usize % (i + 1);
        positions.swap(i, other);
    }
    positions.truncate(count);
    positions
}

impl PassiveObject {
    /// 4FAF50 对 ACT 选中的目标直接登记接触。主动画没有攻击框时，附层不能另走受体判交。
    pub fn map_append_hit_only(&self) -> bool {
        self.map_source_level.is_some() && matches!(self.definition.class, factory::Class::Generic)
            && self.definition.action(self.action).is_some_and(|action| {
                action.program.as_ref().is_some_and(|p| p.declarations().any(|c| matches!(c, Command::AppendHit(_))))
                    && action.clip.as_ref().is_none_or(|clip| clip.frames.iter().all(|f| f.attack_boxes.is_empty()))
            })
    }

    /// 51D914 在目标所在端检查 MAP 机关。61FD66 创建的气体和爆炸仍以 MAP 为直接来源，
    /// +248 均为 4FED50，持有 15h 身份的席位只负责创建和回收，不能代替受体判交。
    pub fn target_controlled_field(&self) -> bool {
        let Some([network, _]) = self.peer_id else { return false };
        if network == dnf_protocol::peer::MAP_OBJECT_NETWORK {
            // DA31CC、DA7F2C、DA0C9C 的 +248 同样为 4FED50。05 和 09 的发送者仍是机关控制席。
            return (!self.definition.map_fallback && matches!(self.definition.index, 1027 | 1032))
                || matches!(self.definition.index, 1014 | 1028 | 1037 | 1041 | 1045 | 1057..=1060 | 8107)
                // 51D914 的地面攻击按基础 ACT 反复清空历史。受击或命中后换动作的机关保留原控制席。
                || (self.attack.is_some() && matches!(self.definition.class, factory::Class::Generic)
                    && self.definition.basic.repeating_attack())
                || matches!(self.kind(), Some(Breakable::MineTrap | Breakable::Spiner));
        }
        // 4AA360 逐级继承地图来源。控制席表内的光环也能再创建只有 ANI、ATK 的攻击物件。
        if self.map_source_level.is_some() && matches!(self.definition.class,
            factory::Class::Generic | factory::Class::CNFallingStone(_) | factory::Class::CNFallingStoneSpark(..))
        {
            return self.attack.is_some() && !self.map_append_hit_only();
        }
        let direct = self.oil.field
            || matches!(self.master, Some(Key::Passive(None, _))) && !self.monster_object_child();
        // D4FFAC、D52734 的 +248 均为 4FED50。地火可以直接来自 MAP，也可由同一机关的火弹创建。
        if matches!(self.definition.class, factory::Class::CNFireMissile(..) | factory::Class::EarthFire(_)) {
            return direct || self.map_source_level.is_some();
        }
        direct
            && matches!(self.definition.class, factory::Class::DangerousGas { .. } | factory::Class::FireExplosion(_)
                | factory::Class::EntangleVine(_) | factory::Class::DroppingRock(_)
                | factory::Class::SweepingLegOfLotus(_))
    }

    /// 4BF9E0 发出的 0Eh 保留机关本身，不把借给子对象网络号的角色当作异常来源。
    pub fn field_status_source(&self, status: u8) -> Option<crate::character::active_status::ActiveStatusSource> {
        use crate::character::active_status::ActiveStatusSource;
        let id = self.peer_id?;
        if id[0] != dnf_protocol::peer::MAP_OBJECT_NETWORK && self.map_source_level.is_none() {
            return None;
        }
        let slot = |s: &crate::attack::AttackActiveStatus| !s.is_empty() && s.status == i32::from(status);
        let mut source = ActiveStatusSource { identity: Some(id), ..Default::default() };
        if self.attack.as_ref().is_some_and(|a| a.active_status.iter().any(slot)) {
            return Some(source);
        }
        // ACT 可在同一行为中先请求异常再换动作，按该实例装载的行为表复核。
        if std::iter::once(&self.definition.basic)
            .chain(self.definition.actions.iter().flatten())
            .filter_map(|a| a.program.as_ref())
            .flat_map(Program::declarations)
            .any(|c| matches!(c, Command::ActiveStatus(s) if slot(s)))
        {
            source.level = self.map_source_level.unwrap_or(self.level);
            return Some(source);
        }
        None
    }

    /// 629270、632950 在框相交后改用受体持有的计时表，重叠物件不能各自命中一次。
    pub fn field_timer(&self) -> Option<fn(&mut FieldContact, i32) -> bool> {
        match self.definition.index {
            1014 => Some(FieldContact::needle_contact),
            1057 => Some(FieldContact::vehemos_contact),
            _ => None,
        }
    }

    /// 632710 在主体结束时撤掉足迹并切槽 2，消失动作结束后由控制端发移除。
    pub(in crate::passive_object) fn finish_pool_motion(&mut self, now: i32) -> Result<()> {
        if self.kind() == Some(Breakable::StarFishEggRequid) {
            if !self.stage.damaged {
                self.stage.damaged = true;
                self.width = Some([0, 0]);
                self.stop_object_loop();
                self.switch_map_motion(Some(2), now)?;
            } else if !self.remote {
                self.destroy()?;
            }
        }
        Ok(())
    }
    /// 4FB700 查机关自身队伍。4AC159 无父碰撞对象初始为 200，不取房主或控制角色的阵营。
    pub fn attacks_field_target(&self, team: u16) -> bool {
        self.device_attack()
            && self.attack.as_ref().is_some_and(|a| {
                if self.team.unwrap_or(200) == i32::from(team) {
                    a.attack_friend
                } else {
                    a.attack_enemy
                }
            })
    }

    /// 634E90 先安装两颗宝石，风扇首次发现角色时才安装轴和叶片。
    pub(super) fn start_field(&mut self, now: i32) -> Result<()> {
        self.stage.field.last = now;
        let data = &self.definition.document.int_data;
        match self.definition.index {
            269 | 1020 => {
                ensure!(data.len() >= 4, "missing wind shaker settings");
                self.stage.field.gems = [data[0]; 2];
                self.motion.right = data[3] == 0;
                self.team = Some(100);
                self.attach_slots(now, &[(2, 4), (3, 3)])?;
            }
            index if swamp_object(index) => {
                ensure!(data.len() >= 9, "missing swamp status");
                self.team = Some(100);
                self.start_object_loop("SWAMP_BUBBLE_LOOP");
            }
            1014 => self.team = Some(100),
            2950..=2959 => {
                let slots = match self.definition.index {
                    2950 => 13,
                    2957 => 17,
                    _ => 14,
                };
                ensure!(
                    data.len() >= slots && data[7] > 0,
                    "invalid deathmatch fairy"
                );
            }
            index if snow_manager(index) => {
                ensure!(data.len() >= 4, "missing snowfall settings");
                // 606AF4 → 6BC8F0 清除碰撞销毁和边界限制，管理者自身没有动作。
                self.vanish_on_collision = false;
                self.bounded = false;
            }
            4650..=4652 => {
                ensure!(
                    data.len() >= 3 && data[1] > 0 && data[1] as usize <= data.len() - 2,
                    "invalid deathmatch generator"
                );
                self.random.seed = crate::character::damage::system_milliseconds();
            }
            _ => {}
        }
        Ok(())
    }

    /// 6352C0 以接触点和主体朝向判定宝石，两个耐久独立，不销毁风扇底座。
    pub(in crate::passive_object) fn wind_damage(
        &mut self,
        amount: i32,
        [x, y, z]: [i32; 3],
        now: i32,
    ) -> Result<bool> {
        if self.kind() != Some(Breakable::WindShaker) {
            return Ok(false);
        }
        let side = usize::from((x >= GetXPos(self)) == self.motion.right);
        let hp = &mut self.stage.field.gems[side];
        if *hp <= 0 || amount <= 0 {
            return Ok(true);
        }
        *hp = hp.saturating_sub(amount);
        if *hp <= 0 {
            let layer = 4 - side as i32;
            AttachedAnimation::removeLayerAnimation(&mut self.attached, layer);
            self.attach_slots(now, &[(4 + side, layer)])?;
            if let Some(p) = &self.definition.document.destroy_particle {
                self.outputs.push((
                    self.id,
                    [x, y + 1, z + 50],
                    self.motion.right,
                    Command::Particle(relative(&self.definition.owner, p)?, [0; 3]),
                ));
            }
            self.class_sound("CRYSTAL_BREAK");
            if self.stage.field.gems.iter().all(|n| *n <= 0) {
                self.damage_box_enabled = false;
                self.set_wind(false, now)?;
            }
        }
        Ok(true)
    }

    /// 634F90、635010 分别挂接和卸下运转中的动作、循环声。
    fn set_wind(&mut self, on: bool, now: i32) -> Result<()> {
        if self.stage.device.active == on {
            return Ok(());
        }
        self.stage.device.active = on;
        if on {
            self.attach_slots(now, &[(0, 1), (1, 100)])?;
            self.start_object_loop("FAN_ROTATE_LOOP");
            self.start_object_loop("FAN_WIND_BLOW_LOOP");
        } else {
            self.attached.retain(|a| !matches!(a.layer, 1 | 100));
            self.stop_object_loop();
            self.stage.device.targets.clear();
        }
        Ok(())
    }

    /// 634DE0、635730 每次重建受风角色，两个方向均使用相同的纵深范围。
    fn wind_scan(&mut self, now: i32) -> Result<()> {
        if !self.damage_box_enabled || now.wrapping_sub(self.stage.field.last) <= 250 {
            return Ok(());
        }
        self.stage.field.last = now;
        let [x, y, _] = self.position();
        let targets = &mut self.stage.device.targets;
        targets.clear();
        targets.extend(
            self.scene
                .iter()
                .filter(|c| {
                    c.alive
                        && matches!(c.kind, Kind::Character(_) | Kind::Apc)
                        && !matches!(c.key, Key::Summon(_))
                        && (y - 30..=y + 70).contains(&c.position[1])
                        && if self.motion.right {
                            c.position[0] > x
                        } else {
                            c.position[0] < x
                        }
                })
                .filter_map(|c| c.network),
        );
        let on = !targets.is_empty();
        self.set_wind(on, now)
    }

    /// 638F00 预告由状态二分发，6390EF 生成通知用 OBJ 字符串第三槽。
    pub(in crate::passive_object) fn dm_notice(&mut self, slot: usize) -> bool {
        if !matches!(self.definition.index, 4650..=4652) {
            return false;
        }
        let strings = &self.definition.document.string_data;
        if strings.len() > slot {
            self.stage.field.notices |= 1 << slot;
            if slot == 0
                && let Some(tag) = strings.get(1)
            {
                let tag = tag.clone();
                self.class_sound(&tag);
            }
        }
        true
    }

    /// 一帧可能同时经过预告和生成时刻。按脚本槽序交付一次。
    pub fn take_field_notice(&mut self) -> Option<&str> {
        let flags = &mut self.stage.field.notices;
        if *flags == 0 {
            return None;
        }
        let slot = flags.trailing_zeros() as usize;
        *flags &= *flags - 1;
        self.definition
            .document
            .string_data
            .get(slot)
            .map(String::as_str)
    }

    /// 638EB0、639140 统一按脚本恢复候选列表，收包和控制端使用同一份取值范围。
    fn fairy_choices(&self) -> Result<Vec<u32>> {
        let data = &self.definition.document.int_data;
        let id = self.definition.index;
        Ok(match id {
            4613 => (20..=26)
                .flat_map(|n| [0, 1, 2, 10, 11, 12].map(|s| n * 100 + s))
                .collect(),
            4650..=4652 => data[2..2 + data[1] as usize]
                .iter()
                .map(|&id| id as u32)
                .collect(),
            _ => vec![id.checked_sub(2000).context("invalid fairy factory")?],
        })
    }

    /// 638D30 和 638E00 在子对象离场时重新计时。场上存活者阻止下一次创建。
    pub(super) fn update_field(&mut self, actor: &ObjectWorld, now: i32, room_clear: bool) -> Result<()> {
        if self.kind() == Some(Breakable::WindShaker) {
            return self.wind_scan(now);
        }
        if self.remote || swamp_object(self.definition.index) || matches!(self.definition.index, 1014 | 8107) {
            return Ok(());
        }
        if snow_manager(self.definition.index) {
            return self.snowfall(now, room_clear);
        }
        if self.stage.field.occupied {
            let parent = Some(self.candidate().key);
            if !actor
                .instances
                .iter()
                .any(|o| !o.dead && o.master == parent && o.fairy().is_some())
            {
                self.stage.field.occupied = false;
                self.stage.field.last = now;
            }
            return Ok(());
        }
        let elapsed = now.wrapping_sub(self.stage.field.last);
        let delay = *self
            .definition
            .document
            .int_data
            .first()
            .context("missing fairy period")?;
        let dm = matches!(self.definition.index, 4650..=4652);
        let first = self.stage.hits == 0;
        let immediate = dm
            && first
            && self
                .definition
                .document
                .int_data
                .get(2 + self.definition.document.int_data[1] as usize)
                .is_some_and(|&n| n != 0);
        if dm && !self.stage.field.warned && (0..=5000).contains(&(delay - elapsed)) {
            self.device_state(2, vec![], now)?;
            self.stage.field.warned = true;
        }
        if elapsed < delay && !immediate {
            return Ok(());
        }
        let choices = self.fairy_choices()?;
        let i = if self.definition.index == 4613 {
            crate::character::damage::system_milliseconds() as usize % choices.len()
        } else if dm && !first {
            crate::random::next_15_bits(&mut self.random.seed) as usize % choices.len()
        } else {
            0
        };
        let mut pos = self.position();
        if dm {
            pos[2] += 53;
            self.dm_notice(2);
        }
        self.map_child(choices[i], 0, pos, String::new(), self.motion.right.into());
        self.stage.field.occupied = true;
        self.stage.field.warned = false;
        self.stage.hits += 1;
        Ok(())
    }

    /// 6BCCC0、6BCC20 只取在场活动对象，每轮无放回抽取，预警和落雪使用原两次创建。
    fn snowfall(&mut self, now: i32, room_clear: bool) -> Result<()> {
        let data = &self.definition.document.int_data;
        if now.wrapping_sub(self.stage.field.last) <= data[0] {
            return Ok(());
        }
        self.stage.field.last = now;
        // 6BCD09…6BCD3C 先抽取，再检查累计数与世界 +12C。清场也重置本轮计时。
        let roll = crate::random::next_time_random(
            None,
            &mut self.random,
            &mut crate::character::damage::system_milliseconds,
        ) % 10000;
        if roll as i32 >= data[1] || self.stage.hits >= data[2] || room_clear {
            return Ok(());
        }
        let positions = choose_snow_targets(&self.scene, None, data[3].max(0) as usize, &mut self.random.seed);
        for [x, y, _] in positions {
            self.drop_snow([x, y, 400]);
            self.stage.hits += 1;
        }
        Ok(())
    }

    /// 6BCC1C 为选中的活动对象提交一次预警，子物件由同一条 15 创建。
    pub(crate) fn drop_snow(&mut self, pos: [i32; 3]) {
        let request = self.snow_request(pos);
        self.outputs.push((
            self.id,
            self.position(),
            self.motion.right,
            Command::Create(request),
        ));
    }

    /// 6BCC30 四项分别为标记偏移、速度、类型。48045 直接以 Z=400 下落。
    fn snow_request(&self, pos: [i32; 3]) -> crate::action::Create {
        let mut c = self.map_request(48045, 0, pos, String::new(), ObjectDirection::Neutral);
        let params = [0, 0, 90, 2];
        c.warning = Some(params);
        c.warning_parameters = Some(params.map(crate::action::Number::Fixed));
        c
    }
}

impl ObjectWorld {
    /// 638D30、638E00 在吸收当帧唤醒父对象，不把下一帧的间隔算进等待时间。
    pub fn fairy_removed(&mut self, child: &PassiveObject, now: i32) {
        if !child.dead || child.fairy().is_none() {
            return;
        }
        if let Some(o) = self
            .instances
            .iter_mut()
            .find(|o| o.stage.field.occupied && child.master == Some(o.candidate().key))
        {
            o.stage.field.occupied = false;
            o.stage.field.last = now;
        }
    }

    /// 15 的发送席、MAP 身份、模板、位置、方向和在场子实例均须匹配。
    pub fn receive_factory_child(
        &mut self,
        pvf: &Archive,
        p: &StationaryObjectPacket<0>,
        actor: &mut Self,
        now: i32,
    ) -> Result<Option<bool>> {
        if let Some(ok) = self.receive_sweep(pvf, p, actor, now)? {
            return Ok(Some(ok));
        }
        let Some(o) = self.instances.iter_mut().find(|o| {
            o.remote
                && !o.dead
                && o.peer_id == p.owner
                && (o.kind() == Some(Breakable::MinePressure)
                    || field_object(o.definition.index) && (4000..=4652).contains(&o.definition.index))
        }) else {
            return Ok(None);
        };
        // 60D674 只在本轮已报警的压力雷上创建一次。4FA927 把方向 4 解析为父物件朝向，
        // 接收席沿用发送席的直接父对象与队伍，不把管理 15h 编号的角色作为攻击来源。
        if let factory::Class::Mine(None, child, level) = &o.definition.class {
            if !actor.remote || !o.stage.device.active || o.stage.mechanism.started
                || p.identity[1] == u16::MAX || p.index as u32 != child.index || p.parameter != *level
                || p.position.map(i32::from) != o.position() || p.direction != o.motion.right.into()
                || actor.instances.iter().any(|c| c.peer_id == Some(p.identity))
            {
                return Ok(Some(false));
            }
            o.device_child(child, *level, o.position(), o.motion.right, None)
                .install(actor, Some(p.identity), true, now)?;
            o.stage.mechanism.started = true;
            return Ok(Some(true));
        }
        let dm = matches!(o.definition.index, 4650..=4652);
        let mut pos = o.position();
        if dm {
            pos[2] += 53;
        }
        let choices = o.fairy_choices()?;
        if !actor.remote
            || p.position.map(i32::from) != pos
            || p.direction != o.motion.right.into()
            || p.parameter != 0
            || !choices.contains(&u32::from(p.index))
            || (dm && o.stage.hits == 0 && u32::from(p.index) != choices[0])
            || actor
                .instances
                .iter()
                .any(|c| !c.dead && c.master == Some(o.candidate().key) && c.fairy().is_some())
        {
            return Ok(Some(false));
        }
        let mut request = o.map_request(p.index.into(), 0, pos, String::new(), p.direction);
        request.controller = Some(p.identity);
        let n = actor.expected_children.len();
        actor.expected_children.push((p.owner.unwrap(), request));
        let result = actor.receive_child(pvf, p, now);
        actor.expected_children.truncate(n);
        let accepted = result?;
        if accepted {
            o.stage.hits += 1;
            o.dm_notice(2);
        }
        Ok(Some(accepted))
    }

    /// 落雪由房主选点。接收方只放行有原 MAP 宿主和匹配三轴预警资料的对象。
    pub fn receive_snow_warning(
        &self,
        pvf: &Archive,
        p: &StationaryObjectPacket<24>,
        actor: &mut Self,
        now: i32,
    ) -> Result<bool> {
        let Some(o) = self
            .instances
            .iter()
            .find(|o| o.remote && !o.dead && o.peer_id == p.owner && snow_manager(o.definition.index))
        else {
            return Ok(false);
        };
        let data = WarningData::header(&p.data)?;
        if data.position != [p.position[0], p.position[1], 400]
            || data.index != 48045
            || data.level != 0
            || data.speed != 90
            || data.direction != 4
            || p.parameter != 2
            || p.position[2] != 0
            || p.index != 48012
            || p.direction != o.motion.right.into()
        {
            return Ok(false);
        }
        let mut c = o.snow_request(data.position.map(i32::from));
        c.controller = Some(p.identity);
        let n = actor.expected_children.len();
        actor.expected_children.push((p.owner.unwrap(), c));
        let result = actor.receive_act_warning(pvf, p, now);
        actor.expected_children.truncate(n);
        result
    }
}

impl FieldContact {
    /// 6291A0 与 632880 均为严格超过间隔后重开，首次相交即占用，不依赖是否 STUCK。
    fn claim(last: &mut Option<i32>, now: i32, interval: i32) -> bool {
        if last.is_some_and(|t| now.wrapping_sub(t) <= interval) {
            return false;
        }
        *last = Some(now);
        true
    }

    /// 6291A0 的地刺共享一张受体表。
    pub fn needle_contact(&mut self, now: i32) -> bool {
        Self::claim(&mut self.needle, now, 2000)
    }

    /// 632880 的 10DD1C0 与减速表 10DD1B0 分离。离开沼泽不撤销三秒间隔。
    fn vehemos_contact(&mut self, now: i32) -> bool {
        Self::claim(&mut self.vehemos, now, 3000)
    }

    /// 632080 由首个沼泽扫描全场。同一受体跨过相邻池子时保留原挂接和静止计时。
    pub(crate) fn scan_swamp(
        &mut self,
        world: &ObjectWorld,
        foot: crate::world::CollisionFootprint,
        active: bool,
        now: i32,
    ) {
        self.scan_swamp_filtered(world, foot, active, now, |_| true);
    }

    /// 6322FC 经各池子的 +3CC 检查受体，不能对全场统一排除一个怪物类别。
    pub(crate) fn scan_swamp_filtered(
        &mut self,
        world: &ObjectWorld,
        foot: crate::world::CollisionFootprint,
        active: bool,
        now: i32,
        admits: impl Fn(u32) -> bool,
    ) {
        if !active || self.next_scan.is_none_or(|t| now.wrapping_sub(t) >= 0) {
            self.next_scan = Some(now.wrapping_add(50));
            let pool = world.instances.iter().find(|o| {
                active
                    && foot.position[2] >= 0
                    && !o.dead
                    && swamp_object(o.definition.index)
                    && (o.definition.index != 1031 || !o.stage.damaged)
                    && admits(o.definition.index)
                    && o.footprint().overlaps(&foot)
            });
            if pool.is_none() {
                self.swamp = None;
                self.still = None;
            } else if self.swamp.is_none()
                && let Some(o) = pool
            {
                let d = &o.definition.document.int_data;
                self.swamp = Some((o.local_identity(), d[7], d[8]));
            }
        }
    }

    /// 631850 给角色同一份 CNSlowAndLowJump，6319E4 以 6Fh 挂接，离池时随接触记录撤销。
    pub fn status_changes(&self) -> &'static [dnf_pvf::equipment::ChangeStatus] {
        if self.swamp.is_none() {
            return &[];
        }
        const { &[
            crate::global::status::CreateChangeStatus(stat::MOVE_SPEED, true, -40.),
            crate::global::status::CreateChangeStatus(stat::JUMP_POWER, true, -40.),
        ] }
    }

    /// 631850 先写移动与跳跃两项百分比，只有 211 类型再各乘 0.5。
    pub(crate) fn swamp_changes(
        &self,
        monster: bool,
    ) -> impl Iterator<Item = dnf_pvf::equipment::ChangeStatus> {
        self.status_changes().iter().cloned().map(move |mut change| {
            if monster {
                change.value *= 0.5;
            }
            change
        })
    }

    /// 631A50 按实例计静止时长。先检查上一段计时，再按本帧方向开始或撤销下一段。
    pub(crate) fn swamp_request(
        &mut self,
        moving: bool,
        controlling: bool,
        z: i32,
        now: i32,
    ) -> Option<(Identity, i32, i32)> {
        let (id, status, level) = self.swamp?;
        if status < 0 || !controlling {
            return None;
        }
        let due = self.still.is_some_and(|t| now.wrapping_sub(t) > 1000);
        if moving {
            self.still = None;
        } else if due || self.still.is_none() {
            self.still = Some(now);
        }
        (due && z == 0).then_some((id, status, level))
    }

    /// 632080 用一份角色记录检查所有池子的并集。离开时投影自动撤掉两项变化。
    pub fn advance(
        &mut self,
        world: &ObjectWorld,
        actor: &mut crate::character::runtime::CharacterRuntime,
        map: &crate::world::CNRDMap,
        changes: &mut Vec<dnf_pvf::equipment::ChangeStatus>,
        eligible: bool,
        now: i32,
    ) -> Result<()> {
        use crate::character::{
            active_status::{ActiveStatus, ActiveStatusSource},
            runtime_resources::ActionOutput,
        };
        let active = eligible && !actor.hp.dead;
        self.scan_swamp(world, actor.collision_footprint(), active, now);
        let walking =
            self.swamp.is_some() && actor.movement.directions != [MovementDirection::Stopped; 2];
        if walking != self.walking {
            self.walking = walking;
            actor.resources.outputs.push(if walking {
                ActionOutput::StatusLoop("R_WALK_SWAMP_LOOP".into(), 0x5191)
            } else {
                ActionOutput::StopSoundGroup(0x5191)
            });
        }
        changes.extend(self.swamp_changes(false));
        if let Some((id, status, level)) =
            self.swamp_request(walking, IsMyControlObject(actor), GetZPos(actor), now)
        {
            let kind = ActiveStatus::from_id(status)?;
            if !IsValidActiveStatus(actor, kind) {
                let mut slot = kind.parameters(
                    &actor.resources.statuses.table,
                    level,
                    actor.queue.object_flags,
                );
                slot.probability = 100.;
                IsSetActiveStatus(
                    actor,
                    &slot,
                    ActiveStatusSource {
                        identity: Some(id),
                        ..Default::default()
                    },
                )?;
            }
        }
        // 6358F0 每至少 30 毫秒按实际经过时间移动。5BBF00 用整点通行查询，保留高度和动作。
        let Some(id) = actor.network_identity else {
            return Ok(());
        };
        let fans = || {
            world.instances.iter().filter(|o| {
                active
                    && !o.dead
                    && o.kind() == Some(Breakable::WindShaker)
                    && o.stage.device.targets.contains(&id)
            })
        };
        self.winds
            .retain(|source, _| fans().any(|o| o.local_identity() == *source));
        if IsMyControlObject(actor) {
            for fan in fans() {
                let last = self.winds.entry(fan.local_identity()).or_insert(now);
                let d = &fan.definition.document.int_data;
                let speed = [(d[1] / 100) as f32, (d[2] / 100) as f32];
                let Some([dx, dy]) = crate::physics::wind_step(speed, last, now) else {
                    continue;
                };
                let mut foot = actor.collision_footprint();
                foot.position[0] += if fan.motion.right { dx } else { -dx };
                foot.position[1] += dy;
                if IsMovablePosCollisionObject(map, &foot, actor.floating_height, &[]) {
                    actor.physics.axes[0].position = foot.position[0] as f32;
                    actor.physics.axes[1].position = foot.position[1] as f32;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "field/field_test.rs"]
mod tests;
