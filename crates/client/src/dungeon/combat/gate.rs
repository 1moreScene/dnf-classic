//! 普通地下城 54F0A0 的过门判定。每次更新只消费 54F994 跳转表的一个分支。
use dnf_game::global::object::IsBoss;
use super::{Assets, Direction, MoveMap, RoomCombat, Scene};
use crate::{dungeon::gauge::COMBO, layout::image};
use anyhow::Result;
use dnf_game::dungeon::PathGate;

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    #[default]
    Entering,
    Ready,
    Waiting(i32),
    Loot(i32),
    Leaving,
}

pub(super) type Positions = [Option<[i32; 2]>; 4];

#[derive(Default)]
pub(super) struct Passage {
    phase: Phase,
    pub(super) directions: [Option<Direction>; 4],
    last_request: Option<i32>,
}

impl Passage {
    /// 549EF8、54F118 在装图及战斗中阻止出生点直接折返。
    pub(super) fn locked(&self) -> bool {
        self.phase == Phase::Entering
    }

    /// 54F252 按方向统计存活队员。只有严格超过前一最大值才更换目标，角色提示各自独立。
    fn advance<'a>(
        &mut self,
        gates: &'a [PathGate],
        positions: Positions,
        now: i32,
        has_drop: impl FnOnce(&PathGate) -> bool,
    ) -> Option<&'a PathGate> {
        let alive = positions.iter().flatten().count();
        self.directions.fill(None);
        let mut selected = None;
        let mut most = 0;
        for gate in gates.iter().filter(|g| g.destination.is_some()) {
            let mut count = 0;
            for (seat, pos) in positions.iter().enumerate() {
                if pos.is_some_and(|p| gate.contains(p)) {
                    count += 1;
                    if !self.locked() {
                        self.directions[seat] = Some(gate.direction);
                    }
                }
            }
            if count > most {
                most = count;
                selected = Some(gate);
            }
        }
        let majority = most > alive / 2;
        self.phase = match self.phase {
            Phase::Entering if majority => Phase::Entering,
            Phase::Entering => Phase::Ready,
            Phase::Ready | Phase::Waiting(_) if alive != 0 && most == alive => Phase::Loot(now),
            Phase::Ready | Phase::Waiting(_) if !majority => Phase::Ready,
            Phase::Ready => Phase::Waiting(now),
            Phase::Waiting(start) if now.wrapping_sub(start) > 5000 => Phase::Loot(now),
            Phase::Waiting(start) => Phase::Waiting(start),
            // 54F37A、54F678 只在过半时检查所选门，地面实例的件数不延长时钟。
            Phase::Loot(start) => {
                if majority && now.wrapping_sub(start) <= 2000 && selected.is_some_and(has_drop) {
                    Phase::Loot(start)
                } else {
                    Phase::Leaving
                }
            }
            Phase::Leaving => return selected,
        };
        None
    }

    /// 5491A0 仅在状态 2 取整秒，严格到达五秒时仍可画一帧零。
    fn countdown(&self, now: i32) -> Option<i32> {
        let Phase::Waiting(start) = self.phase else {
            return None;
        };
        Some(5 - now.wrapping_sub(start).clamp(0, 5000) / 1000)
    }
}

impl RoomCombat {
    /// 54F6AB、48FE10 由队长提交当帧方向及自己的坐标。队长本人可以在门外。
    pub(super) fn gate_request(
        &mut self,
        gates: &[PathGate],
        positions: Positions,
        local: [i32; 2],
        now: i32,
    ) -> Option<MoveMap> {
        if !self.battle.open()
            || self.cleared
            || self.battle.monsters.iter().any(|m| {
                m.is_map_monster() && m.hostile && IsBoss(m.info.monster_type)
            })
            || self
                .battle
                .apcs
                .iter()
                .any(|a| a.hostile() && IsBoss(a.info.monster_type))
        {
            self.passage = Passage::default();
            return None;
        }
        let leaving = self.passage.phase == Phase::Leaving;
        let gate = self.passage.advance(gates, positions, now, |g| {
            Self::drop_in_gate(&self.ground, g)
        });
        if !leaving
            || self.moving
            || !self.battle.is_host()
            || self
                .passage
                .last_request
                .is_some_and(|t| now.wrapping_sub(t) < 1000)
        {
            return None;
        }
        // 48FE59..48FE69 先重启发送间隔，48FF00 随后才排除方向 4。
        self.passage.last_request = Some(now);
        let position = gate?.destination?.map(|v| v as u8);
        self.moving = true;
        Some(MoveMap {
            position,
            actor_position: local.map(|v| v as u32),
            value_490033: 0,
            values_54: Default::default(),
            values_6c: Default::default(),
            random: rand::random(),
        })
    }

    /// 4E6D99 以各角色自己的对象时钟切换两帧，沿用姓名所在的角色投影和层次。
    pub(in crate::dungeon) fn draw_gate_direction(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        seat: u8,
        [x, y]: [i32; 2],
        elapsed: i32,
    ) -> Result<()> {
        if let Some(Some(direction)) = self.passage.directions.get(usize::from(seat)) {
            let frame = 75 + 2 * *direction as i32 + ((elapsed as u32 / 250) & 1) as i32;
            image(
                scene,
                assets,
                &format!("gate-direction-{seat}"),
                "interface/popup.img",
                frame,
                [x + 10, y - 10],
            )?;
        }
        Ok(())
    }

    /// 离屏回放读取与绘制器相同的时钟。
    pub(in crate::dungeon) fn gate_countdown(&self, now: i32) -> Option<i32> {
        self.passage.countdown(now)
    }

    /// 54EFFE、55014E、BB6AA3 把非负数字映射到基帧 122 之后，坐标不跟随镜头。
    pub(in crate::dungeon) fn draw_gate_countdown(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        now: i32,
    ) -> Result<()> {
        if let Some(seconds) = self.gate_countdown(now) {
            image(
                scene,
                assets,
                "gate-countdown",
                COMBO,
                123 + seconds,
                [285, 220],
            )?;
        }
        Ok(())
    }

    /// 单人地图用例先站到所有门外，再进入目标矩形，推进到命令提交帧。
    #[cfg(test)]
    pub(super) fn walk_to_gate(&mut self, gates: &[PathGate], at: [i32; 2]) -> Option<MoveMap> {
        let outside = [i32::MIN; 2];
        self.gate_request(gates, [Some(outside), None, None, None], outside, 0);
        (1..=3).find_map(|now| self.gate_request(gates, [Some(at), None, None, None], at, now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{canvas::Canvas, font::Font};
    use dnf_protocol::party::Party;
    use dnf_pvf::ui::Parameters;

    const OUT: Option<[i32; 2]> = Some([400, 200]);
    const AT: Option<[i32; 2]> = Some([100, 200]);

    /// 使用同一平面点及原左门半开区间，不依赖地图随机抽选。
    fn left() -> PathGate {
        PathGate {
            direction: Direction::Left,
            position: AT.unwrap(),
            object: 0,
            destination: Some([0, 0]),
        }
    }

    /// 按原版逐帧用例复核入场、平票、失去多数、两段时钟和状态 4 重选方向。
    #[test]
    fn wait_and_loot() {
        let gates = [
            left(),
            PathGate {
                direction: Direction::Right,
                position: [800, 200],
                destination: Some([2, 0]),
                object: 0,
            },
        ];
        let mut p = Passage::default();
        let right = Some([750, 200]);
        let partial = [AT, AT, AT, OUT];
        p.advance(&gates, partial, 0, |_| false);
        assert!(p.locked());
        assert_eq!(p.directions, [None; 4]);
        p.advance(&gates, [OUT; 4], 1, |_| false);
        p.advance(&gates, [AT, AT, right, right], 2, |_| false);
        assert_eq!(p.phase, Phase::Ready);
        assert_eq!(p.directions[2], Some(Direction::Right));
        p.advance(&gates, partial, 3, |_| true);
        assert_eq!(p.countdown(3), Some(5));
        p.advance(&gates, [AT, OUT, None, None], 6000, |_| false);
        assert_eq!(p.phase, Phase::Ready);
        p.advance(&gates, partial, 6100, |_| true);
        p.advance(&gates, partial, 11100, |_| true);
        assert_eq!(p.countdown(11100), Some(0));
        p.advance(&gates, partial, 11101, |_| true);
        assert_eq!(p.countdown(11101), None);
        p.advance(&gates, partial, 13101, |_| true);
        assert_eq!(p.phase, Phase::Loot(11101));
        assert!(p.advance(&gates, partial, 13102, |_| true).is_none());
        assert_eq!(p.phase, Phase::Leaving);
        assert!(p.advance(&gates, [OUT; 4], 13103, |_| true).is_none());
        let g = p
            .advance(&gates, [OUT, right, None, None], 13104, |_| true)
            .unwrap();
        assert_eq!(g.direction, Direction::Right);
    }

    /// 用实际地图与角色图层检查气泡、数字和提交席位，两个绘制区域均须产生像素。
    #[test]
    fn party_gate_pixels() -> Result<()> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
        let mut assets = Assets::open(&root)?;
        let (mut room, _active) = crate::dungeon::meteor_test::setup(&mut assets, 0)?;
        let mut font = Font::new(assets.font()?)?;
        let gates = [left()];
        let local = OUT.unwrap();
        let party = Party {
            id: 1,
            title: 0,
            capacity: 4,
            members: [Some(1), Some(2), None, Some(4)],
            leader: 0,
        };
        room.combat.battle.monsters.clear();
        room.combat.battle.install_control(2, Some(party), 0);
        let partial = [OUT, AT, None, AT];
        let combat = &mut room.combat;
        combat.gate_request(&gates, [OUT, OUT, None, OUT], local, 0);
        combat.gate_request(&gates, partial, local, 1);
        for (now, digit, bubble) in [
            (1, 128, 75),
            (251, 128, 76),
            (1001, 127, 75),
            (5001, 123, 75),
        ] {
            let mut scene = room
                .world
                .scene_with_objects(&mut assets, &[], |_, _, _| Ok(()))?;
            combat.draw_gate_direction(&mut scene, &mut assets, 1, [100, 130], now - 1)?;
            combat.draw_gate_countdown(&mut scene, &mut assets, now)?;
            let mut canvas = Canvas::mobile()?;
            scene.render(&mut assets, &mut font, &mut canvas)?;
            for (name, frame, pos, w, h) in [
                ("gate-countdown", digit, [285, 220], 66, 62),
                ("gate-direction-1", bubble, [110, 120], 23, 18),
            ] {
                let id = scene.find(name)?;
                assert_eq!(scene.state(id)?.position, pos);
                assert!(
                    matches!(&scene.specs[id.index()], Parameters::Image(img) if img.sprite.frame == frame)
                );
                scene.set_visible(id, false)?;
                let mut without = Canvas::mobile()?;
                scene.render(&mut assets, &mut font, &mut without)?;
                let [x, y] = pos.map(|v| v as usize);
                assert!((y..y + h).any(|row| {
                    let a = row * canvas.width + x + canvas.ime_origin_x() as usize;
                    canvas.pixels[a..a + w] != without.pixels[a..a + w]
                }));
                scene.set_visible(id, true)?;
            }
        }
        for now in 5002..=5004 {
            assert!(combat.gate_request(&gates, partial, local, now).is_none());
        }
        combat
            .battle
            .retain_control(Some(Party { leader: 1, ..party }));
        assert!(combat.gate_request(&gates, [OUT; 4], local, 5005).is_none());
        assert!(
            combat
                .gate_request(&gates, [AT, OUT, None, AT], local, 6004)
                .is_none()
        );
        let cmd = combat
            .gate_request(&gates, [AT, OUT, None, AT], local, 6005)
            .unwrap();
        assert_eq!(cmd.actor_position, [400, 200]);
        assert_eq!(cmd.position, [0, 0]);
        assert!(combat.gate_request(&gates, partial, local, 7006).is_none());
        Ok(())
    }
}
