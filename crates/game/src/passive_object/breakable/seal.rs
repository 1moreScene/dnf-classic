//! CNSealedGateOfHellDungeon 的阶段与附层。守护者按 16h 同步，派对成员按通知 29 预留。
use crate::global::animation::IsEnd;
use super::*;

impl PassiveObject {
    /// 最后一波离开等待表后仍需推进开门动作，其他机关无需遍历守护者。
    pub(crate) fn is_bound_seal(&self) -> bool {
        self.stage.mechanism.seal_hp.is_some() && !self.dead
    }

    /// 6C508D…6C5293 与 6C39D7 第一次清空敌方后打开 +49D，此后召唤守护者不再关闭。
    pub(crate) fn enable_seal(&mut self, clear: bool) {
        let s = &mut self.stage.mechanism;
        s.started |= clear;
        self.damage_box_enabled = s.started && s.cycle < 2;
    }

    /// 6C4471…6C44E6、6C4665…6C46DA 只抽一次正负号，两个轴共用方向。
    pub(crate) fn seal_position(
        &mut self,
        map: &crate::world::CNRDMap,
        now: i32,
    ) -> Result<Option<[i16; 3]>> {
        let mut draw =
            || crate::random::next_time_random(None, &mut self.random, &mut || now as u32);
        let sign = if draw() % 100 < 50 { 1 } else { -1 };
        let dx = sign * (draw() % 320) as i32;
        let dy = sign * (draw() % 250) as i32;
        let [x, y, _] = self.position();
        let Some([a, b]) = crate::global::motion::SimpleMoveToNearMovablePos([x + dx, y + dy], 320, |a, b| {
            self.seal_can_place(map, a, b)
        }) else {
            // 6C44EE、6C46E2 在 +BC 返回零时直接结束本次创建。
            return Ok(None);
        };
        let position = [a.try_into()?, b.try_into()?, 0];
        if self.valid_seal_position(map, position) {
            Ok(Some(position))
        } else {
            Ok(Some([x.try_into()?, y.try_into()?, 0]))
        }
    }

    /// 4A61A0 复用来源足迹与通行表。门自己的占位不阻挡本次搜索。
    fn seal_can_place(&self, map: &crate::world::CNRDMap, x: i32, y: i32) -> bool {
        map.can_place_instance(
            &crate::world::CollisionFootprint {
                position: [x, y, 0],
                bounded_by_map: true,
                ..self.footprint()
            },
            0,
            &[],
            &self.passage,
        )
    }

    /// 6C4550 和 6C4755 复核地图范围。接收者不再重新随机选点。
    pub(crate) fn valid_seal_position(
        &self,
        map: &crate::world::CNRDMap,
        [x, y, z]: [i16; 3],
    ) -> bool {
        self.is_bound_seal()
            && self.stage.mechanism.cycle >= 2
            && z == 0
            && (0..map.columns() as i32 * 16).contains(&i32::from(x))
            && (0..map.rows() as i32 * 12).contains(&i32::from(y))
    }

    /// 6C36F0 取基准等级能力表的 HP 并乘以槽 11 的百分比。
    pub fn bind_seal(&mut self, reference: i32) -> Result<()> {
        if self.kind() != Some(Breakable::SealedGateOfHellDungeon) {
            return Ok(());
        }
        let d = &self.definition.document.int_data;
        ensure!(
            d.len() >= 16 && d[14] == 4 && reference > 0,
            "invalid seal parameters"
        );
        let percent = d[11] as f32 * 0.01_f32;
        let hp = crate::numeric::truncate_i32(f64::from(reference) * f64::from(percent));
        ensure!(hp > 0, "invalid seal durability");
        self.hp = Some(hp);
        self.stage.mechanism.seal_hp = Some(hp);
        Ok(())
    }

    /// 6C24A0 同一击可跨越多个阈值，最后一个阈值决定显示的两层动画。
    pub(super) fn hit_seal(&mut self, hp: i32, max: i32, now: i32) -> Result<()> {
        let s = &mut self.stage.mechanism;
        if s.cycle == 0 {
            let before = s.wave;
            for (i, &threshold) in self.definition.document.int_data[7..11]
                .iter()
                .enumerate()
                .skip(before)
            {
                // 6C24D8 的百分比先写回单精度，再用扩展精度比较。整百分比边界不能改成交叉乘法。
                let ratio = threshold as f32 * 0.01_f32;
                if f64::from(hp as f32) > f64::from(max) * f64::from(ratio) {
                    break;
                }
                s.pending += 1;
                s.wave = i + 1;
            }
            let count = s.wave;
            if count != before {
                for _ in before..count {
                    self.class_sound("HELLGATE_OPEN_01");
                }
                self.attached.clear();
                self.attach_slots(now, &[(count + 1, 100), (count + 5, 200)])?;
            }
        } else if s.cycle == 1 {
            s.cycle = 2;
            s.pending = self.definition.document.int_data[14] as usize;
            self.damage_box_enabled = false;
            self.class_sound("HELLGATE_OPEN");
            self.attached.clear();
            self.switch_map_motion(Some(10), now)?;
            self.attach_slots(now, &[(11, 100)])?;
        }
        Ok(())
    }

    /// 6C38D0、6C4FA0 等待本门的守护者退出和第一阶段耐久耗尽。
    pub(crate) fn seal_update(&mut self, active: usize, now: i32) -> Result<bool> {
        if self.kind() != Some(Breakable::SealedGateOfHellDungeon) || self.dead {
            return Ok(false);
        }
        let s = &mut self.stage.mechanism;
        if s.cycle == 0
            && self.hp.is_some_and(|hp| hp <= 0)
            && s.pending == 0
            && active == 0
            && self.stage.summons.issued >= self.definition.document.int_data[14] as usize
        {
            s.cycle = 1;
        }
        if s.cycle == 2 && self.animation.as_ref().is_some_and(|a| IsEnd(a)) {
            s.cycle = 3;
            self.attached.clear();
            self.switch_map_motion(Some(12), now)?;
            self.attach_slots(now, &[(13, 100)])?;
        }
        Ok(self.stage.mechanism.cycle >= 2)
    }
}

/// 4A61A0 每步三像素，半径最大为 318。对每种符号和余数，找一个能覆盖该组全部起点的合法点。
#[test]
fn seal_maps_cover_every_draw() -> Result<()> {
    use crate::dungeon::MapCatalog;
    use crate::world::CNRDMap;
    use dnf_protocol::peer::MAP_OBJECT_NETWORK;
    use dnf_pvf::town::dungeon_map::SpecialObjectContent;
    let pvf = dnf_pvf::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let maps = MapCatalog::load(&pvf)?;
    let mut count = 0;
    for (&id, entry) in &maps.maps {
        for row in &entry.map.dungeon.special_passive_objects {
            if !row
                .contents
                .iter()
                .any(|c| matches!(c, SpecialObjectContent::HellParty(_)))
            {
                continue;
            }
            let map = CNRDMap::load(&pvf, &entry.path, &entry.map)?;
            let mut world = ObjectWorld::default();
            world.create_stationary(
                ObjectDefinition::load(&pvf, row.index.try_into()?)?.into(),
                row.position,
                true,
                1,
                0,
                (MAP_OBJECT_NETWORK, Some(0)),
            )?;
            let source = &world.instances[0];
            let [x, y, _] = source.position();
            for sign in [-1, 1] {
                for rx in 0..3 {
                    for ry in 0..3 {
                        // 同余起点的两个轴都在 [r, r+318] 内，区间中任一同余合法点均在搜索轮廓上。
                        let valid = (rx..=rx + 318).step_by(3).any(|a| {
                            (ry..=ry + 318)
                                .step_by(3)
                                .any(|b| source.seal_can_place(&map, x + sign * a, y + sign * b))
                        });
                        assert!(
                            valid,
                            "MAP {id} seal {} sign {sign} residues {rx}/{ry}",
                            row.index
                        );
                    }
                }
            }
            count += 1;
        }
    }
    assert_eq!(count, 43);
    Ok(())
}
