//! 51F090 按父对象前后插入普通层。521B70、522D96 以其坐标为原点跟随。
use dnf_game::global::animation::{CreateAnimation, IsEnd, ProcAnimation};
use crate::{
    assets::Assets,
    scene::{ControlId, Scene},
};
use anyhow::Result;
use dnf_game::animation::CNRDAnimation;
use dnf_game::{
    particle::Emitter,
    particle_scene::{GraphicSource, ParticleScene},
};
use dnf_pvf::ui::{Control, Parameters};
use std::cell::Cell;
use std::sync::Arc;

struct AttachedAnimation {
    path: &'static str,
    behind: bool,
    clock: CNRDAnimation,
    control: Cell<Option<ControlId>>,
}

#[derive(Default)]
pub(super) struct AttachedAnimations {
    animations: Vec<AttachedAnimation>,
    pub(super) costume: Option<super::disguise::Costume>,
    costume_sound: bool,
    change: Option<ClassChange>,
}

/// 4B8D00 每个城镇对象有三个发射时钟，与重复创建的穿戴动作无关。
struct ClassChange {
    start: u64,
    sound: bool,
    sources: Vec<(Arc<GraphicSource>, Option<Emitter>)>,
    job: u8,
    growth: u8,
}

impl super::TownScene {
    /// 4B73C2..4B778F 本人动画到时后只交付一次窗口参数。
    pub(crate) fn take_class_change(&mut self, now: u64) -> Option<(u8, u8)> {
        self.effects.take_change(now)
    }

    /// 4B9D20 和 4B9740 使用同种父对象，按指定顺序向本机城镇角色挂接。
    pub(crate) fn attach_local_animations(
        &mut self, assets: &mut Assets, now: u64, layers: &[(&'static str, bool)],
    ) -> Result<()> {
        self.effects.attach(assets, now, layers)
    }
}

impl AttachedAnimations {
    /// 4B2FBC、4B3205、4B3300 仅在外观切换时重启 WarpCloud 和 HWANSU_OUT。
    pub(super) fn set_disguise(&mut self, assets: &mut Assets, target: dnf_protocol::town::Disguise, now: u64) -> Result<bool> {
        const CLOUD: &str = "Character/Mage/Effect/Animation/WarpCloud.ani";
        if self.costume.as_ref().map_or(Default::default(), |c| c.target) == target {
            return Ok(false);
        }
        let next = super::disguise::Costume::load(assets, target)?;
        let mut clock = CreateAnimation(assets.game_animation(CLOUD)?, now as i32)?;
        ProcAnimation(&mut clock, now as i32)?;
        self.animations.retain(|a| a.path != CLOUD);
        self.animations.push(AttachedAnimation {
            path: CLOUD, behind: false, clock, control: Cell::new(None),
        });
        self.costume = next;
        self.costume_sound = true;
        Ok(true)
    }

    /// 4B78D0 比较已有对象的成长字段，排除首次载入和重复身份通知。
    pub(super) fn change(
        &mut self,
        assets: &mut Assets,
        old: u8,
        actor: &dnf_protocol::Character,
        now: u64,
    ) -> Result<bool> {
        if old & 0x7f == actor.growth & 0x7f || actor.grow_type() == 0 {
            return Ok(false);
        }
        assets.mount("class-change-resources.json")?;
        let mut sources = Vec::new();
        for i in 1..=3 {
            let path = format!("common/commoneffect/particle/classchange{i:02}.ptl");
            sources.push((GraphicSource::load(&assets.pvf, &path)?, None));
        }
        self.change = Some(ClassChange {
            start: now,
            sound: true,
            sources,
            job: actor.job,
            growth: actor.growth,
        });
        Ok(true)
    }

    /// 4B7308 按角色脚底发射，已发出的粒子继续由地图管理寿命。
    pub(super) fn emit_change(
        &mut self,
        particles: &mut ParticleScene,
        now: u64,
        point: [i32; 3],
    ) -> Result<bool> {
        let Some(change) = &mut self.change else {
            return Ok(false);
        };
        let mut changed = false;
        for (source, clock) in &mut change.sources {
            let emitter = clock.get_or_insert_with(|| particles.emitter(change.start as i32));
            changed |= particles.emit_following(source, emitter, point, now as i32, None)?;
        }
        Ok(changed)
    }

    /// 4B73C2 比较从状态切换起算的 0x514 毫秒，移除时钟不会删除已生成的粒子。
    pub(super) fn take_change(&mut self, now: u64) -> Option<(u8, u8)> {
        if now < self.change.as_ref()?.start + 0x514 {
            return None;
        }
        self.change.take().map(|change| (change.job, change.growth))
    }

    /// 424E7C..424EBA 只比较已有对象的前后等级，一次跨级也只调用一次 4B9740。
    pub(super) fn level_up(
        &mut self,
        assets: &mut Assets,
        old: u8,
        new: u8,
        now_ms: u64,
    ) -> Result<bool> {
        if old == 0 || new <= old {
            return Ok(false);
        }
        assets.mount("town-level-up-resources.json")?;
        // 51F1C5 在父对象前插入 Blast1，后插入的 Blast2 位于父对象与 LevelUp 之间。
        self.attach(assets, now_ms, &[
            ("Common/CommonEffect/Animation/Blast1.ani", true),
            ("Common/CommonEffect/Animation/Blast2.ani", false),
            ("Common/CommonEffect/Animation/LevelUp.ani", false),
        ])?;
        Ok(true)
    }

    /// 51F090、521B70 在角色脚下按绘制顺序挂接，每个 ANI 保有自己的寿命。
    fn attach(&mut self, assets: &mut Assets, now_ms: u64, layers: &[(&'static str, bool)]) -> Result<()> {
        for &(path, behind) in layers {
            let mut clock = CreateAnimation(assets.game_animation(path)?, now_ms as i32)?;
            ProcAnimation(&mut clock, now_ms as i32)?;
            self.animations.push(AttachedAnimation {
                path,
                behind,
                clock,
                control: Cell::new(None),
            });
        }
        Ok(())
    }

    /// 原对象独立计时。直接同步已有控件的帧内插值，只有对象结束才需要重排场景。
    pub(super) fn advance(&mut self, scene: &mut Scene) -> Result<bool> {
        if std::mem::take(&mut self.costume_sound) {
            scene.audio.play("HWANSU_OUT");
        }
        let mut ended = false;
        if let Some(change) = &mut self.change
            && std::mem::take(&mut change.sound)
        {
            scene.audio.play("JOB_CONVERTER");
        }
        for effect in &mut self.animations {
            ProcAnimation(&mut effect.clock, scene.elapsed_ms as i32)?;
            if IsEnd(&effect.clock) {
                ended = true;
            } else if let Some(id) = effect.control.get() {
                scene.sync_game_animation(id, &effect.clock, false, 1.)?;
            }
        }
        if ended {
            self.animations.retain(|effect| !IsEnd(&effect.clock));
        }
        Ok(ended)
    }

    /// 重建时只更新场景控件和脚底坐标。动画时钟随角色保留，离场随角色释放。
    pub(super) fn draw(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        prefix: &str,
        position: [i32; 2],
        behind: bool,
    ) -> Result<()> {
        for (index, effect) in self
            .animations
            .iter()
            .enumerate()
            .filter(|(_, effect)| effect.behind == behind)
        {
            let id = scene.add_control(
                Control::new(
                    format!("{prefix}-effect-{index}"),
                    position,
                    Parameters::Animation {
                        path: effect.path.into(),
                    },
                )?,
                assets,
            )?;
            scene.sync_game_animation(id, &effect.clock, false, 1.)?;
            effect.control.set(Some(id));
        }
        Ok(())
    }
}
