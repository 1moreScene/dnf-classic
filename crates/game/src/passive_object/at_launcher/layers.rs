//! 65D6E0、65BD10、65C3A0。OBJ 数组槽与层号来自固定映像，所有图形用公共动画实例。
use crate::global::animation::{GetAnimationFrameIndex, IsEnd};
use crate::global::motion::GetUniformVelocity;
use super::*;

// 65D4E2 和 65D56A 分别读取 DBE638 固定偏移和 DBE678 展开距离。
const BASE: [[i32; 2]; 8] = [
    [3, -50],
    [3, -23],
    [-7, 3],
    [-7, -77],
    [-49, -67],
    [-49, 13],
    [-59, -13],
    [-59, -40],
];
const EXTEND: [[i32; 2]; 8] = [
    [53, -20],
    [53, 20],
    [30, 50],
    [30, -50],
    [-30, -50],
    [-30, 50],
    [-53, 20],
    [-53, -20],
];

/// 65D9B4、65BA20 四根柱按世界 Y 分层。连按通知只重启相应档的电弧和刻度。
pub(super) fn poles(
    stack: &mut Vec<AttachedAnimation>,
    d: &Resources,
    now: i32,
    stage: u8,
) -> Result<()> {
    if stage > GAUGE_EMPTY {
        stack.retain(|a| !d.poles[4].owns(&a.clock));
    }
    for (x, y) in [(290, -30), (200, 45), (100, -30), (10, 45)] {
        let mut add = |i: usize, layer: i32, dy: i32, remove: bool| -> Result<()> {
            let mut a = d.poles[i].start(now, 0.)?;
            a.offset = [x, y + dy];
            a.layer = layer + if y < 0 { -30 } else { 30 };
            a.clock.detach_on_finish = remove;
            stack.push(a);
            Ok(())
        };
        if stage == GAUGE_EMPTY {
            add(0, 0, 0, false)?;
        } else {
            let dy = 8 - i32::from(stage) * 8;
            add(usize::from(stage), 1, dy, true)?;
            add(4, 2, dy, false)?;
            if stage == GAUGE_FULL {
                add(5, 3, 0, false)?;
            }
        }
    }
    Ok(())
}

/// 4BA080 只写时钟实例，不在左右朝向重复创建攻击物件。
fn attach(
    stack: &mut Vec<AttachedAnimation>,
    d: &Resources,
    now: i32,
    slot: usize,
    layer: i32,
    x: i32,
    z: i32,
    remove: bool,
) -> Result<()> {
    let mut a = d.clips[slot].start(now, 0.)?;
    a.offset = [x, z];
    a.layer = layer;
    a.clock.detach_on_finish = remove;
    match slot {
        58..=65 | 70..=73 | 82 | 90 => a.clock.set_flip_type(2),
        57 => a.clock.set_flip_type(3),
        _ => {}
    }
    stack.push(a);
    Ok(())
}

/// 65D739 逐项调用 +108，按原动作引用而非文件名删除同槽全部实例。
fn detach(stack: &mut Vec<AttachedAnimation>, d: &Resources, slots: &[usize]) {
    stack.retain(|a| !slots.iter().any(|&i| d.clips[i].owns(&a.clock)));
}

impl PassiveObject {
    /// 65CC17、65CD7C 读取实际附层的当前帧，保留末帧与结束位。
    pub(super) fn ancient_frame(&self, d: &Resources, index: usize) -> (usize, bool) {
        self.attached
            .iter()
            .find(|a| d.clips[index].owns(&a.clock))
            .map_or((0, false), |a| {
                (
                    GetAnimationFrameIndex(&a.clock).unwrap_or_default(),
                    IsEnd(&a.clock),
                )
            })
    }

    /// 65DA2C 的前后炮架和石块按原层号安装。30 至 37 指向相同文件，各自持有时钟。
    pub(super) fn ancient_body(&mut self, d: &Resources, now: i32) -> Result<()> {
        let a = &mut self.attached;
        for (i, l) in [(3, 1), (4, 2), (5, 1), (6, 2), (7, 10)] {
            attach(a, d, now, i, l, 0, -90, false)?;
        }
        for i in 30..38 {
            attach(a, d, now, i, if i < 34 { -1 } else { 19 }, 0, -90, false)?;
        }
        for i in 8..26 {
            attach(a, d, now, i, 20, 0, 0, i % 2 == 1)?;
        }
        for i in [26, 27] {
            attach(a, d, now, i, 21, 0, 0, true)?;
        }
        self.ancient_sub_offsets(d);
        Ok(())
    }

    /// 65D50D 按帧 8 半程、9…13 全程、14 收回，保留 ANI 自身的 IMAGE POS。
    pub(super) fn ancient_sub_offsets(&mut self, d: &Resources) {
        for a in &mut self.attached {
            if let Some(i) = d.clips[30..38].iter().position(|c| c.owns(&a.clock)) {
                let scale = match GetAnimationFrameIndex(&a.clock) {
                    Some(8) => 0.5,
                    Some(9..=13) => 1.,
                    _ => 0.,
                };
                a.clock.image_position_offset = std::array::from_fn(|axis| {
                    BASE[i][axis] + (EXTEND[i][axis] as f32 * scale) as i32
                });
            }
        }
    }

    /// 65CC45 在出现命中时点亮电量表并挂余下两层烟。
    pub(super) fn ancient_appear(&mut self, d: &Resources, now: i32) -> Result<()> {
        attach(&mut self.attached, d, now, 46, 3, 0, -90, false)?;
        for i in [28, 29] {
            attach(&mut self.attached, d, now, i, 21, 0, -90, true)?;
        }
        Ok(())
    }

    /// 65BD10 的两次绘制各遍历四个副炮，取当帧炮口，切到主炮后 320 毫秒淡出。
    pub(super) fn ancient_sub_lasers(
        &mut self,
        d: &Resources,
        frame: usize,
        now: i32,
        fade: Option<i32>,
    ) -> Result<()> {
        if frame < 10 {
            return Ok(());
        }
        let a = &mut self.attached;
        if fade.is_some_and(|t| t >= 320) {
            detach(a, d, &[38, 39, 40, 41, 42, 43, 44, 45]);
            return Ok(());
        }
        if !a.iter().any(|layer| d.clips[38].owns(&layer.clock)) {
            for i in 0..BASE.len() {
                let layer = if i < 4 { -1 } else { 19 };
                let (x, z) = (0, 0);
                for slot in 38..=41 {
                    attach(a, d, now, slot, layer, x, z, false)?;
                }
            }
        }
        if a.iter()
            .any(|v| d.clips[41].owns(&v.clock) && GetAnimationFrameIndex(&v.clock).is_some_and(|i| i >= 2))
            && !a.iter().any(|v| d.clips[43].owns(&v.clock))
        {
            for i in 0..BASE.len() {
                let layer = if i < 4 { -1 } else { 19 };
                let (x, z) = (0, 0);
                for slot in [42, 43] {
                    attach(a, d, now, slot, layer, x, z, false)?;
                }
                for j in 0..5 {
                    attach(a, d, now, 44, layer, x + 84 + 146 * j, z, false)?;
                }
                attach(a, d, now, 45, layer, x + 84 + 146 * 5, z, false)?;
            }
        }
        // 65BEA0…65BEF1 对每根炮管取当帧的 IMAGE POS。+74、+78 先叠加展开位移。
        let mut muzzle = [[0; 2]; 8];
        for (i, point) in muzzle.iter_mut().enumerate() {
            let sub = a
                .iter()
                .find(|v| d.clips[i + 30].owns(&v.clock))
                .context("missing subbody")?;
            let [x, y] =
                d.muzzle[GetAnimationFrameIndex(&sub.clock).context("missing nozzle frame")?];
            let [dx, dy] = sub.clock.image_position_offset;
            *point = [x + dx + 72, y + dy - 60];
        }
        let t = fade.unwrap_or_default();
        let alpha = GetUniformVelocity(255., 0., t, 320) as u8;
        let mut counts = [0usize; 8];
        for v in a {
            let Some(slot) = d.clips[38..46].iter().position(|clip| clip.owns(&v.clock)) else {
                continue;
            };
            let index = counts[slot];
            counts[slot] += 1;
            let (tube, dx) = match slot + 38 {
                44 => (index / 5, 84 + 146 * (index % 5) as i32),
                45 => (index, 84 + 146 * 5),
                _ => (index, 0),
            };
            let [x, y] = muzzle[tube];
            v.offset = [x + dx, y];
            if slot + 38 <= 42 {
                v.clock.alpha_rate = Some(alpha);
            } else {
                // 65BD6C、65C050 前四束的纵向倍率从 0.8 起，后四束从 1.0 起。
                let rate =
                    crate::random::interpolate_range(if tube < 4 { 0.8 } else { 1. }, 0., t, 320);
                v.clock.setImageRate([1., rate as f32]);
            }
        }
        Ok(())
    }

    /// 65DD12 从 MainFire1 自身的结束位决定主炮首次攻击。
    pub(super) fn ancient_prepare_main(&mut self, d: &Resources, now: i32) -> Result<()> {
        for (slot, l) in [(47, 4), (48, 5), (53, 18), (54, 18)] {
            attach(
                &mut self.attached,
                d,
                now,
                slot,
                l,
                0,
                -90,
                slot == 48 || slot == 54,
            )?;
        }
        Ok(())
    }

    /// 65CF19 起点 330，四段间隔 146，末段不参与碰撞。
    pub(super) fn ancient_main_layers(&mut self, d: &Resources, now: i32) -> Result<()> {
        let a = &mut self.attached;
        detach(a, d, &[46, 53]);
        for (slot, l, x, z) in [
            (49, 5, 0, -90),
            (55, 18, 0, -90),
            (57, -2, 300, -102),
            (68, 3, 0, -90),
            (69, 11, 0, -90),
        ] {
            attach(a, d, now, slot, l, x, z, slot == 49)?;
        }
        for j in 0..4 {
            for (slot, l) in [(58, 16), (59, 17), (66, 17)] {
                attach(a, d, now, slot, l, 330 + j * 146, -102, false)?;
            }
        }
        for (slot, l) in [(60, 16), (61, 17)] {
            attach(a, d, now, slot, l, 330 + 4 * 146, -102, false)?;
        }
        Ok(())
    }

    /// 65C3A0 满蓄附层增加在原主炮上，主体 ATK 与命中历史保持单份。
    pub(super) fn ancient_full_layers(&mut self, d: &Resources, now: i32) -> Result<()> {
        let a = &mut self.attached;
        detach(a, d, &[6, 47, 48, 49]);
        for j in 0..4 {
            let x = 330 + 146 * j;
            for (slot, l, z) in [
                (70, 14, -102),
                (71, 15, -102),
                (78 + j as usize, 17, -187),
                (78 + (j as usize + 2) % 4, 17, -17),
                (82, 17, -102),
            ] {
                attach(a, d, now, slot, l, x, z, false)?;
            }
            attach(
                a,
                d,
                now,
                83 + (j as usize % 2),
                17,
                330 + 126 * j,
                -175 - 73 * j,
                false,
            )?;
            attach(
                a,
                d,
                now,
                85 + (j as usize % 2),
                17,
                330 + 126 * j,
                -5 + 73 * j,
                false,
            )?;
        }
        for (slot, l) in [(72, 14), (73, 15)] {
            attach(a, d, now, slot, l, 330 + 146 * 4, -102, false)?;
        }
        for (slot, l) in [(87, 18), (88, 18), (91, 18), (90, -2)] {
            attach(a, d, now, slot, l, 330, -102, false)?;
        }
        for (slot, l) in [
            (50, 4),
            (51, 5),
            (52, 5),
            (89, 11),
            (92, 12),
            (93, 12),
            (94, 22),
            (95, 23),
        ] {
            attach(a, d, now, slot, l, 0, -90, false)?;
        }
        Ok(())
    }

    /// 65DDC0 立即停止持续光束，切换为无判交的消散层。
    pub(super) fn ancient_end_layers(&mut self, d: &Resources, now: i32, full: bool) -> Result<()> {
        let a = &mut self.attached;
        detach(a, d, &[55, 57, 58, 59, 60, 61, 66, 68, 69, 70, 71, 72, 73]);
        attach(a, d, now, 56, 18, 0, -90, true)?;
        for j in 0..4 {
            for (slot, l) in [(62, 16), (63, 17), (67, 17), (74, 14), (75, 15)] {
                if slot < 74 || full {
                    attach(a, d, now, slot, l, 330 + j * 146, -102, true)?;
                }
            }
        }
        for (slot, l) in [(64, 16), (65, 17), (76, 14), (77, 15)] {
            if slot < 76 || full {
                attach(a, d, now, slot, l, 330 + 146 * 4, -102, true)?;
            }
        }
        Ok(())
    }

    /// 65E500 由独立动画和图形型 PTL 收尾，不为碎片创建新的命中物件。
    pub(super) fn ancient_disappear(&mut self, d: &Resources, now: i32) -> Result<()> {
        let [x, y, z] = self.position();
        let right = self.motion.right;
        let sign = if right { 1 } else { -1 };
        for (i, dx, dy) in [
            (0, 40, 0),
            (2, -100, 40),
            (2, 170, 50),
            (2, -75, -50),
            (2, 130, -40),
        ] {
            let mut effect = d.disappear[i].CreateDrawOnlyObject(now, [x + sign * dx, y + dy, z], right)?;
            if i == 0 {
                effect.depth_offset = 35;
            } else {
                let n = crate::random::next_time_random(None, &mut self.random, &mut || now as u32)
                    % 99;
                effect.scale = crate::random::interpolate_range(0.8, 1.5, n as i32, 100) as f32;
            }
            let b = &d.disappear[i + 1];
            effect.attached.push(AttachedAnimation {
                offset: [0; 2],
                scale: effect.scale,
                ground: false,
                path: b.path.into(),
                clock: b.start(now)?,
                layer: 1,
            });
            self.contact_effects.push(effect);
        }
        self.outputs.push((
            self.id,
            [x + sign * 90, y, z + 70],
            right,
            Command::Particle(
                "passiveobject/character/gunner/particle/ancienttriggerdestroy.ptl".into(),
                [0; 3],
            ),
        ));
        Ok(())
    }
}
