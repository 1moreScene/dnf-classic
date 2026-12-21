//! 493B60 将通知 29 两个独立序号空间的记录绑定到本房间的特殊物件。
use super::*;
use dnf_protocol::dungeon::{MapItem, MapMonster};
use dnf_pvf::town::dungeon_map::{SpecialObjectContent, SpecialPassiveObject};
use std::collections::BTreeSet;

#[derive(Default)]
pub struct Contents {
    pub position: [i32; 3],
    pub seed: u32,
    pub height: i32,
    pub grass: bool,
    pub items: Vec<MapItem>,
    pub monsters: Vec<MapMonster>,
    pub trap: Option<(u32, i32)>,
}

impl Contents {
    /// 4940FE 只选第一项成功的陷阱，未成功的候选仍消耗一次 92B830。
    pub fn bind(rows: &[SpecialPassiveObject], start: &StartMap, seed: u32) -> Result<Vec<Self>> {
        let (MapInfo::Create(data) | MapInfo::Recreate(data)) = &start.info else {
            return Ok(vec![]);
        };
        let mut result = Vec::with_capacity(rows.len());
        let mut random = crate::random::SeededRandom { seed };
        let mut item_rows = Vec::new();
        for row in rows {
            let mut binding = Self {
                position: row.position,
                seed: start.map_random_seed,
                grass: crate::passive_object::breakable::breakable(row.index.try_into()?)
                    == Some(crate::passive_object::breakable::Breakable::CutableGrass),
                ..Default::default()
            };
            let mut has_items = false;
            for command in &row.contents {
                let SpecialObjectContent::Entry {
                    kind,
                    parameters: [id, level, n, d, _],
                } = command
                else {
                    continue;
                };
                if kind == "[item]" {
                    has_items = true;
                }
                if kind == "[trap]"
                    && binding.trap.is_none()
                    && *d != 0
                    && (random.next_value() as i32) % *d < *n
                {
                    binding.trap = Some(((*id).try_into()?, *level));
                }
            }
            if has_items {
                item_rows.push(result.len());
            }
            result.push(binding);
        }
        let mut items = BTreeSet::new();
        for item in &data.items {
            let &row = item_rows
                .get(usize::from(item.script_line_num))
                .context("invalid item binding")?;
            ensure!(items.insert(item.item_unique_id), "duplicate bound item");
            result[row].items.push(item.clone());
        }
        let mut monsters = BTreeSet::new();
        for monster in &data.monsters {
            ensure!(
                monsters.insert(monster.monster_unique_id),
                "duplicate map monster"
            );
            if monster.is_box_monster == 0 {
                continue;
            }
            let i = usize::from(monster.box_index);
            let row = rows.get(i).context("invalid box index")?;
            // 493D13、493E38 的非零波次分别交给 +3A4、+3AC，不能再随箱子破坏释放一次。
            if monster.prefix != 0 {
                ensure!(
                    monster.is_box_monster == 1 && data.hell_enabled == 1
                        && start.dungeon_flags != 0
                        && row.contents.iter().any(|c| matches!(c, SpecialObjectContent::HellParty(_))),
                    "invalid hell party binding"
                );
                continue;
            }
            ensure!(monster.is_box_monster==1 && row.contents.iter().any(|action|
                matches!(action,SpecialObjectContent::Entry{kind,parameters} if kind=="[monster]"
                    && parameters[0]==i32::from(monster.monster_index) && parameters[1]==i32::from(monster.monster_level))),
                    "invalid box monster");
            result[i].monsters.push(monster.clone());
        }
        Ok(result)
    }
}

/// 620570 按 MAP 身份分配方位，4A1D80 对每件物品只推进一次俯仰随机数。
pub struct DropMotion {
    motion: crate::particle::ParticleMotion,
    tossed: bool,
    passage: crate::world::ObjectPassList,
    blocked: [bool; 2],
}
impl DropMotion {
    /// 62071C…62075E 仅将本次普通 MAP 物件释放的物品实例登记到来源，草和怪物没有这一步。
    pub fn register_source(&mut self, source: &mut crate::passive_object::PassiveObject) {
        source.passage.allow(&mut self.passage);
    }

    /// 620645 在同一物件内使用整数角步长，空表不计算除数。
    pub fn scatter(contents: &Contents, row: u16, now: i32) -> impl Iterator<Item = Self> + use<> {
        let n = contents.items.len() as u32;
        let mut rng = crate::random::SeededRandom {
            seed: if contents.grass {
                row.into()
            } else {
                contents.seed.wrapping_add(row.into()).wrapping_add(n)
            },
        };
        let first = rng.seed % 360;
        let [x, y, _] = contents.position;
        let position = [
            x,
            y,
            if contents.grass {
                60
            } else {
                crate::numeric::truncate_i32(f64::from(contents.height) * f64::from(0.7f32))
            },
        ]
        .map(|v| v as f32);
        (0..n).map(move |i| {
            let angle = first + i * (360 / n);
            Self::toss(&mut rng, angle, position, now)
        })
    }

    /// 42CF43、42D04E 的通知按物品实例号和索引分别传参，511230 对每一件重新取种子。
    pub fn monster(
        uid: u16,
        n: std::num::NonZeroU32,
        item: &dnf_protocol::dungeon::GroundItem,
        [x, y, _]: [i32; 3],
        now: i32,
    ) -> Self {
        let n = n.get();
        let mut rng = crate::random::SeededRandom {
            seed: (10 * u32::from(uid))
                .wrapping_add(n)
                .wrapping_add(item.index)
                .wrapping_add(item.uid.into()),
        };
        let angle = rng.next_value() % 360 + 360 / n;
        Self::toss(&mut rng, angle, [x as f32, y as f32, 60.], now)
    }

    /// 43F500 统一建立地面物品的运动块，俯仰角保留调用方的随机序列。
    fn toss(
        rng: &mut crate::random::SeededRandom,
        angle: u32,
        position: [f32; 3],
        now: i32,
    ) -> Self {
        let pitch = 65 + rng.next_value() % 20;
        Self {
            motion: crate::particle::ParticleMotion::new(
                crate::particle::Spawn {
                    object: 0,
                    at: now,
                    position,
                    rotation: [angle as f32, pitch as f32, 0.],
                    variation: Default::default(),
                },
                true,
            ),
            tossed: true,
            passage: Default::default(),
            blocked: [false; 2],
        }
    }

    /// 42E045 的随机数指针为空，4A1EC6 跳过抛射。42E067 设置高度 60，42E08D 设置重力。
    pub fn discard([x, y]: [i32; 2], now: i32) -> Self {
        Self {
            motion: crate::particle::ParticleMotion::new(
                crate::particle::Spawn {
                    object: 0,
                    at: now,
                    position: [x as f32, y as f32, 60.],
                    rotation: [0.; 3],
                    variation: Default::default(),
                },
                true,
            ),
            tossed: false,
            passage: Default::default(),
            blocked: [false; 2],
        }
    }

    /// 4A1F60 在空中按年龄旋转，93D2D2 落地后冻结三轴。
    pub fn advance(&mut self, now: i32) -> Result<([i32; 3], f32)> {
        self.advance_on_map(now, None)
    }

    /// 4A1F2D 为抛射设置 +80=1。52324E…52344E 在碰到障碍后只冻结受阻的轴，重力继续。
    pub fn advance_on_map(
        &mut self,
        now: i32,
        map: Option<&crate::world::CNRDMap>,
    ) -> Result<([i32; 3], f32)> {
        use dnf_pvf::particle::{Axis, ParticleDocument};
        static PATH: std::sync::LazyLock<ParticleDocument> =
            std::sync::LazyLock::new(|| ParticleDocument {
                axes: [
                    Axis {
                        kind: "[straight line]".into(),
                        first: [400; 2],
                        ..Default::default()
                    },
                    Axis::default(),
                    Axis::default(),
                ],
                gravity: 1500,
                landing: "[stop]".into(),
                ..Default::default()
            });
        static FALL: std::sync::LazyLock<ParticleDocument> =
            std::sync::LazyLock::new(|| ParticleDocument {
                gravity: 1500,
                landing: "[stop]".into(),
                ..Default::default()
            });
        let old = self.motion.position;
        self.motion.advance(if self.tossed { &PATH } else { &FALL }, now)?;
        if self.tossed && let Some(map) = map {
            // 4A1D80 覆盖宽深为一，4AC159 初始化队伍，物品 Z 不改变 +210。
            for axis in 0..2 {
                let foot = crate::world::CollisionFootprint {
                    position: self.motion.position.map(crate::physics::round_coordinate),
                    width: 1,
                    depth: 1,
                    team: 200,
                    bounded_by_map: true,
                };
                if self.blocked[axis] || (foot.position[axis] != crate::physics::round_coordinate(old[axis])
                    && !map.can_place_instance(&foot, 0, &[], &self.passage))
                {
                    self.blocked[axis] = true;
                    self.motion.position[axis] = old[axis];
                    self.motion.velocity[axis] = 0.;
                }
            }
        }
        let pos = self.motion.position.map(|v| v as i32);
        let angle = self.motion.spawn.rotation[0];
        let spin = if !self.tossed || pos[2] == 0 {
            0.
        } else {
            now.wrapping_sub(self.motion.spawn.at) as f32
                * if (90. ..=270.).contains(&angle) {
                    0.01
                } else {
                    -0.01
                }
        };
        Ok((pos, spin))
    }
}

/// 环形方位使用同一初始种子。落地后的位移冻结，不再继续旋转。
#[test]
fn breakable_scatter() -> Result<()> {
    let mut row = Contents {
        seed: 348,
        position: [400, 120, 0],
        height: 101,
        ..Default::default()
    };
    for uid in 1..=3 {
        row.items.push(MapItem {
            script_line_num: 0,
            item_unique_id: uid,
            item_index: 1000,
            data: 1,
            durability: 0,
            amplify_type: 0,
            amplify_value: 0,
        });
    }
    let mut drops: Vec<_> = DropMotion::scatter(&row, 9, 0).collect();
    for (i, drop) in drops.iter_mut().enumerate() {
        assert_eq!(drop.motion.spawn.rotation[0], i as f32 * 120.);
        assert_eq!(drop.advance(0)?.0, [400, 120, 70]);
        let (position, spin) = drop.advance(200)?;
        assert!(position[2] > 70);
        assert_eq!(spin, if i == 0 { -2. } else { 2. });
        for t in (210..1000).step_by(10) {
            drop.advance(t)?;
        }
        let ground = drop.advance(1000)?;
        assert_eq!((ground.0[2], ground.1), (0, 0.));
        assert_eq!(ground, drop.advance(2000)?);
    }
    row.grass = true;
    for (i, mut drop) in DropMotion::scatter(&row, 9, 15).enumerate() {
        assert_eq!(drop.motion.spawn.rotation[0], 9. + i as f32 * 120.);
        assert_eq!(drop.advance(15)?.0, [400, 120, 60]);
    }
    let n = std::num::NonZeroU32::new(row.items.len().try_into()?).unwrap();
    for (item, angles) in row
        .items
        .iter()
        .zip([[407., 68.], [301., 77.], [474., 65.]])
    {
        let mut drop = DropMotion::monster(10001, n, &item.ground(), row.position, 42);
        assert_eq!(&drop.motion.spawn.rotation[..2], &angles);
        assert_eq!(drop.advance(42)?.0, [400, 120, 60]);
    }
    Ok(())
}
