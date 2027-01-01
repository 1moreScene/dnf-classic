//! 9E1920 社区第三页。师父与本人各有固定行，徒弟分为本机、其他频道、离线三组。
use super::*;
use crate::{game_ui::friends::COMMUNITY, layout};
use dnf_protocol::mentor::MAX_STUDENTS;

/// EB5090 的同一行显示角色等级和全名，长名在状态栏之前依照公共接口收紧字距。
fn label(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    key: &str,
    value: &str,
    [x, y]: [i32; 2],
    color: u32,
) -> Result<()> {
    layout::fitted_text(
        scene,
        assets,
        font,
        key,
        value,
        [x + 63, y + 3],
        dnf_pvf::ui::TextStyle {
            string_id: 0,
            width: 100,
            alignment: 0,
            bold: false,
            outline: false,
            line_limit: 1,
            rgba: color.to_le_bytes(),
        },
        [x + 63, x + 163],
    )
}

/// 9DC0C0 以两个十进制数字表示亲密度等级，帧 367 为零。进度按 EB508C 的 29 像素截断。
fn intimacy(
    scene: &mut Scene,
    assets: &mut Assets,
    key: &str,
    [x, y]: [i32; 2],
    m: &Member,
) -> Result<()> {
    layout::image(
        scene,
        assets,
        &format!("{key}:gauge"),
        COMMUNITY,
        356,
        [x + 183, y + 2],
    )?;
    for (i, n) in [m.intimacy / 10, m.intimacy % 10].into_iter().enumerate() {
        let frame = if n == 0 { 367 } else { 357 + i32::from(n) };
        layout::image(
            scene,
            assets,
            &format!("{key}:digit:{i}"),
            COMMUNITY,
            frame,
            [x + 196 + i as i32 * 5, y + 3],
        )?;
    }
    let width = (29 * u64::from(m.experience))
        .checked_div(u64::from(m.required))
        .unwrap_or(0)
        .min(29);
    let fill = layout::image(
        scene,
        assets,
        &format!("{key}:progress"),
        COMMUNITY,
        357,
        [x + 207, y + 4],
    )?;
    scene.set_clip(fill, Some([0, 0, width as i32, 5]))
}

impl GameUi {
    /// 9DF510..9DF6A6 同组保留服务端顺序，师父不占徒弟名额。
    fn sorted_students(&self) -> Vec<&Member> {
        let mut students: Vec<_> = self.mentor.students.iter().collect();
        students.sort_by_key(|m| {
            if self.guild_window.present.contains_key(&m.name) && m.channel != OFFLINE {
                0
            } else if m.channel != OFFLINE {
                1
            } else {
                2
            }
        });
        students
    }

    /// 9DC280 按玩家对象、在线频道、屏蔽标志绘制头像和状态，姓名和等级从 82 的当前行读取。
    fn mentor_row(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        page: &str,
        [x, top]: [i32; 2],
        index: Option<usize>,
        m: &Member,
    ) -> Result<()> {
        let guild = &self.guild_window;
        let key = format!("{page}:member:{}", m.name);
        let (left, width, hover) = if index.is_none() {
            (x + 2, 197, 368)
        } else {
            (x + 40, 171, 369)
        };
        let id = window::hover_hit(
            scene,
            assets,
            font,
            &key,
            [left - 3, top - 1, width, 18],
            COMMUNITY,
            hover,
        )?;
        scene.set_button_audio(id, "COMMAND_SHOW", None)?;
        let nearby = m.channel != OFFLINE && !m.blocks_owner && guild.present.contains_key(&m.name);
        let face = format!("{key}:face");
        if nearby && let Some(who) = guild.portraits.get(&m.name) {
            guild.community_face(
                scene,
                assets,
                &m.name,
                who.job,
                true,
                &face,
                [left, top, 16, 16],
            )?;
        } else {
            layout::image(scene, assets, &face, COMMUNITY, 179, [left, top])?;
        }
        // 9DC40A..9DC42F 对方屏蔽时只给 269，不画频道数字，横向锚点也有变化。
        let (channel, status) = if m.blocks_owner {
            (OFFLINE, 204)
        } else {
            (m.channel, 163)
        };
        guild.community_status(
            scene,
            assets,
            &key,
            [x + status, top + 1],
            &m.name,
            nearby,
            channel,
        )?;
        if m.channel != OFFLINE {
            let (frame, at) = match index {
                None => (184, [left + 8, top + 16]),
                Some(0) => (184, [left - 11, top - 3]),
                Some(_) => (185, [left - 11, top - 11]),
            };
            layout::image(scene, assets, &format!("{key}:link"), COMMUNITY, frame, at)?;
        }
        let color = if nearby { 0xffb4cbd9u32 } else { 0xff777777u32 };
        label(
            scene,
            assets,
            font,
            &format!("{key}:name"),
            &format!("Lv.{}   {}", m.level, m.name),
            [x, top],
            color,
        )?;
        intimacy(scene, assets, &key, [x, top], m)
    }

    /// 9E1992..9E1DB1 沿用 Community.img 的表头、连线、头像空位和原版按等级区分的不可用位置。
    pub(in crate::game_ui) fn mentor_roster(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        page: &str,
        [x, y]: [i32; 2],
    ) -> Result<()> {
        assets.mount("town-area-resources.json")?;
        assets.mount("party-resources.json")?;
        // Citris.dll 的 hook_DrawMentorHeaderSprite 以 355 左侧 x=2..56 铺底，保留 9E19B1 的原锚点。
        let localized = assets.chinese_numbered_strings_loaded();
        let header = layout::image(
            scene,
            assets,
            &format!("{page}:header"),
            COMMUNITY,
            355,
            [if localized { x } else { x + 2 }, y + 40],
        )?;
        if localized {
            scene.set_image_scale(header, [2, 0], [236. / 54., 1.])?;
            scene.set_image_clip(header, Some([2, 0, 236, 22]))?;
            // Citris-60/Citris.dll 文件偏移 49488、49490、49498、494A0。
            let height = if (10..=20).contains(&font.height) {
                font.height
            } else {
                12
            };
            for (center, label) in [
                (71, "等级"),
                (121, "角色名"),
                (168, "状态"),
                (210, "亲密度"),
            ] {
                let width = font.width(label)?;
                layout::text(
                    scene,
                    assets,
                    font,
                    &format!("{page}:column:{center}"),
                    label,
                    [
                        x + 2 + center - width / 2,
                        y + 40 + (22 - height) / 2,
                        width,
                        height,
                    ],
                    0xffd5c8b7u32.to_le_bytes(),
                )?;
            }
        }
        layout::image(
            scene,
            assets,
            &format!("{page}:tree"),
            COMMUNITY,
            183,
            [x + 6, y + 86],
        )?;
        let placeholder =
            |scene: &mut Scene, assets: &mut Assets, key: &str, left, top, locked| -> Result<()> {
                let frame = if locked { 180 } else { 179 };
                layout::image(
                    scene,
                    assets,
                    &format!("{page}:placeholder:{key}"),
                    COMMUNITY,
                    frame,
                    [left, top],
                )?;
                layout::image(
                    scene,
                    assets,
                    &format!("{page}:empty:{key}"),
                    COMMUNITY,
                    182,
                    [x + 94, top + 7],
                )?;
                // 9E1AA4 与 9DC33D 在未锁空位的横线之后再次叠加头像框。
                if !locked {
                    layout::image(
                        scene,
                        assets,
                        &format!("{page}:border:{key}"),
                        COMMUNITY,
                        179,
                        [left, top],
                    )?;
                }
                Ok(())
            };
        if let Some(master) = &self.mentor.master {
            self.mentor_row(scene, assets, font, page, [x, y + 70], None, master)?;
        } else {
            placeholder(scene, assets, "master", x + 2, y + 70, false)?;
        }
        let guild = &self.guild_window;
        let mut level = 0;
        if let Some(current) = &self.data.current {
            level = current.level;
            let name = &self.dialog_player;
            guild.community_face(
                scene,
                assets,
                name,
                current.job,
                true,
                &format!("{page}:self:face"),
                [x + 22, y + 88, 16, 16],
            )?;
            label(
                scene,
                assets,
                font,
                &format!("{page}:self:name"),
                &format!("Lv.{level}   {name}"),
                [x, y + 88],
                0xff4d9bff,
            )?;
            guild.community_status(
                scene,
                assets,
                &format!("{page}:self"),
                [x + 163, y + 89],
                name,
                true,
                OFFLINE,
            )?;
        }
        let students = self.sorted_students();
        for index in 0..MAX_STUDENTS {
            let top = y + 108 + index as i32 * 19;
            if let Some(m) = students.get(index) {
                self.mentor_row(scene, assets, font, page, [x, top], Some(index), m)?;
            } else {
                // 9E1C78..9E1CC4 仅改变空格底图，实际人数限制由服务器规则检查。
                let locked = match level {
                    10..=19 => index >= 5,
                    20..=29 => index >= 8,
                    _ => false,
                };
                placeholder(scene, assets, &index.to_string(), x + 40, top, locked)?;
            }
        }
        Ok(())
    }
}
