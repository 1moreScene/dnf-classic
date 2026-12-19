//! 641160、640640。范围、扫描时钟、属性和附层均由场地对象持有。
use super::*;
use crate::character::equipment_effects::{AuraActor, CNRDAuraModule};
use dnf_pvf::equipment::{ChangeStatus, ItemAura};

pub(super) struct Field {
    pub(super) aura: CNRDAuraModule,
    second: ChangeStatus,
    enemy: bool,
    duration: i32,
    phase: u8,
    scale: f32,
}
impl PassiveObject {
    /// 6411D6 普通地下城以等级列 0、2 提供力量和智力，列 1 为生命周期。
    pub(crate) fn install_khazan(
        &mut self,
        radius: i32,
        first: i32,
        second: i32,
        duration: i32,
    ) -> Result<()> {
        let factory::Class::Khazan(clips) = &self.definition.class else {
            anyhow::bail!("missing khazan class")
        };
        let change = |kind, value| ChangeStatus {
            kind,
            percent: false,
            value: value as f32,
        };
        // 641368、5C1E00 普戾蒙降低异常抗性和魔防。卡赞提高力量和智力。
        let enemy = self.definition.index == 20013;
        let (first, second) = if enemy {
            (change(26, -first), change(32, -second))
        } else {
            (change(0, first), change(1, second))
        };
        let spawn = self.motion.spawn.at;
        ensure!(duration > 0 && radius >= 0, "invalid khazan");
        self.khazan = Some(Box::new(Field {
            aura: CNRDAuraModule::new(
                ItemAura {
                    radius,
                    change: first,
                },
                None,
                Some(spawn.wrapping_add(duration)),
            ),
            second,
            enemy,
            duration,
            phase: 0,
            scale: radius as f32 * (1. / 233.),
        }));
        for clip in &clips[..4] {
            self.attached.push(clip.start(spawn, 0.)?);
        }
        self.class_sound(if enemy { "GHOST_BREMEN" } else { "GHOST_KAJAN" });
        Ok(())
    }
    /// 641491 取第四层时长，6414BE 从到期时刻减去消失动画时长。
    pub(super) fn update_khazan(&mut self, now: i32) -> Result<()> {
        let factory::Class::Khazan(clips) = &self.definition.class else {
            return Ok(());
        };
        let Some(field) = &mut self.khazan else {
            return Ok(());
        };
        let age = now.wrapping_sub(self.motion.spawn.at);
        if age >= field.duration {
            return self.destroy();
        }
        if field.phase == 0 && age >= clips[3].clip.duration_ms() {
            self.attached
                .retain(|e| e.path != clips[2].path && e.path != clips[3].path);
            self.attached.push(clips[4].start(now, 0.)?);
            field.phase = 1;
        }
        if field.phase == 1 && age >= field.duration - clips[5].clip.duration_ms() {
            self.attached.retain(|e| e.path != clips[4].path);
            self.attached.push(clips[5].start(now, 0.)?);
            field.phase = 2;
        }
        Ok(())
    }
    /// 6413E2 只有场地四层乘半径倍率。
    pub fn field_scale(&self, path: &str) -> Option<f32> {
        let factory::Class::Khazan(clips) = &self.definition.class else {
            return None;
        };
        clips[2..]
            .iter()
            .any(|c| c.path == path)
            .then_some(self.khazan.as_ref()?.scale)
    }
    /// 6412AD 本类扫描间隔为 100，两个属性共享同一批成员。
    pub(super) fn scan_khazan(&mut self, now: i32, team: u16, actors: &[AuraActor]) {
        let point = AuraActor {
            identity: self.local_identity(),
            position: self.position(),
            team,
            excluded: false,
        };
        if let Some(field) = &mut self.khazan {
            field.aura.scan_relation(now, point, actors, 100, field.enemy);
        }
    }
}
impl ObjectWorld {
    /// 640980、640B2B 对同类阵比较力量，整组替换，防止多个施法者的数值相加。
    pub(crate) fn collect_khazan(
        &self,
        best: &mut std::collections::BTreeMap<(Identity, bool), [ChangeStatus; 2]>,
    ) {
        for f in self
            .instances
            .iter()
            .filter(|o| !o.dead)
            .filter_map(|o| o.khazan.as_ref())
        {
            for &target in &f.aura.members {
                if best
                    .get(&(target, f.enemy))
                    .is_none_or(|pair| pair[0].value.abs() < f.aura.aura.change.value.abs())
                {
                    best.insert((target, f.enemy), [f.aura.aura.change.clone(), f.second.clone()]);
                }
            }
        }
    }
}
