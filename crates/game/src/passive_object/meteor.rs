//! 606C30 / 606D10 / 606E00。陨石、爆炸和火焰精灵生成器均为独立的原生对象。
use crate::global::animation::{GetAnimationFrameIndex, IsEnd};
use super::*;
use dnf_protocol::peer::{StationaryObjectPacket, SummonPacket};

#[derive(Default)]
pub(super) struct State {
    pub(super) count: i32,
    last: i32,
    once: bool,
    children: Vec<(Arc<ObjectDefinition>, [i32; 3], i32)>,
    pub(super) ready: Option<SummonPacket>,
}

/// 6C4130 → 4FA8F0 → 4FA3A0，方向字本身位于相对 Z 的实参位置。
fn earth_fire_position([x, y, z]: [i32; 3], right: bool, dx: i32) -> [i32; 3] {
    [
        x + if right { dx } else { -dx },
        y - z,
        z + i32::from(right),
    ]
}

impl PassiveObject {
    /// 6C6B90 把 int 3 同时交给当前/最大 HP 消费者。
    pub(super) fn generator_durability(&self) -> Option<i32> {
        if matches!(
            self.definition.class,
            factory::Class::CNCosmoFiendAdorGenerator(_)
        ) {
            self.definition.document.int_data.get(3).copied()
        } else {
            None
        }
    }

    /// 6C6410 和 6C6580 共用 BC7400 与 +5DC，6C6B90 另读生成次数、间隔和生命上限。
    pub(super) fn start_meteor(&mut self) -> Result<()> {
        let d = &self.definition.document;
        let mut state = State {
            last: self.motion.spawn.at,
            ..Default::default()
        };
        match self.definition.class {
            factory::Class::CNCosmoFiendShootingStar(_)
            | factory::Class::CNCosmoFiendShootingStarExp(..) => {
                self.attack.get_or_insert_with(AttackInfo::default).damage =
                    factory::level_value(&d.int_data, self.level, 1) as f32;
            }
            factory::Class::CNCosmoFiendAdorGenerator(_) => {
                ensure!(d.int_data.len() >= 7, "missing generator data");
                state.count = d.int_data[0];
                self.hp = Some(d.int_data[3]);
            }
            _ => return Ok(()),
        }
        self.meteor = Some(Box::new(state));
        Ok(())
    }

    /// 6C1360 在生命清零时请求爆炸，普通超时和房间清理不能触发。
    pub(super) fn meteor_hp_changed(&mut self) -> Result<()> {
        if self.dead || !self.hp.is_some_and(|v| v < 1) {
            return Ok(());
        }
        let factory::Class::CNCosmoFiendAdorGenerator(explosion) = &self.definition.class else {
            return Ok(());
        };
        if self.native_controls() {
            let position = self.position();
            self.meteor
                .as_mut()
                .unwrap()
                .children
                .push((explosion.clone(), position, 0));
        }
        self.class_sound("MATEO_DESTROY");
        self.destroy()
    }

    /// 6C2370 取实例队伍、方向、继承值和 int 2 的等级，原 16 不携带 ACT 选项。
    pub(super) fn generator_declaration(&self) -> Result<Option<SummonPacket>> {
        if !matches!(
            self.definition.class,
            factory::Class::CNCosmoFiendAdorGenerator(_)
        ) {
            return Ok(None);
        }
        let Some(source) = self.peer_id else {
            return Ok(None);
        };
        let Some(team) = self.candidate().team else {
            return Ok(None);
        };
        Ok(Some(native_summon::packet(
            source,
            610,
            team.try_into()?,
            self.definition.document.int_data[2].try_into()?,
            self.position(),
            self.motion.right,
            self.inherited_attack.map_or(0, |v| v.summon_inheritance()),
            0,
        )?))
    }

    /// 6C3680 检查主体帧后最多调用一次 6C2370。计数用尽不会自动打碎石块。
    pub(super) fn before_generator(&mut self) -> Result<()> {
        if !matches!(
            self.definition.class,
            factory::Class::CNCosmoFiendAdorGenerator(_)
        ) || !self.native_controls()
        {
            return Ok(());
        }
        if self
            .animation
            .as_ref()
            .and_then(|a| GetAnimationFrameIndex(a))
            .is_some_and(|f| f > 0)
        {
            self.destroy()?;
        }
        let state = self.meteor.as_ref().unwrap();
        if state.count > 0
            && self.last.wrapping_sub(state.last) >= self.definition.document.int_data[1]
        {
            let packet = self.generator_declaration()?;
            let state = self.meteor.as_mut().unwrap();
            state.last = self.last;
            // 16 经统一工厂受理后再核销这一次，不能因拒收消耗远端次数。
            state.ready = packet;
        }
        Ok(())
    }

    /// 6C3FD0 以当前高度判落地。6C4130 每次循环重新抽上限。
    pub(super) fn advance_meteor(&mut self, now: i32) -> Result<()> {
        if self.dead || !self.class_updates || self.meteor.is_none() {
            return Ok(());
        }
        let def = self.definition.clone();
        let [x, y, z] = self.position();
        let controls = self.native_controls();
        match &def.class {
            factory::Class::CNCosmoFiendShootingStar(child) if z < 31 => {
                if self.meteor.as_ref().unwrap().once {
                    return Ok(());
                }
                let level = self.impact_level();
                let state = self.meteor.as_mut().unwrap();
                state.once = true;
                if controls {
                    state.children.push((child.clone(), [x, y, 0], level));
                }
                self.class_sound("MATEO_CRASH");
                self.impact_shake();
                if controls {
                    self.destroy()?;
                }
            }
            factory::Class::CNCosmoFiendShootingStarExp(fire, generator) => {
                let state = self.meteor.as_mut().unwrap();
                if !std::mem::replace(&mut state.once, true) && controls {
                    let mut random = || {
                        crate::random::next_time_random(None, &mut self.random, &mut || now as u32)
                    };
                    let mut n = 0;
                    while n < (random() & 3) + 2 {
                        if def.document.int_data.get(3).is_some_and(|v| *v > 0) {
                            // 6C41E7 先压方向，随后压 -Z 和两次抽样。4FA8F0 静止分支跳过第 4 参数。
                            let dx = (random() % 100) as i32 - 50;
                            let _unused = random();
                            state.children.push((
                                fire.clone(),
                                earth_fire_position([x, y, z], self.motion.right, dx),
                                self.level,
                            ));
                        }
                        n += 1;
                    }
                }
                if controls && self.animation.as_ref().is_some_and(|a| IsEnd(a)) {
                    state.children.push((generator.clone(), [x, y, z], 0));
                    self.destroy()?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

impl ObjectWorld {
    /// 先在父对象仍登记时保存来源，再在原列表本轮遍历结束后创建。子对象沿用直接父对象的席位。
    pub(super) fn create_meteor_children(&mut self, now: i32) -> Result<()> {
        let mut pending = Vec::new();
        for o in &mut self.instances {
            let Some(state) = &mut o.meteor else { continue };
            let items = std::mem::take(&mut state.children);
            if items.is_empty() {
                continue;
            }
            let source = o.candidate();
            for (definition, position, level) in items {
                pending.push((source, o.inherited_attack, definition, position, level));
            }
        }
        for (source, stats, def, pos, level) in pending {
            self.native_stationary_data(source, def, level, pos, source.right, [], now)?;
            let child = self.instances.last_mut().context("missing meteor child")?;
            child.inherited_attack = stats;
            child.team = source.team;
        }
        Ok(())
    }

    /// 直接来源、水平朝向和工厂参数逐一核对；已销毁的石块可能在同帧交付最后的爆炸。
    pub(crate) fn receive_meteor_child(
        &mut self,
        p: &StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<Option<bool>> {
        let Some(i) = self
            .instances
            .iter()
            .position(|o| o.peer_id.is_some() && o.peer_id == p.owner && o.meteor.is_some())
        else {
            return Ok(None);
        };
        let parent = &self.instances[i];
        let source = parent.candidate();
        if !parent.remote
            || p.owner.unwrap()[0] != p.identity[0]
            || p.identity[1] == u16::MAX
            || !p.direction.horizontal()
            || p.direction.initial_right() != source.right
        {
            return Ok(Some(false));
        }
        let pos = p.position.map(i32::from);
        let [x, y, _] = source.position;
        let state = parent.meteor.as_ref().unwrap();
        let kind = &parent.definition.class;
        let def = match (kind, p.index) {
            (factory::Class::CNCosmoFiendShootingStar(d), 30501)
                if p.parameter == parent.impact_level() && pos[2] == 0 && state.count == 0 =>
            {
                d
            }
            (factory::Class::CNCosmoFiendShootingStarExp(d, _), 40003)
                if p.parameter == parent.level
                    && state.count < 5
                    && (-50..50).contains(&((pos[0] - x) * if source.right { 1 } else { -1 }))
                    && pos[1] == y - source.position[2]
                    && pos[2] == source.position[2] + i32::from(source.right) =>
            {
                d
            }
            (factory::Class::CNCosmoFiendShootingStarExp(_, d), 30503)
                if p.parameter == 0 && pos == source.position && state.count < 6 =>
            {
                d
            }
            (factory::Class::CNCosmoFiendAdorGenerator(d), 30506)
                if p.parameter == 0 && pos == source.position && !state.once =>
            {
                d
            }
            _ => return Ok(Some(false)),
        }
        .clone();
        let stats = parent.inherited_attack;
        let id = self.stationary_with_binding(
            ObjectSpawn {
                definition: def,
                level: p.parameter,
                master: Some(source.key),
            },
            pos,
            source.right,
            now,
            Some((p.identity[0], Some(p.identity[1]))),
        )?;
        let child = self
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing received meteor child")?;
        child.inherited_attack = stats;
        child.team = source.team;
        let state = self.instances[i].meteor.as_mut().unwrap();
        match p.index {
            30506 => state.once = true,
            30503 => state.count = 6,
            _ => state.count += 1,
        }
        Ok(Some(true))
    }
}

/// 逐项核对原4FA3A0最终入参，覆盖左右、负偏移、不同高度和两次抽样的顺序。
#[test]
fn noirpera_braze_original_earth_fire() -> Result<()> {
    let evidence: serde_json::Value = serde_json::from_slice(&std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/noirpera-ador.json"
    ))?)?;
    let mut checked = 0;
    for r in evidence["original_meteor"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["entry"] == "6C4130")
    {
        let sample = r["sample"].as_i64().unwrap() as i32;
        let expected = earth_fire_position(
            [400, 300, r["z"].as_i64().unwrap() as i32],
            r["right"] == 1,
            sample % 100 - 50,
        );
        let mut count = 0;
        for e in r["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e[0] == "stationary" && e[1] == 40003)
        {
            assert_eq!(
                expected,
                std::array::from_fn(|i| e[3 + i].as_i64().unwrap() as i32),
                "{r}"
            );
            count += 1;
        }
        assert_eq!(
            count,
            if r["started"] == 0 && r["controller"] == 1 {
                (sample & 3) + 2
            } else {
                0
            }
        );
        checked += count;
    }
    assert!(checked > 0);
    Ok(())
}
