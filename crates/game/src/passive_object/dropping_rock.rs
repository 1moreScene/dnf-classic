//! 60B960、60BA00 的 CNDroppingRockTrigger 与 CNDroppingRock。
//! 命中通知只置共享标志，下一次对象更新由控制者按 MAP 的普通图块落石。
use crate::global::attack::{SetCurrentAttackPower, SetCurrentAttackeDamageAct};
use crate::global::object::GetZPos;
use super::*;
use crate::world::CNRDMap;
use dnf_protocol::peer::{ObjectDirection, StationaryObjectPacket};
use std::sync::atomic::{AtomicBool, Ordering};

/// 62671C、62675B 是两次独立的静止创建，预警本身没有延迟创建参数。
pub(super) struct Resources {
    marker: Arc<ObjectDefinition>,
    rock: Arc<ObjectDefinition>,
}

impl Resources {
    /// 一种 MAP 定义只装载一遍全部变体。原 +208 的第一项是百分比阈值。
    pub(super) fn load(pvf: &Archive, doc: &PassiveObjectDocument) -> Result<Self> {
        ensure!(
            !doc.int_data.is_empty(),
            "missing DroppingRockTrigger threshold"
        );
        Ok(Self {
            marker: ObjectDefinition::standalone_warning(pvf, 1)?.into(),
            rock: ObjectDefinition::load(pvf, 1029)?.into(),
        })
    }
}

/// 10DD19C 是同场触发器共用的一位，+87C、+880 是实例自己的两份时钟。
pub(super) struct Trigger {
    active: Arc<AtomicBool>,
    contact: i32,
    reset: i32,
    tiles: usize,
    received: Tile,
}

/// 626660…62678A 从左至右，每个中间图块最多三枚。小石块没有前置标记。
#[derive(Default, Clone, Copy)]
struct Tile {
    index: usize,
    count: u8,
    marker: Option<[i32; 2]>,
}

impl PassiveObject {
    /// 94464D 在两端用同一份 13h 派发原生 +268。怪物物件的普通接触由自身类处理命中停顿和穿刺。
    pub(crate) fn native_notified_hit(
        &mut self,
        packet: &dnf_protocol::peer::HitPacket,
        now: i32,
    ) -> Result<()> {
        if self.stage.native.trigger.is_some() {
            self.complete_notified_hit(packet, false, now)
        } else {
            // 当前受体是角色或 APC，不能沿用上一只怪物的 626920 修正值。
            self.rock_contact(None);
            self.hit_result(now, packet.stuck)
        }
    }

    /// 626520 的队伍设置和两次取时。多人回放在各自的房间共享，离开最后一行即释放。
    pub(super) fn start_rock_trigger(&mut self, scene: &[Self], now: i32) {
        if !matches!(
            self.definition.class,
            factory::Class::CNDroppingRockTrigger(_)
        ) {
            return;
        }
        let active = scene
            .iter()
            .find_map(|o| o.stage.native.trigger.as_ref().map(|s| s.active.clone()))
            .unwrap_or_default();
        self.team = Some(100);
        self.stage.native.trigger = Some(Box::new(Trigger {
            active,
            contact: now,
            reset: now,
            tiles: 0,
            received: Tile::default(),
        }));
    }

    /// 6268A0 覆盖 +268，不进 4AA6D0 的贯穿销毁。控制席和观察席都执行本次 13h。
    pub(crate) fn complete_notified_hit(
        &mut self,
        packet: &dnf_protocol::peer::HitPacket,
        stop: bool,
        now: i32,
    ) -> Result<()> {
        if self.stage.native.trigger.is_none() {
            // MAP 本体和借房主席位创建的普通 ACT 子物件经同一 +268 回调。
            // 怪物的受体回报在 target_reported_hit 消费，角色武器和专用类保留各自的处理。
            if packet.stuck && matches!(self.definition.class, factory::Class::Generic)
                && (packet.attacker[0] == dnf_protocol::peer::MAP_OBJECT_NETWORK
                    || self.map_source_level.is_some())
            {
                self.stuck_attack_event(packet.target, now)?;
                if self.dead {
                    return Ok(());
                }
            }
            return self.complete_hit(packet.stuck, stop);
        }
        // 94464D 在 +268 之前写入本次命中种子，93F9D0 从同一 +10A498 读取。
        let seed = crate::combat::hit_receive::hit_receive_seed(packet) as u32;
        self.rock_trigger_hit(now, seed);
        Ok(())
    }

    /// 6268A0 在共享位尚未开启时抽取一次，失败不移除触发器。
    fn rock_trigger_hit(&mut self, now: i32, seed: u32) {
        let s = self.stage.native.trigger.as_mut().unwrap();
        if !s.active.load(Ordering::Relaxed)
            && (crate::random::room_random(seed, 0x9350, 100) as i32)
                < self.definition.document.int_data[0]
        {
            s.active.store(true, Ordering::Relaxed);
            s.contact = now;
            self.outputs.push((
                self.id,
                self.position(),
                self.motion.right,
                Command::Shake([4, 2000]),
            ));
            self.class_sound("TAU_EQUAKE");
        }
    }

    /// 6267A0 先检查共享位。两秒是允许创建的上限，超过三秒才重置未触发时的命中历史。
    pub(super) fn advance_rock_trigger(
        &mut self,
        now: i32,
        map: &CNRDMap,
        bodies: &[MovementBody],
        out: &mut Vec<map_child::Child>,
    ) -> Result<()> {
        let Some(s) = self.stage.native.trigger.as_mut() else {
            return Ok(());
        };
        s.tiles = map.tiles.len();
        if !s.active.load(Ordering::Relaxed) {
            if now.wrapping_sub(s.reset) > 3000 {
                self.history.reset_for_attack();
                s.reset = now;
            }
            return Ok(());
        }
        if self.remote || now.wrapping_sub(s.contact) > 2000 {
            return Ok(());
        }
        s.active.store(false, Ordering::Relaxed);
        let mut random = self.random;
        self.drop_rocks(map, bodies, out, || {
            crate::random::next_time_random(
                None,
                &mut random,
                &mut crate::character::damage::system_milliseconds,
            )
        });
        self.random = random;
        self.destroy()
    }

    /// 626600 跳过首尾 TIL，按 92B830 的调用顺序抽样。4F81E0 不可通行时丢弃该次，不补抽。
    fn drop_rocks(
        &self,
        map: &CNRDMap,
        bodies: &[MovementBody],
        out: &mut Vec<map_child::Child>,
        mut random: impl FnMut() -> u32,
    ) {
        let factory::Class::CNDroppingRockTrigger(def) = &self.definition.class else {
            return;
        };
        for tile in 1..map.tiles.len().saturating_sub(1) {
            for _ in 0..1 + random() % 3 {
                let variant = (random() % 8) as i32;
                let x = tile as i32 * 224 + (random() % 224) as i32;
                let y = 100 + (random() % 200) as i32;
                let z = 500 + (random() % 200) as i32;
                if !self.can_move_to([x, y, GetZPos(self)], Some(map), bodies, &mut None) {
                    continue;
                }
                if variant < 5 {
                    out.push(self.device_child(&def.marker, 1, [x, y, 0], false, None));
                }
                out.push(self.device_child(&def.rock, variant, [x, y, z], random() % 2 != 0, None));
            }
        }
    }

    /// 944CEE 复核 15h 归属的触发器、原变体、预警配对和图块次序。控制端已做通行判定。
    fn rock_child<const N: usize>(
        &mut self,
        p: &StationaryObjectPacket<N>,
    ) -> Option<(map_child::Child, Tile)> {
        let factory::Class::CNDroppingRockTrigger(def) = &self.definition.class else {
            return None;
        };
        let Some(s) = &self.stage.native.trigger else {
            return None;
        };
        if !self.remote
            || self.dead
            || self.peer_id != p.owner
            || N != 0
            || !s.active.load(Ordering::Relaxed)
        {
            return None;
        }
        let pos = p.position.map(i32::from);
        let [x, y, z] = pos;
        let tile = x / 224;
        let mut seen = s.received;
        if tile < 1
            || tile as usize + 1 >= s.tiles
            || (tile as usize) < seen.index
            || !(100..300).contains(&y)
        {
            return None;
        }
        if tile as usize != seen.index {
            if seen.marker.is_some() {
                return None;
            }
            seen = Tile {
                index: tile as usize,
                ..Default::default()
            };
        }
        if seen.count >= 3 {
            return None;
        }
        let child = match p.index {
            48012
                if p.parameter == 1
                    && z == 0
                    && p.direction == ObjectDirection::Left
                    && seen.marker.is_none() =>
            {
                seen.marker = Some([x, y]);
                &def.marker
            }
            1029 if (0..8).contains(&p.parameter)
                && (500..700).contains(&z)
                && p.direction.horizontal()
                && seen.marker == (p.parameter < 5).then_some([x, y]) =>
            {
                seen.count += 1;
                seen.marker = None;
                &def.rock
            }
            _ => return None,
        };
        Some((
            self.device_child(child, p.parameter, pos, p.direction.initial_right(), None),
            seen,
        ))
    }

    /// MAP 触发器将创建物登记到控制席的对象表。
    pub(crate) fn receive_rock_child<const N: usize>(
        &mut self,
        p: &StationaryObjectPacket<N>,
        actor: &mut ObjectWorld,
        now: i32,
    ) -> Result<bool> {
        let Some((child, seen)) = self.rock_child(p) else {
            return Ok(false);
        };
        child.install(actor, Some(p.identity), true, now)?;
        self.stage.native.trigger.as_mut().unwrap().received = seen;
        Ok(true)
    }

    /// 626920 每次重写本次攻击值，特殊怪物种类将伤害和受击反应清零，非零队普通怪物乘 0.1。
    pub(crate) fn rock_contact(&mut self, monster: Option<(u8, u16)>) -> bool {
        if !matches!(self.definition.class, factory::Class::DroppingRock(_) | factory::Class::CNBlizzard(_)) {
            return false;
        }
        let Some(attack) = &mut self.attack else {
            return false;
        };
        SetCurrentAttackPower(
            attack,
            self.definition.document.int_data[self.level as usize] as f32,
        );
        if attack.damage == 0. || matches!(monster, Some((1 | 2 | 3 | 6 | 7 | 8, _))) {
            SetCurrentAttackPower(attack, 0.);
            SetCurrentAttackeDamageAct(attack, 0);
        } else if monster.is_some_and(|(_, team)| team != 0) {
            attack.damage *= 0.1;
        }
        true
    }

    /// 626550 自身注销时各端播放碎裂声。626C5F 释放的是 +7A0 粒子，不是 ATK。
    pub(super) fn finish_rock(&mut self) -> bool {
        if let Some(s) = &self.stage.native.trigger {
            s.active.store(false, Ordering::Relaxed);
        }
        if !matches!(self.definition.class, factory::Class::DroppingRock(_)) {
            return false;
        }
        self.class_sound("TRAP_STONE_BREAK");
        self.level >= 4
    }
}

impl ObjectWorld {
    /// 怪物 ACT 派生的触发器和子物件登记在同一张表。安装成功后才推进触发器的图块序号。
    pub(crate) fn receive_monster_rock<const N: usize>(
        &mut self,
        p: &StationaryObjectPacket<N>,
        now: i32,
    ) -> Result<Option<bool>> {
        let Some(i) = self
            .instances
            .iter()
            .position(|o| o.peer_id == p.owner && o.stage.native.trigger.is_some())
        else {
            return Ok(None);
        };
        let Some((child, seen)) = self.instances[i].rock_child(p) else {
            return Ok(Some(false));
        };
        child.install(self, Some(p.identity), true, now)?;
        self.instances[i]
            .stage
            .native
            .trigger
            .as_mut()
            .unwrap()
            .received = seen;
        Ok(Some(true))
    }
}

#[cfg(test)]
#[path = "dropping_rock/dropping_rock_test.rs"]
mod tests;
