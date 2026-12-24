//! CNVapor 的 870CF0 原生发射、86F0B0 法阵及世界对象数量门。
use super::*;
use crate::action::{Candidate, Kind};
use crate::passive_object::ObjectDefinition;
use dnf_protocol::peer::{
    ParticleMovement, PassiveObjectPacket, StationaryObjectPacket, passive_network,
};

pub(super) struct Parameters {
    pub(super) ints: [i32; 12],
    steam: Arc<ObjectDefinition>,
    bubble: Projectile,
    cloud: Arc<ObjectDefinition>,
    casts: [Motion; 3],
}

#[derive(Default)]
pub(super) struct Instance {
    pub(super) armed: bool,
    pub(super) cooldowns: [Option<i32>; 2],
    pub(super) scene: Arc<[Candidate]>,
    pub(super) basis: i32,
    pub(super) circles: Vec<dnf_protocol::peer::SummonPacket>,
}

impl Parameters {
    /// 同一原生类的两份登记读取相同 int data 和原 ETC 槽；空 ATK 不删除其施法槽。
    pub(super) fn load(
        pvf: &Archive,
        id: u16,
        mob: &Doc,
        motion: impl Fn(&str, usize) -> Result<Option<Motion>>,
    ) -> Result<Option<Arc<Self>>> {
        if !matches!(id, 1051 | 61426) {
            return Ok(None);
        }
        let row = mob.field("[int data]")?;
        let ints: [i32; 12] = (0..12)
            .map(|i| row.integer(i))
            .collect::<Result<Vec<_>>>()?
            .try_into()
            .unwrap();
        let steam = Arc::new(ObjectDefinition::load(pvf, ints[5].try_into()?)?);
        let bubble = Projectile::load(
            pvf,
            ints[4].try_into()?,
            "monster/cosmofiend/particle/bubble.ptl",
        )?;
        let cloud = Arc::new(ObjectDefinition::load(pvf, ints[6].try_into()?)?);
        let casts = (1..=3)
            .map(|i| motion("[etc motion]", i)?.context("missing vapor cast motion"))
            .collect::<Result<Vec<_>>>()?
            .try_into()
            .ok()
            .unwrap();
        Ok(Some(Arc::new(Self {
            ints,
            steam,
            bubble,
            cloud,
            casts,
        })))
    }
}

impl Monster {
    /// 16h 的来源仍为原怪物，全部无扩展字段与原工厂声明一致；不从滞后的攻击帧推断拒收。
    pub(super) fn permits_vapor_summon(
        &self,
        p: &dnf_protocol::peer::SummonPacket,
        basis: i32,
    ) -> bool {
        let Some(v) = &self.data.vapor else {
            return false;
        };
        let [row] = p.monsters.as_slice() else {
            return false;
        };
        let Ok(mut expected) = crate::passive_object::native_summon_packet(
            self.identity(),
            v.ints[9] as u16,
            self.team(),
            basis as u8,
            row.position.map(i32::from),
            row.direction != 0,
            self.inheritance(),
            0,
        ) else {
            return false;
        };
        expected.monsters[0].identity = row.identity;
        !self.acknowledged && row.position[2] == 0 && *p == expected
    }

    /// 871AD0 的四个槽各重新开放一次帧回调；附层使用公共 +104 消费者及独立时钟。
    pub(super) fn enter_vapor(&mut self, now: i32) -> Result<()> {
        let Some(p) = self.data.vapor.clone() else {
            return Ok(());
        };
        let State::Attack(i) = self.state else {
            return Ok(());
        };
        let slot = self.data.skills[i].index;
        if matches!(slot, 2..=5) {
            self.vapor.armed = true;
        }
        let cast = match slot {
            2 => Some(1),
            3 => Some(0),
            4 => Some(2),
            _ => None,
        };
        if let Some(index) = cast {
            Self::attach_layer(&mut self.attached, &p.casts[index], 100, [0; 2], now)?;
        }
        // 871BE3 对全部攻击分别播放原普通攻击声和施法声。
        self.native
            .sounds
            .push(if slot <= 1 { "HM_HIT" } else { "HM_SKILL" });
        Ok(())
    }

    /// 870290/3B0 按模板编号计数整个场景，8704D0 的距离严格小于 int 3 才抑制。
    pub(super) fn vapor_attack_enabled(&self, slot: usize, now: i32) -> Option<bool> {
        let p = self.data.vapor.as_ref()?;
        let count = |index: i32| {
            self.vapor
                .scene
                .iter()
                .filter(|c| matches!(c.kind,Kind::Monster(i)|Kind::Passive(i) if i==index as u32))
                .count() as i32
        };
        let ready = |i: usize| {
            self.vapor.cooldowns[i].is_none_or(|last| now.wrapping_sub(last) >= p.ints[7 + i])
        };
        Some(match slot {
            2 => count(p.ints[5]) < p.ints[2],
            3 => count(p.ints[4]) < p.ints[1],
            4 => {
                ready(0)
                    && !self.vapor.scene.iter().any(|c| {
                        matches!(c.kind,Kind::Monster(i)|Kind::Passive(i) if i==p.ints[6] as u32)
                            && control::distance(self.position(), c.position) < p.ints[3]
                    })
            }
            5 => count(p.ints[9]) <= 1 && ready(1),
            _ => return None,
        })
    }

    /// 4A6830 逐次扩大搜索半径，复用 4A61A0 的轮廓与来源对象本身的通行足迹。
    fn vapor_summon_position(&self, map: &CNRDMap) -> Option<[i32; 3]> {
        let [x, y, _] = self.position();
        let point = [x + if self.right { 75 } else { -75 }, y];
        let foot = self.footprint();
        (0..3)
            .find_map(|n| {
                CNRDMap::find_position(point, 30 + n * 10, |a, b| {
                    map.can_place_character(
                        &crate::world::CollisionFootprint {
                            position: [a, b, 0],
                            ..foot
                        },
                        self.data.floating_height,
                        &[],
                    )
                })
            })
            .map(|[a, b]| [a, b, 0])
    }

    /// 870CF0 先消费本次施法标志；控制端发对象，两端都重置云和召唤的独立冷却。
    pub(super) fn advance_vapor(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        map: &CNRDMap,
        now: i32,
    ) -> Result<()> {
        let Some(p) = self.data.vapor.clone() else {
            return Ok(());
        };
        let State::Attack(i) = self.state else {
            return Ok(());
        };
        let slot = self.data.skills[i].index;
        let threshold = match slot {
            2 | 3 => 2,
            4 | 5 => 5,
            _ => return Ok(()),
        };
        if !self.vapor.armed || self.animation.frame.map_or(-1, |f| f as i32) < threshold {
            return Ok(());
        }
        self.vapor.armed = false;
        if slot >= 4 {
            self.vapor.cooldowns[slot - 4] = Some(now);
        }
        if !party.controller {
            return Ok(());
        }
        let [x, y, z] = self.position();
        self.objects
            .install_native_scene(self.identity(), self.objects.snapshot());
        match slot {
            2 => {
                self.native_stationary(
                    player,
                    party,
                    now,
                    self.identity(),
                    p.steam.clone(),
                    [x + if self.right { 60 } else { -60 }, y, z + 60],
                    self.right.into(),
                    0,
                    false,
                )?;
            }
            3 => {
                self.native_moving(
                    player,
                    party,
                    now,
                    &p.bubble,
                    [x + if self.right { 60 } else { -60 }, y, z],
                    self.right,
                    0,
                )?;
            }
            4 => {
                self.native_stationary(
                    player,
                    party,
                    now,
                    self.identity(),
                    p.cloud.clone(),
                    [x, y, z],
                    self.right.into(),
                    0,
                    false,
                )?;
            }
            5 => {
                if let Some(position) = self.vapor_summon_position(map) {
                    let packet = crate::passive_object::native_summon_packet(
                        self.identity(),
                        p.ints[9].try_into()?,
                        self.team(),
                        self.vapor.basis.try_into()?,
                        position,
                        self.right,
                        self.inheritance(),
                        0,
                    )?;
                    self.vapor.circles.push(packet);
                }
            }
            _ => unreachable!(),
        }
        Ok(())
    }
}

impl Battle {
    /// 30514/30515 按固定原生声明验收；15 先于 05 也能安装，不用过时的本地施法帧拒收。
    pub fn receive_vapor_object(
        &mut self,
        sender: u16,
        p: &StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<Option<bool>> {
        if !matches!(p.index, 30514 | 30515) {
            return Ok(None);
        }
        let Some(seat) = self.roster.members.iter().position(|v| *v == Some(sender)) else {
            return Ok(Some(false));
        };
        if sender == self.local_actor()
            || p.identity[0] != passive_network(seat as u8)
            || self.has_object(p.identity)
            || self.summons.retired.contains(&p.identity)
            || !p.direction.horizontal()
            || p.parameter != 0
        {
            return Ok(Some(false));
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            Some(m.identity()) == p.owner
                && m.master() == Some(sender)
                && !m.acknowledged
                && m.data.vapor.is_some()
        }) else {
            return Ok(Some(false));
        };
        let v = m.data.vapor.as_ref().unwrap();
        let def = if p.index as u32 == v.steam.index {
            v.steam.clone()
        } else if p.index as u32 == v.cloud.index {
            v.cloud.clone()
        } else {
            return Ok(Some(false));
        };
        let attack = m.attack_values();
        let owner = m.identity();
        m.objects.install_native_scene(owner, m.objects.snapshot());
        let previous = std::mem::replace(&mut m.objects.remote, true);
        let result = m.objects.create_at_level(
            def,
            p.position.map(f32::from),
            p.direction.initial_right(),
            now,
            0,
        );
        m.objects.remote = previous;
        result?;
        let o = m
            .objects
            .instances
            .last_mut()
            .context("missing vapor object")?;
        o.receive_projectile(p.identity);
        o.inherit_monster(&attack);
        o.set_monster_creator(owner);
        Ok(Some(true))
    }

    /// 水泡的完整 PTL、原创建参数和控制席位全部复算，接收端不重抽方向或目标。
    pub fn receive_vapor_bubble(
        &mut self,
        sender: u16,
        p: &PassiveObjectPacket<ParticleMovement>,
        now: i32,
    ) -> Result<Option<bool>> {
        if p.index != 30513 {
            return Ok(None);
        }
        let Some(seat) = self.roster.members.iter().position(|v| *v == Some(sender)) else {
            return Ok(Some(false));
        };
        if sender == self.local_actor()
            || p.identity[0] != passive_network(seat as u8)
            || self.has_object(p.identity)
            || self.summons.retired.contains(&p.identity)
            || p.secondary != [u16::MAX, 0]
            || !p.data.is_empty()
            || p.parameter != 0
        {
            return Ok(Some(false));
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            m.identity() == p.owner
                && m.master() == Some(sender)
                && !m.acknowledged
                && m.data.vapor.is_some()
        }) else {
            return Ok(Some(false));
        };
        let bubble = m.data.vapor.as_ref().unwrap().bubble.clone();
        if bubble.movement(p.motion.position, p.motion.right, bubble.initial_yaw()?)? != p.motion {
            return Ok(Some(false));
        }
        let attack = m.attack_values();
        let owner = m.identity();
        m.objects.install_native_scene(owner, m.objects.snapshot());
        let previous = std::mem::replace(&mut m.objects.remote, true);
        let result = bubble
            .fire_at_level(
                &mut m.objects,
                now,
                p.motion.position,
                p.motion.right,
                bubble.lifetime().unwrap_or(i32::MAX),
                [0; 2],
                0,
            )
            .map(|_| ());
        m.objects.remote = previous;
        result?;
        let o = m
            .objects
            .instances
            .last_mut()
            .context("missing vapor bubble")?;
        o.receive_projectile(p.identity);
        o.inherit_monster(&attack);
        o.set_monster_creator(owner);
        Ok(Some(true))
    }
}
