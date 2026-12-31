//! 4E0560 普通施法选人界面，四方向共用角色预览及原版技能图标。
use dnf_game::global::object::IsMyControlObject;
use dnf_game::global::skill::GetSkill;
use super::*;
use crate::{appearance::AppearanceMotion, layout::image};
use dnf_game::jobs::common::PersonalCast;

/// D28464..D284B4 依次为头像框和方向键的偏移与帧号，顺序为左、右、上、下。
const FACE: [[i32; 2]; 4] = [[-72, -15], [41, -15], [-15, -72], [-15, 41]];
const KEY: [[i32; 2]; 4] = [[-39, -11], [16, -11], [-11, -39], [-11, 16]];
const FRAMES: [i32; 4] = [1, 2, 0, 3];

/// 4E05F1 限制在可视区。4E0735 等距时仍点亮图像，实际确认走 4ED814。
fn draw<'a>(
    scene: &mut Scene,
    assets: &mut Assets,
    point: [i32; 2],
    cast: &PersonalCast,
    icon: Option<&(String, i32)>,
    character: impl Fn([u16; 2]) -> Option<&'a Character>,
) -> Result<()> {
    let view = scene.screen_view();
    let x = point[0].clamp(view.left + 80, view.left + view.width - 80);
    let y = (point[1] - 70).clamp(80, 330);
    if let Some((path, frame)) = icon {
        image(
            scene,
            assets,
            "personal-cast-icon",
            path,
            *frame,
            [x - 14, y - 14],
        )?;
    }
    for (i, target) in cast.targets.iter().enumerate() {
        let Some((identity, distance)) = target else {
            continue;
        };
        let Some(actor) = character(*identity) else {
            continue;
        };
        let enabled = cast.range == 0 || *distance <= cast.range;
        let arrow = image(
            scene,
            assets,
            &format!("personal-cast-key-{i}"),
            "character/common/personalcast/keyboard.img",
            FRAMES[i] + if enabled { 4 } else { 0 },
            [x + KEY[i][0], y + KEY[i][1]],
        )?;
        if !enabled {
            scene.set_alpha(arrow, 178)?;
        }
        let [dx, dy] = FACE[i];
        let rect = [x + dx + 5, y + dy + 5, 21, 21];
        image(
            scene,
            assets,
            &format!("personal-cast-back-{i}"),
            "character/common/personalcast/back.img",
            0,
            [rect[0], rect[1]],
        )?;
        AppearanceMotion::add_preview_rect(
            scene,
            assets,
            actor,
            &format!("personal-cast-face-{i}"),
            rect,
        )?;
        image(
            scene,
            assets,
            &format!("personal-cast-frame-{i}"),
            &format!("character/common/personalcast/{i:02}.img"),
            i32::from(enabled),
            [x + dx, y + dy],
        )?;
    }
    Ok(())
}

impl DungeonScene {
    /// 角色控制端绘制方向选择。用网络身份解析当前成员，断开时保留其他人的方向。
    pub(super) fn draw_personal_cast(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        active: &ActiveCharacter,
    ) -> Result<()> {
        let r = &active.player.runtime;
        let Some(cast) = r.personal_cast().filter(|_| IsMyControlObject(r)) else {
            return Ok(());
        };
        let icon = GetSkill(&r.skills, cast.skill)
            .and_then(|s| s.data.icons.as_ref())
            .map(|pair| &pair[0]);
        let point = self.world.screen_position(r.position(), Layer::Normal);
        draw(scene, assets, point, &cast, icon, |id| {
            if r.network_identity == Some(id) {
                return Some(&self.view.character);
            }
            self.others
                .iter()
                .find(|m| m.active.player.runtime.network_identity == Some(id))
                .map(|m| &m.view.character)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{canvas::Canvas, font::Font};
    /// 两个屏幕边界下绘制四个方向，并切换可选择状态。局部重绘必须清掉消失的头像。
    #[test]
    fn berserker_render_personal_cast() -> Result<()> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
        let mut assets = Assets::open(&root)?;
        assets.mount_swordman()?;
        assets.mount("character-language.json")?;
        assert!(assets.strings.getStr(0xe02)?.contains("%s"));
        assets.mount("skill-quickslot-resources.json")?;
        let mut font = Font::new(assets.font()?)?;
        let (room, mut active) = meteor_test::setup(&mut assets, 0)?;
        active.player.install_skills(&assets.pvf, &[[23, 1]])?;
        let skill = &active.player.runtime.skills.skills[&23];
        let icon = &skill.data.icons.as_ref().unwrap()[0];
        let mut retained = Canvas::mobile()?;
        let mut last = None;
        let view = room.world.screen_view();
        for (point, d) in [
            ([view.left, 0], 350),
            ([view.left, 0], 351),
            ([view.left + view.width, crate::town::mobile::HEIGHT], 349),
            ([view.left + view.width, crate::town::mobile::HEIGHT], -1),
        ] {
            let mut scene = room.scene(&mut assets, &mut font, &active)?;
            let cast = PersonalCast {
                skill: 23,
                targets: std::array::from_fn(|i| (d >= 0).then_some(([1, i as u16], d))),
                range: 350,
            };
            if d >= 0 {
                draw(&mut scene, &mut assets, point, &cast, Some(icon), |_| {
                    Some(&room.view.character)
                })?;
            }
            let mut canvas = Canvas::mobile()?;
            scene.render(&mut assets, &mut font, &mut canvas)?;
            retained.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut retained)?;
            retained.finish_frame();
            assert!(canvas.pixels == retained.pixels);
            if let Some(prev) = last {
                assert!(canvas.pixels != prev);
            }
            last = Some(canvas.pixels);
        }
        // 方向键与头像的限制区一起外移；居中留边的场景仍沿用原边界。
        for width in [854, 1067] {
            crate::town::mobile::configure(width, 480);
            let left = -crate::town::mobile::inset();
            let end = left + width as i32;
            for (x, expected) in [(left, left + 80), (320, 320), (end, end - 80)] {
                let mut scene = room.scene(&mut assets, &mut font, &active)?;
                scene.mobile_wide = true;
                let cast = PersonalCast {
                    skill: 23,
                    targets: [Some(([1, 0], 100)); 4],
                    range: 350,
                };
                draw(&mut scene, &mut assets, [x, 180], &cast, Some(icon), |_| {
                    Some(&room.view.character)
                })?;
                for (i, [dx, dy]) in KEY.into_iter().enumerate() {
                    let key = scene.find(&format!("personal-cast-key-{i}"))?;
                    assert_eq!(scene.state(key)?.position, [expected + dx, 110 + dy]);
                }
                scene.render(&mut assets, &mut font, &mut Canvas::mobile()?)?;
            }
        }
        Ok(())
    }
}
