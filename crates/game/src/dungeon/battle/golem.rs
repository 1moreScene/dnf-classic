//! 石巨人的 +168、+60C、+194 与 +238。控制端负责请求，附层和属性按实例更新。
use dnf_pvf::equipment::change_status as stat;
use crate::global::animation::{CreateAnimation, GetAnimationFrameIndex, IsEnd, ProcAnimation};
use crate::global::attack::GetAttackType;
use super::*;
use crate::action::Key;
use dnf_protocol::peer::SummonPacket;

/// 807A17 以百分数乘 PTL 的水平速度后按原 x87 路径截断。
pub(super) fn bullet_speed(bullet: &Projectile, percent: u32) -> i32 {
    (f64::from(bullet.speed()[0]) * f64::from(percent) * f64::from(0.01f32)) as i32
}

pub(super) struct Parameters {
    pub(super) ints: Vec<i32>,
    layer: Option<Motion>,
    debris: Option<Arc<crate::particle_scene::GraphicSource>>,
    pub(super) dash: Option<AttackInfo>,
}

#[derive(Default)]
pub(super) struct Instance {
    pub(super) replaced: bool,
    pub(super) received: bool,
    pub(super) focus: Option<Key>,
    pieces: Vec<([i32; 3], i32)>,
    tracks: Vec<(usize, CNRDAnimation)>,
    terminal: bool,
    next_check: i32,
    next_reset: i32,
    next_shake: i32,
    turn: i32,
    direction: [i32; 2],
    origin: [i32; 3],
    distance: i32,
    last_sound: Option<usize>,
    /// 80669E…8066B0 把 +3008 初始化为零，和受击、准备层的标志分开。
    pending_speech: bool,
}

/// 804FD0 排除原灵魂，8050C0、8051D0 各自使用第二套登记号。
pub(super) fn spirit(id: u16) -> bool {
    matches!(id, 77 | 61140)
}

/// 803780、803DB0、803E40、805B90 比较被移除者的登记号，不查询配对指针或剩余人数。
pub(super) fn soul_for(master: u16, id: u16) -> Option<u16> {
    match (master, id) {
        (50094, 31..=35 | 75 | 76 | 78 | 50008) => Some(77),
        (56109, 61123 | 61124) => Some(61140),
        _ => None,
    }
}

impl Parameters {
    /// 804540、804270、8062E5、806870 等通过 +1D8 读取各自 MOB，保留原 ETC 下标。
    pub(super) fn load(
        pvf: &Archive,
        id: u16,
        level: i32,
        mob: &Doc,
        path: &str,
        motion: impl Fn(&str, usize) -> Result<Option<Motion>>,
        custom: &mut BTreeMap<usize, Motion>,
    ) -> Result<Option<Arc<Self>>> {
        let count = match id {
            31..=35 | 50008 | 61123 | 61124 => 1,
            75 => 8,
            76 | 78 => 7,
            77 | 61140 => 5,
            3001 => 9,
            _ => return Ok(None),
        };
        let row = mob.field("[int data]")?;
        let ints = (0..count)
            .map(|i| row.integer(i))
            .collect::<Result<Vec<_>>>()?;
        let mut dash = None;
        if spirit(id) {
            custom.insert(
                0,
                motion("[etc motion]", 0)?.context("missing spirit dash")?,
            );
            let file = mob
                .resource(path, "[etc attack info]", 0)?
                .context("missing spirit attack")?;
            dash = Some(AttackInfo::from_monster_script(&pvf.read(&file)?, level)?);
        } else if id == 75 {
            custom.insert(
                0,
                motion("[move motion]", 0)?.context("missing floating movement")?,
            );
        }
        let layer = if matches!(id, 31 | 32 | 34 | 35 | 75 | 50008 | 61124)
            && mob.last("[etc motion]").is_some()
        {
            motion("[etc motion]", 0)?
        } else {
            None
        };
        // 803CB0、80747E、804260 和 80814E 通过 +6F4 或 +6EC 安装碎片 PTL。
        let debris = match id {
            33 | 61123 => Some("Particle/ClayPiece.ptl"),
            34 | 61124 => Some("Particle/BronzePiece.ptl"),
            75 => Some("Particle/BigStonePiece.ptl"),
            76 | 78 => Some("Particle/GreateStonePiece.ptl"),
            _ => None,
        }
        .map(|name| crate::global::particle::CreateParticleCreater(pvf, &relative(path, name)?))
        .transpose()?;
        Ok(Some(Arc::new(Self {
            ints,
            layer,
            dash,
            debris,
        })))
    }
}

impl Monster {
    /// 8066C0 在公共模式更新之后按原跳表切到追击或无目标移动。
    pub(super) fn golem_ai_mode(&mut self, target: bool, now: i32) -> Result<()> {
        self.advance_native_ai_mode_base(target, now)?;
        if matches!(self.info.monster_index, 75 | 76 | 78) {
            return Ok(());
        }
        match (self.native_ai_mode.mode, target) {
            (0, _) => self.initialize_native_ai_mode(now),
            (4 | 5, false) => self.change_native_ai_mode(13, now),
            (4 | 13..=15, true) => self.change_native_ai_mode(5, now),
            _ => Ok(()),
        }
    }

    /// 805740 在锁定对象死亡时只解除本次普拉塔尼的属性变化。
    pub(super) fn clear_platany_focus(&mut self, now: i32) -> Result<()> {
        self.golem.as_mut().unwrap().focus = None;
        self.change_native_ai_mode(13, now)
    }

    /// 804FF6、805CE8 传继承标志一，原始来源为石巨人本身。
    fn soul_packet(&self, index: u16) -> Result<SummonPacket> {
        crate::passive_object::native_summon_packet(
            self.identity(),
            index,
            self.team(),
            self.info.monster_level,
            self.position(),
            self.right,
            self.inheritance(),
            0,
        )
    }

    /// 16 的对象号由控制席分配，其余参数都来自原位替换。来源只可成功登记一次。
    pub(super) fn permits_soul(&self, p: &SummonPacket) -> bool {
        let [row] = p.monsters.as_slice() else {
            return false;
        };
        if self.golem.as_ref().is_none_or(|g| g.replaced) {
            return false;
        }
        let Ok(mut expected) = self.soul_packet(row.index) else {
            return false;
        };
        expected.monsters[0].identity = row.identity;
        *p == expected
    }

    /// 50B870 对有频道行和没有频道行的实例分别提交 42 和 17。
    fn remove_golem(
        &mut self,
        registry: &mut summon::Registry,
        networked: bool,
        now: i32,
    ) -> Result<()> {
        if self.is_map_monster() {
            self.request_act_destroy(now)?;
        } else {
            self.retire_immediately(now)?;
            if networked {
                registry
                    .removed
                    .push(dnf_protocol::peer::DestroyObjectPacket(self.identity()).message());
            }
        }
        Ok(())
    }
}

impl Battle {
    /// 51DB25 广播注销。当场先完成每个来源的 16，之后才交回本体的退场请求。
    pub(super) fn golem_master_removed(
        &mut self,
        pvf: &Archive,
        map: &CNRDMap,
        player: &mut PlayerCharacter,
        id: u16,
        owner: Option<[u16; 2]>,
        scene: &mut crate::particle_scene::ParticleScene,
        now: i32,
    ) -> Result<()> {
        let local = self.local_actor();
        let networked = self.roster.members.iter().flatten().count() > 1;
        let focus = owner.filter(|v| v[0] == 0x111).or_else(|| {
            self.roster
                .members
                .iter()
                .flatten()
                .next()
                .map(|&v| [0x111, v])
        });
        for i in 0..self.monsters.len() {
            let m = &mut self.monsters[i];
            if m.golem.is_none() || !m.active() || m.hp <= 0 || m.acknowledged {
                continue;
            }
            if id == 50094 && m.info.monster_index == 3001 {
                m.request_speech(24, Some(1), false);
                m.golem.as_mut().unwrap().focus = focus.map(Key::Character);
                if m.master() == Some(local) {
                    m.assign_ai_target(focus.map(Key::Character), now, true);
                }
                continue;
            }
            let Some(index) = soul_for(id, m.info.monster_index) else {
                continue;
            };
            // 805BFF…805CAE 在控制席判断之前发射，普通石巨人的 804FD0 没有这个分支。
            if matches!(m.info.monster_index, 75 | 76 | 78)
                && let Some(debris) = &m.data.golem.as_ref().unwrap().debris
            {
                // 450D30 返回 +88，805C24 将 +8C 最大数量翻倍。只复制本次发射参数。
                let mut source = (**debris).clone();
                source.parameters().max_count *= 2;
                scene.emit_graphics(Arc::new(source), m.position(), now);
            }
            m.native.sounds.push("GOLEM_SOUL");
            if m.master() != Some(local) || m.golem.as_ref().unwrap().replaced {
                continue;
            }
            let packet = m.soul_packet(index)?;
            self.summon(pvf, map, player, packet, now)?;
            self.monsters[i].remove_golem(&mut self.summons, networked, now)?;
        }
        Ok(())
    }
}

impl Monster {
    /// 806929 依次压入物防、魔防、攻速和移速，均为百分数。
    pub(super) fn platany_change(&self, kind: i32) -> Option<i32> {
        self.golem.as_ref()?.focus?;
        let ints = &self.data.golem.as_ref()?.ints;
        Some(match kind {
            stat::VITALITY => -ints[1],
            stat::SPIRIT => -ints[2],
            stat::ATTACK_SPEED => ints[3],
            stat::MOVE_SPEED => ints[4],
            _ => return None,
        })
    }

    /// 803890 先处理角色状态 23、24，803CC0、803BC0 再按物理攻击乘单精度常量。
    pub(super) fn monster_damage_percent(&self, attack: &AttackInfo, special: bool) -> i32 {
        let id = self.info.monster_index;
        // 816ED0、808480 与石巨人共用 5067A0 的百分比输出，在伤害计算前截断。
        if self.data.statue.is_some() && self.soldier_sleeping() {
            return crate::numeric::truncate_i32(100. * f64::from(0.01f32));
        }
        // 82CCB0 读取 ATK +17C。与 808480 同为 x87 乘单精度常量再向零截断。
        if self.lord_shield() || (native_rtti::starfish(id) && !attack.blood) {
            return crate::numeric::truncate_i32(100. * f64::from(0.7f32));
        }
        if self.golem.is_none() || matches!(id, 75 | 76 | 78) {
            return self.knight_damage_percent(attack);
        }
        let rate = match (id, GetAttackType(attack)) {
            (33 | 61123, 0) => 0.7f32,
            (32 | 34 | 61124, 0) => 0.6f32,
            _ => 1.,
        };
        crate::numeric::truncate_i32(if special { 150. } else { 100. } * f64::from(rate))
    }

    /// 805830、805EA0、805DB0 使用各自的高度。806480 在魔法攻击下额外请求 [on etc] 第零项。
    pub(super) fn golem_contact(&mut self, attack: &AttackInfo, stuck: bool, now: i32) {
        if spirit(self.info.monster_index) && attack.attack_type == 1 {
            self.request_speech(24, Some(0), false);
        }
        if stuck || self.data.golem.as_ref().is_none_or(|p| p.debris.is_none()) {
            return;
        }
        let offset = match self.info.monster_index {
            75 => match (self.state, GetAnimationFrameIndex(&self.animation)) {
                (State::Attack(_), Some(1..=4)) => 70,
                (State::Attack(_), Some(5)) => 150,
                (State::Attack(_), Some(6)) => 200,
                _ => 230,
            },
            76 | 78 => 65,
            _ if self.armor.is_some() => return,
            _ => 65,
        };
        let [x, y, z] = self.position();
        self.golem
            .as_mut()
            .unwrap()
            .pieces
            .push(([x, y, z + offset], now));
    }

    /// 520160 在房间场景中建立发射器，最后一击也可在本体删除后播完。
    pub(super) fn emit_golem_pieces(&mut self, scene: &mut crate::particle_scene::ParticleScene) {
        let Some(g) = &mut self.golem else { return };
        if g.pieces.is_empty() {
            return;
        }
        if let Some(source) = &self.data.golem.as_ref().unwrap().debris {
            for (pos, at) in g.pieces.drain(..) {
                scene.emit_graphics(source.clone(), pos, at);
            }
        }
    }

    /// 804E40、805930 由角色移动轴读取速度，状态 17 与普通移动分开。
    pub(super) fn golem_sliding(&self) -> bool {
        (spirit(self.info.monster_index) && self.state == State::Custom(0))
            || (self.info.monster_index == 3001
                && matches!(self.state,State::Attack(i) if self.data.skills[i].index==4))
    }

    /// 8048E0、804A20、804C40 的准备层跟随攻击主体，退出攻击由公共层管理器卸载。
    pub(super) fn enter_golem(&mut self, now: i32) -> Result<()> {
        let id = self.info.monster_index;
        let tracks = self
            .attack_body()
            .independent_layers
            .iter()
            .map(|(i, clip)| {
                let mut clock = CreateAnimation(clip.clone(), now)?;
                clock.set_speed(self.animation.speed_percent)?;
                ProcAnimation(&mut clock, now)?;
                Ok((*i, clock))
            })
            .collect::<Result<Vec<_>>>()?;
        let g = self.golem.as_mut().unwrap();
        g.tracks = tracks;
        g.last_sound = None;
        g.received = false;
        if self.state == State::Custom(0) && id == 75 {
            g.direction = [0; 2];
            g.next_check = 0;
        }
        if let State::Attack(i) = self.state {
            let slot = self.data.skills[i].index;
            if id == 35 && slot == 2 {
                self.request_speech(24, Some(1), false);
            }
            if !matches!(id, 75..=78 | 3001 | 61140) && slot != 1 {
                self.native.sounds.push("GOLEM_02");
            }
            if matches!((id, slot), (31 | 32 | 34 | 61124, 1) | (50008, 1 | 3)) {
                if let Some(layer) = &self.data.golem.as_ref().unwrap().layer {
                    Self::attach_layer(
                        &mut self.attached,
                        layer,
                        1000,
                        if id == 32 { [85, -55] } else { [-40, -140] },
                        now,
                    )?;
                }
                if slot == 1 {
                    self.native.sounds.push(if matches!(id, 31 | 50008) {
                        "STONE_LASER_READY"
                    } else {
                        "C_BERSERK"
                    });
                }
            }
        }
        Ok(())
    }

    /// 8062AA 武器部件使用独立 ANI，绘制与命中读取同一时钟。
    pub fn layer_animation(&self, index: usize) -> &CNRDAnimation {
        self.golem
            .as_ref()
            .and_then(|g| g.tracks.iter().find(|(n, _)| *n == index))
            .map_or(&self.animation, |(_, clock)| clock)
    }

    /// 单帧主体保持原受击范围。武器随主体的停顿和攻速前进，仅在切帧时合并当前攻击框。
    fn advance_weapon_layers(&mut self, now: i32) -> Result<Option<usize>> {
        let elapsed = self.animation.frame_elapsed_ms();
        let g = self.golem.as_mut().unwrap();
        let mut changed = false;
        let mut weapon = None;
        for (index, clock) in &mut g.tracks {
            let previous = GetAnimationFrameIndex(clock);
            clock.seek_elapsed(elapsed, now)?;
            ProcAnimation(clock, now)?;
            changed |= previous != GetAnimationFrameIndex(clock);
            if let Some(slot) = self.data.motion(self.state).equipment_slots[*index]
                && dnf_pvf::equipment::TYPES[slot] == "[weapon]"
                && !self.removed_equipment.contains(&slot)
            {
                weapon = GetAnimationFrameIndex(clock);
            }
        }
        if changed {
            let motion = self.attack_body();
            let mut boxes = motion.clip.frames[0].attack_boxes.clone();
            for (index, clock) in &self.golem.as_ref().unwrap().tracks {
                if self.layer_enabled(*index)
                    && let Some(f) = clock.current_frame()
                {
                    boxes.extend_from_slice(&f.attack_boxes);
                }
            }
            Arc::make_mut(&mut self.animation.clip).frames[0].attack_boxes = boxes;
        }
        Ok(weapon)
    }

    /// 548E20 在各端独立消费。同一帧多次更新时按原持续时间和单次门去重。
    fn golem_impact(&mut self, now: i32, shake: [i32; 2], sound: bool) {
        let g = self.golem.as_mut().unwrap();
        if g.next_shake != 0 && now.wrapping_sub(g.next_shake) <= 0 {
            return;
        }
        g.next_shake = now.wrapping_add(shake[1]);
        self.objects.outputs.push((
            0,
            self.position(),
            self.right,
            crate::action::Command::Shake(shake),
        ));
        if sound {
            self.native.sounds.push("BIGGOLEM_ATK_02");
        }
    }

    /// 8048D6、804B95、804C00 消费 +3008 时先清零。未查到置位者，不借用受击或 AI 状态。
    pub(super) fn consume_golem_speech(&mut self) {
        if matches!(self.info.monster_index, 31 | 32 | 35)
            && self.golem.as_mut().is_some_and(|g| std::mem::take(&mut g.pending_speech))
        {
            self.request_speech(24, Some(0), false);
        }
    }

    /// 807160 的十五秒计时独立于 AI 目标。结束时重新播放 ETC 1，再在 Z 偏移 50 创建爆炸。
    pub(super) fn advance_golem(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        map: &CNRDMap,
        dt: i32,
        now: i32,
    ) -> Result<()> {
        let id = self.info.monster_index;
        self.consume_golem_speech();
        let p = self.data.golem.clone().unwrap();
        let ints = &p.ints;
        let age = now.wrapping_sub(self.created);
        let [x, y, z] = self.position();
        if spirit(id) {
            if !self.golem.as_ref().unwrap().terminal && age >= ints[3] {
                self.golem.as_mut().unwrap().terminal = true;
                if party.controller {
                    self.position[2] = 0.;
                    self.switch(
                        State::Attack(self.data.attack_slot(1).context("missing DashReady")?),
                        now,
                    )?;
                    return Ok(());
                }
            }
            if party.controller
                && self.golem.as_ref().unwrap().terminal
                && IsEnd(&self.animation)
                && matches!(self.state,State::Attack(i) if self.data.skills[i].index==1)
            {
                let def = self.data.attack_motion.stationary[&30055].clone();
                self.native_stationary(
                    player,
                    party,
                    now,
                    self.identity(),
                    def,
                    [x, y, z + 50],
                    self.right.into(),
                    ints[4],
                    false,
                )?;
                return self.remove_golem(party.summons, !party.others.is_empty(), now);
            }
        }
        if self.golem_sliding() {
            if self.attack_motion.axes.is_none() && party.controller {
                if spirit(id) {
                    self.start_horizontal_slide(self.right, ints[1], -ints[2])?;
                } else {
                    self.start_horizontal_slide(self.right, ints[0], 0)?;
                }
            }
            if self.attack_motion.axes.is_some() {
                self.fly(map, dt)?;
            }
        }
        let frame = if self.golem.as_ref().unwrap().tracks.is_empty() {
            GetAnimationFrameIndex(&self.animation)
        } else {
            self.advance_weapon_layers(now)?
        };
        let slot = if let State::Attack(i) = self.state {
            Some(self.data.skills[i].index)
        } else {
            None
        };
        let g = self.golem.as_mut().unwrap();
        if matches!(id, 75 | 76 | 78) && age > g.next_reset {
            g.next_reset = age + ints[0];
            self.grass_history.reset_for_attack();
            self.consumed = false;
        }
        if g.last_sound != frame {
            g.last_sound = frame;
            match (id, slot, frame) {
                (31..=35 | 50008 | 61123 | 61124 | 3001, Some(0 | 2), Some(2)) => {
                    self.native.sounds.push("SWING_LONG")
                }
                (32 | 34 | 61124, Some(1), Some(3)) => self.native.sounds.push("GOLEM_DOWN"),
                (50008, Some(3), Some(7)) => self.native.sounds.push("RAIZO_01"),
                (_, None, Some(3))
                    if self.state == State::Moving && !matches!(id, 75..=78 | 61140) =>
                {
                    self.native.sounds.push("GOLEM_WALK")
                }
                _ => {}
            }
        }
        match (id, slot, frame) {
            (31..=35 | 50008 | 61123 | 61124, Some(2), Some(1))
                if self.attack_motion.emitted == 0 =>
            {
                // 8046B8 同时检查 ETC 表存在且非空，不为普拉塔尼的槽二补造附层。
                if let Some(layer) = &p.layer {
                    Self::attach_layer(&mut self.attached, layer, 1000, [-55, -150], now)?;
                    self.attack_motion.emitted = 1;
                }
            }
            (31 | 50008, Some(1), Some(f)) if f >= 3 => {
                if self.attack_motion.emitted == 0 {
                    self.attached.retain(|(a, _)| a.layer != 1000);
                    self.native.sounds.push("STONE_LASER_FIRE");
                    self.attack_motion.emitted = 1;
                }
                // 803A10 用本次攻击时钟严格比较上次发射加 200。
                let elapsed = now.wrapping_sub(self.attack_motion.started);
                self.thrown[0] = elapsed <= self.attack_motion.dash_end.unwrap_or(0) + 200;
                if !self.thrown[0] {
                    self.attack_motion.dash_end = Some(elapsed);
                    self.native.sounds.push("STONE_LASER_FIRE");
                }
            }
            (75, Some(0), Some(f)) if f as i32 == ints[5] && self.attack_motion.emitted == 0 => {
                self.attack_motion.emitted = 1;
                if let Some(layer) = &p.layer {
                    Self::attach_layer(&mut self.attached, layer, 20, [0, 0], now)?;
                }
                self.golem_impact(now, [ints[6], ints[7]], true);
            }
            (76 | 78, Some(0), Some(f))
                if f as i32 == ints[4] && self.attack_motion.emitted == 0 =>
            {
                self.attack_motion.emitted = 1;
                self.golem_impact(now, [ints[5], ints[6]], true);
                if party.controller {
                    let def = self.data.attack_motion.stationary[&30022].clone();
                    self.native_stationary(
                        player,
                        party,
                        now,
                        self.identity(),
                        def,
                        [x + if id == 76 { -200 } else { 200 }, y, 0],
                        self.right.into(),
                        0,
                        false,
                    )?;
                }
            }
            (3001, Some(4), Some(f)) if (f as i32).checked_rem(ints[6]) == Some(ints[5]) => {
                self.golem_impact(now, [ints[7], ints[8]], false);
            }
            _ => {}
        }
        Ok(())
    }

    /// 804270 先抽起始方向，逐方向尝试 [int data] 的步数；通行与位移使用公共足迹。
    fn floating_heading(&mut self, map: &CNRDMap, player: &mut PlayerCharacter) {
        let p = &self.data.golem.as_ref().unwrap().ints;
        let mut foot = self.footprint();
        let [x, y, z] = self.position();
        let start = player.runtime.damage.random_value() % 8;
        let g = self.golem.as_mut().unwrap();
        g.origin = [x, y, z];
        for i in 0..8 {
            let n = (start + i) % 8;
            let (sin, cos) = (n as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
            for _ in 1..p[4] {
                let r =
                    (1 + (player.runtime.damage.random_value() % (p[4] - 1) as u32) as i32) * p[3];
                foot.position = [x + (cos * r as f32) as i32, y + (sin * r as f32) as i32, 0];
                if map.can_place_instance(&foot, self.data.floating_height, &[], &self.passage) {
                    g.distance = r;
                    g.direction = [
                        match n {
                            2 | 6 => 0,
                            3..=5 => -1,
                            _ => 1,
                        },
                        match n {
                            0 | 4 => 0,
                            1..=3 => 1,
                            _ => -1,
                        },
                    ];
                    return;
                }
            }
        }
    }

    /// 806E80 走完一段才砸地；805FD0 铁锤保持出厂朝向，只在纵向巡回。
    pub(super) fn golem_action(
        &mut self,
        map: &CNRDMap,
        dt: i32,
        now: i32,
        player: &mut PlayerCharacter,
    ) -> Result<bool> {
        let id = self.info.monster_index;
        let p = self.data.golem.clone().unwrap();
        let age = now.wrapping_sub(self.created);
        if spirit(id) {
            if self.state == State::Custom(0) {
                if now.wrapping_sub(self.attack_motion.started) > p.ints[0] {
                    self.switch(State::Waiting, now)?;
                }
                return Ok(true);
            }
            if IsEnd(&self.animation)
                && matches!(self.state,State::Attack(i) if self.data.skills[i].index==1)
            {
                self.switch(State::Custom(0), now)?;
                return Ok(true);
            }
        }
        if id == 75
            && matches!(
                self.state,
                State::Waiting | State::Moving | State::Custom(0) | State::Attack(_)
            )
        {
            if matches!(self.state, State::Attack(_)) && !IsEnd(&self.animation) {
                return Ok(true);
            }
            if self.state != State::Custom(0) {
                if !matches!(self.state, State::Attack(_)) && age == 0 {
                    return Ok(true);
                }
                self.switch(State::Custom(0), now)?;
            }
            let g = self.golem.as_ref().unwrap();
            if g.direction == [0; 2] || now.wrapping_sub(g.turn) > p.ints[2] {
                self.floating_heading(map, player);
                self.golem.as_mut().unwrap().turn = now;
            }
            let g = self.golem.as_mut().unwrap();
            if age > g.next_check {
                g.next_check = age + p.ints[1];
                if crate::global::motion::GetDistanceObject(g.origin, self.position.map(|v| v as i32), false) > g.distance {
                    self.switch(State::Attack(0), now)?;
                    return Ok(true);
                }
            }
            let dir = g.direction;
            if self.follow(map, Walk::Direction(dir), dt)? && dir[0] != 0 && dir[1] != 0 {
                self.golem.as_mut().unwrap().turn = now;
            }
            return Ok(true);
        }
        Ok(false)
    }
}

impl Monster {
    /// 7B7925 反转构造参数，8044F0 固定左右，8060D3 向前探十像素，碰壁后等待再反向。
    pub(super) fn hammer_walk(
        &mut self,
        map: &CNRDMap,
        now: i32,
        roll: impl FnOnce() -> u32,
    ) -> Walk {
        self.right = self.info.monster_index == 78;
        let mut foot = self.footprint();
        let age = now.wrapping_sub(self.created);
        let g = self.golem.as_mut().unwrap();
        let p = &self.data.golem.as_ref().unwrap().ints;
        if g.direction == [0; 2] {
            g.direction = [0, if roll() % 2 == 0 { 1 } else { -1 }];
            g.next_check = p[1];
        }
        if age < g.turn {
            return Walk::Direction([0; 2]);
        }
        if age > g.next_check {
            g.next_check = age + p[1];
            foot.position[1] += 10 * g.direction[1];
            if !map.can_place_instance(&foot, self.data.floating_height, &[], &self.passage) {
                g.turn = age + p[2];
                g.direction[1] *= -1;
                return Walk::Direction([0; 2]);
            }
        }
        Walk::Direction(g.direction)
    }
}
