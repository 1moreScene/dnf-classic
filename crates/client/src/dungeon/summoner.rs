//! CNSummonMonsterWithEffect 的前景绘制、出场粒子及声音。交付和计时只读取战斗层。
use dnf_game::global::animation::{GetAnimationFrameIndex, GetFrameStartTime, IsEnd};
use dnf_game::global::motion::GetUniformVelocity;
use super::{Assets, Layer, MapScene, Result, Scene, ensure};
use crate::{audio::SceneAudio, town::mobile::HEIGHT};
use dnf_game::{
    action::Command,
    character::{
        action_effects::FlashScreen,
        equipment_effects::summon::{Summon, Summons},
    },
    jobs::player::PlayerCharacter,
    particle_scene::GraphicSource,
};
use dnf_pvf::{
    Archive,
    ui::{Control, Parameters},
};
use std::collections::BTreeSet;

const DOOR_GROUP: i32 = 0x2710;

#[derive(Default)]
pub(super) struct CircleEffects {
    loops: BTreeSet<[u16; 2]>,
    flashes: Vec<FlashScreen>,
}

impl CircleEffects {
    /// 6BE2E3…6BE49F 单次事件属于 15h 的阵；房间移除或打断时也按 6BD766 停止旧声音组。
    pub(super) fn update(
        &mut self,
        summons: &mut Summons,
        world: &MapScene,
        actor: &mut PlayerCharacter,
        pvf: &Archive,
        audio: &mut SceneAudio,
        now: i32,
    ) -> Result<()> {
        self.flashes.retain(|f| f.sample(now).is_some());
        self.loops.retain(|id| {
            let alive = summons.0.iter().any(|s| s.circle_identity() == Some(*id));
            if !alive {
                audio.object_sound_group(*id, 0, DOOR_GROUP, None);
            }
            alive
        });
        for summon in &mut summons.0 {
            if summon.circle_effect != 6 {
                continue;
            }
            let Some(id) = summon.circle_identity() else {
                continue;
            };
            let [x, y, z] = summon.position;
            if summon.take_appear_event() {
                let particle = GraphicSource::load(pvf, "monster/casillas/particle/appear.ptl")?;
                actor
                    .particles
                    .emit_at(&particle, [x, y, z + 100], summon.right, now)?;
                // 600FCE 的宽 150 取半，竖向从脚底向上延伸 200。仅在创建时检查相交。
                let view = world.screen_view();
                let [sx, sy] = world.screen_position(summon.position, Layer::Normal);
                if (view.left - 75..view.left + view.width + 75).contains(&sx)
                    && (0..HEIGHT + 200).contains(&sy)
                {
                    self.flashes.push(FlashScreen {
                        origin: summon.position,
                        start: now,
                        spans: [150, 0, 150],
                        rgba: [255, 255, 255, 130],
                        effect: 2,
                        layer: Layer::Cover,
                    });
                }
                actor.objects.outputs.push((
                    summon.id,
                    summon.position,
                    summon.right,
                    Command::Shake([3, 160]),
                ));
            }
            for tag in summon.take_sounds() {
                if tag == "CASILLAS_DOOR_CLOSE" && self.loops.remove(&id) {
                    audio.object_sound_group(id, x, DOOR_GROUP, None);
                }
                let group = if tag == "BOODONG_CIRCLE_LOOP" {
                    self.loops.insert(id);
                    DOOR_GROUP
                } else {
                    -1
                };
                audio.object_sound_group(id, x, group, Some(tag));
            }
        }
        Ok(())
    }

    /// 600F60 的场景闪屏已在创建时检查视口，离开来源物件后仍独立衰减。
    pub(super) fn extend_flashes(&mut self, effects:impl Iterator<Item=FlashScreen>){
        self.flashes.extend(effects);
    }

    /// 6011F0 在屏幕层按原 ANI 时间取样。绘制和重绘都不重新启动粒子或声音。
    pub(super) fn draw_flashes(&self, scene: &mut Scene, now: i32) {
        for flash in &self.flashes {
            if let Some(color) = flash.sample(now)
                && color[3] != 0
            {
                scene
                    .flashes
                    .push((flash.layer.draw_order(), flash.effect, color));
            }
        }
    }
}

/// 6BD780…6BD91B 主体之后、前层之前，先裁剪并绘制两套独立 Move，再绘制门的 Normal2。
pub(super) fn draw_door(
    summon: &Summon,
    scene: &mut Scene,
    assets: &mut Assets,
    [x, y]: [i32; 2],
) -> Result<()> {
    ensure!(summon.circle.len() == 5, "incomplete Casillas door");
    let view = scene.screen_view();
    let mut draw = |layer: usize, at: [i32; 2], clip: Option<[i32; 4]>| -> Result<()> {
        let (path, clock) = &summon.circle[layer];
        if IsEnd(clock) {
            return Ok(());
        }
        let id = scene.add_control(
            Control::new(
                format!("summon-door-{}-{layer}", summon.id),
                at,
                Parameters::Animation {
                    path: (*path).to_owned(),
                },
            )?,
            assets,
        )?;
        scene.sync_game_animation(id, clock, !summon.right, 1.)?;
        if clip.is_some() {
            scene.set_clip(id, clip)?;
        }
        Ok(())
    };
    let main = &summon.circle[0].1;
    draw(0, [x, y], None)?;
    if !summon.in_battle && GetAnimationFrameIndex(main).is_some_and(|frame| frame >= 12) {
        let sign = if summon.right { 1 } else { -1 };
        let start = GetFrameStartTime(main, 12);
        let elapsed = main.frame_start_ms + main.frame_elapsed_ms() - start;
        let duration = GetFrameStartTime(main, 14) - start;
        let current = GetUniformVelocity(
            (x - sign * 35) as f32,
            (x + sign * 100) as f32,
            elapsed,
            duration);
        // 549050 按屏幕矩形裁剪。Scene::set_clip 取相对原点，右边界随实际宽屏变化。
        let (left, right) = if summon.right {
            (x - 10, view.left + view.width)
        } else {
            (view.left, x + 10)
        };
        let clip = Some([left - current, -y, (right - left).max(0), HEIGHT]);
        draw(3, [current, y], clip)?;
        draw(4, [current, y], clip)?;
    }
    draw(2, [x, y], None)?;
    draw(1, [x, y], None)
}
