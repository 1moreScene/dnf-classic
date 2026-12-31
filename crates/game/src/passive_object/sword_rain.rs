//! 608DB0 的 30567，命中重置与独立剑影各自使用原周期计时器。
use super::*;
use crate::interval_timer::IntervalTimer;

pub(super) struct Timers {
    hits: IntervalTimer,
    effects: IntervalTimer,
}

pub(super) struct Clips {
    pairs: Vec<(EffectClip, AttachedClip)>,
    hall: Vec<AttachedClip>,
    slash: AttachedClip,
}

impl Clips {
    /// 6D0E8F…6D0FC7 按两个方向及各三种编号读取原图形组。在 OBJ 模板中只装载一次。
    pub(super) fn load(
        pvf: &Archive,
        owner: &str,
        doc: &PassiveObjectDocument,
    ) -> Result<Box<Self>> {
        let [interval, count, width, depth, ..] = doc.int_data.as_slice() else {
            anyhow::bail!("missing sword rain data")
        };
        ensure!(
            *interval > 0 && *count > 0 && *width >= 2 && *depth > 0,
            "invalid sword rain data"
        );
        let mut pairs = Vec::new();
        let mut hall = Vec::new();
        for (kind, bodies) in [
            (
                "vertical",
                [
                    "passiveobject/monster/casillas/animation/swordrain/verticaldodge1.ani",
                    "passiveobject/monster/casillas/animation/swordrain/verticaldodge2.ani",
                    "passiveobject/monster/casillas/animation/swordrain/verticaldodge3.ani",
                ],
            ),
            (
                "slant",
                [
                    "passiveobject/monster/casillas/animation/swordrain/slantdodge1.ani",
                    "passiveobject/monster/casillas/animation/swordrain/slantdodge2.ani",
                    "passiveobject/monster/casillas/animation/swordrain/slantdodge3.ani",
                ],
            ),
        ] {
            for (n, body) in bodies.into_iter().enumerate() {
                let normal = format!("animation/swordrain/{kind}normal{}.ani", n + 1);
                pairs.push((
                    EffectClip::load(pvf, body)?,
                    AttachedClip::load(pvf, owner, &normal, 0, -1)?,
                ));
            }
            hall.push(AttachedClip::load(
                pvf,
                owner,
                &format!("animation/swordrain/{kind}hall.ani"),
                0,
                -2,
            )?);
        }
        Ok(Box::new(Self {
            pairs,
            hall,
            slash: AttachedClip::load(pvf, owner, "animation/swordrain/slash.ani", 0, 1)?,
        }))
    }
}

impl PassiveObject {
    /// 6D11C0 先检查攻击间隔，再更新剑影。末次重置后保留完整间隔，观察席等 17h。
    pub(super) fn advance_sword_rain(
        &mut self,
        now: i32,
        effects: &mut Vec<WorldAnimation>,
    ) -> Result<()> {
        let def = self.definition.clone();
        let factory::Class::CNSwordRain(clips) = &def.class else {
            return Ok(());
        };
        let n = &def.document.int_data;
        let timer = self.sword_rain.get_or_insert_with(|| {
            Box::new(Timers {
                hits: IntervalTimer::new(n[0], n[1] - 1, false, false),
                effects: IntervalTimer::new(70, -1, true, true),
            })
        });
        if timer.hits.isOnEvent(now) {
            self.history.reset_for_attack();
        }
        if timer.hits.count() == timer.hits.getEventMaxCount() {
            let end = timer.hits.getLastEventTime().unwrap().wrapping_add(n[0]);
            if now >= end && self.native_controls() {
                self.destroy()?;
            }
            return Ok(());
        }
        if !timer.effects.isOnEvent(now) {
            return Ok(());
        }
        let positive = timer.effects.count() % 2 == 0;
        let mut draw =
            || crate::random::next_time_random(None, &mut self.random, &mut || now as u32);
        let kind = usize::from(draw() % 3 != 0);
        let (body, normal) = &clips.pairs[kind * 3 + (draw() % 3) as usize];
        let rotation =
            crate::random::interpolate_range(-0.7, 0.7, (draw() % 100) as i32, 99) as f32;
        let dx = draw() as i32 % (n[2] / 2);
        let dy = draw() as i32 % n[3] - n[3] / 2;
        let right = draw() % 2 != 0;
        let [x, y, _] = self.position();
        let mut graphic =
            body.CreateDrawOnlyObject(now, [x + if positive { dx } else { -dx }, y + dy, 0], right)?;
        let mut ground = clips.hall[kind].start(now, 0.)?;
        ground.ground = true;
        let mut slash = clips.slash.start(now, rotation)?;
        slash.offset = [0, -60];
        graphic
            .attached
            .extend([normal.start(now, 0.)?, ground, slash]);
        effects.push(graphic);
        Ok(())
    }
}
