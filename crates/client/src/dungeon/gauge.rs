//! A4EBB0 记录最后命中的对象，A4F5A0 绘制地下城怪物生命条。
use super::{Assets, DungeonScene, Scene, combat::RoomCombat};
use crate::game_ui::{GaugeHistory, interpolate};
use crate::{
    font::Font,
    layout::{image, styled_text},
};
use anyhow::{Result, ensure};
use dnf_game::dungeon::battle::Monster;
use dnf_pvf::ui::TextStyle;

const BASE: &str = "interface/base.img";
const CATEGORY: &str = "common/etc/category.img";
pub(super) const COMBO: &str = "common/etc/combo.img";
const WIDTH: i32 = 475;

/// A4F5F9 的底图和右端，以及 A4F5A0 后半段的分类图标原点。
struct Frame {
    x: i32,
    back: [i32; 3],
    cap: [i32; 2],
    icons: [i32; 2],
}

impl Frame {
    /// 通知 29 的两种精英共用边框，领主使用独立滚动填充。
    fn for_type(kind: u8) -> Self {
        match kind {
            _ if dnf_game::combat::is_mob_champion(kind) => Self {
                x: 38,
                back: [2, 37, 106],
                cap: [53, 107],
                icons: [36, 37],
            },
            _ if dnf_game::combat::is_boss(kind) => Self {
                x: 35,
                back: [2, 37, 135],
                cap: [37, 136],
                icons: [39, 45],
            },
            _ => Self {
                x: 33,
                back: [4, 39, 92],
                cap: [54, 98],
                icons: [35, 38],
            },
        }
    }
}

/// A4EE44 的基准是地下城 basis level 对应的普通表 HP，不使用玩家等级。
fn extent(max_hp: i32, reference: i32) -> i32 {
    (i64::from(max_hp) * 160 / i64::from(reference)) as i32
}

pub(super) struct MonsterGauge {
    id: [u16; 2],
    kind: u8,
    label: String,
    face: Option<(String, i32)>,
    icons: Vec<i32>,
    hp: i32,
    max_hp: i32,
    total: i32,
    history: GaugeHistory,
    now: i32,
    dead: Option<i32>,
}

impl RoomCombat {
    /// 仅本机命中切换目标。后续从同一对象更新，包含其他队员的伤害与控制者校正。
    pub(super) fn update_gauge(&mut self, assets: &Assets, now: i32) -> Result<()> {
        let hit = self.battle.target_hit.take();
        let Some(id) = hit
            .map(|h| h.0)
            .or_else(|| self.gauge.as_ref().map(|g| g.id))
        else {
            return Ok(());
        };
        let selected = self.gauge.as_ref().is_some_and(|g| g.id == id);
        let reference = self.battle.gauge_reference_hp;
        let hp = if id[0] == 0x111 {
            let Some((i, a)) = self.battle.apcs.iter().enumerate()
                .find(|(_, a)| a.hostile() && a.identity() == id) else {
                self.gauge = None;
                return Ok(());
            };
            let r = &a.player.runtime;
            if let Some((_, before)) = hit && !selected {
                let name = &self.apc_views[i].character.name;
                self.gauge = Some(MonsterGauge::for_target(
                    id, &a.info, name, before, r.attributes.integer("[hp max]")?, reference, now,
                )?);
            }
            r.hp.value
        } else {
            let target = self.battle.monsters.iter().find(|m| m.hostile && m.identity() == id);
            if let (Some(m), Some((_, before))) = (target, hit) && !selected {
                self.gauge = Some(MonsterGauge::new(assets, m, before, reference, now)?);
            }
            target.map_or(0, |m| m.hp)
        };
        if let Some(g) = &mut self.gauge {
            if !g.advance(hp, now) {
                self.gauge = None;
            }
        }
        Ok(())
    }
}

impl DungeonScene {
    /// 与队伍界面同在场景的 HUD 层，随房间重建而清空。
    pub(crate) fn draw_monster_hp(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
    ) -> Result<()> {
        if let Some(g) = &self.combat.gauge {
            let view = if g.id[0] == 0x111 {
                self.combat.battle.apcs.iter().zip(&self.combat.apc_views)
                    .find(|(a, _)| a.identity() == g.id && !a.acknowledged)
                    .map(|(_, view)| view)
            } else { None };
            g.draw(scene, assets, font, view)?;
        }
        Ok(())
    }
}

impl MonsterGauge {
    /// 保存 A4EBB0 复制的显示属性，使对象注销后还能播放死亡闪烁。
    fn new(assets: &Assets, m: &Monster, before: i32, reference: i32, now: i32) -> Result<Self> {
        let display = m.display();
        let name = super::monster_name::display_name(assets, m)?;
        let mut icons: Vec<_> = display
            .categories
            .iter()
            .filter_map(|&c| match c {
                0..=4 => Some(c as i32),
                6..=10 => Some(c as i32 - 1),
                18..=20 => Some(c as i32 - 8),
                _ => None,
            })
            .collect();
        icons.sort_unstable_by(|a, b| b.cmp(a));
        let mut result = Self::for_target(
            m.identity(), &m.info, &name, before, m.max_hp(), reference, now,
        )?;
        result.face = display.face.clone();
        result.icons = icons;
        Ok(result)
    }

    /// A4EBF8..A4EC5F 区分角色域和怪物域，A4EE44 之后共用长度、拖尾和死亡闪烁。
    fn for_target(
        id: [u16; 2],
        info: &dnf_protocol::dungeon::MapMonster,
        name: &str,
        before: i32,
        max_hp: i32,
        reference: i32,
        now: i32,
    ) -> Result<Self> {
        ensure!(reference > 0, "invalid monster gauge basis HP");
        let total = extent(max_hp, reference);
        Ok(Self {
            id,
            kind: info.monster_type,
            label: format!("Lv{} {name}", info.monster_level),
            face: None,
            icons: Vec::new(),
            hp: before,
            max_hp,
            total,
            history: GaugeHistory::new(interpolate(total, before, max_hp)),
            now,
            dead: None,
        })
    }

    /// A4EF00 保留各次损血，回血取消已经越过的区间。死亡至少显示一秒。
    fn advance(&mut self, hp: i32, now: i32) -> bool {
        self.now = now;
        self.hp = hp;
        if hp == 0 {
            self.dead.get_or_insert(now);
        } else {
            self.dead = None;
        }
        let next = interpolate(self.total, hp, self.max_hp);
        self.history.advance(
            next,
            now,
            self.total,
            self.total.saturating_mul(5).min(6000),
        );
        self.dead
            .is_none_or(|time| now.wrapping_sub(time) < 1000 || !self.history.trails.is_empty())
    }

    /// A417D0 当前最上层也计入剩余条数，整条恰好为 475 时不额外加一。
    fn layers(&self) -> i32 {
        let end = self
            .history
            .trails
            .last()
            .map_or(self.history.current, |v| v.1);
        (end - 1).div_euclid(WIDTH) + 1
    }

    /// 离屏测试读取逻辑长度，不在正式画面上写调试文本。
    pub(super) fn inspect(&self) -> serde_json::Value {
        serde_json::json!({"identity":self.id,"kind":self.kind,"label":self.label,"face":self.face,"icons":self.icons,
            "hp":self.hp,"max_hp":self.max_hp,"total":self.total,"width":self.total.min(WIDTH),"current":self.history.current,
            "layers":self.layers(),"trails":self.history.trails,"dead":self.dead.is_some()})
    }

    /// 以原坐标先画底图、端盖和头像，再叠加血量、分类和原名称。
    fn draw(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        apc: Option<&crate::actor_view::ActorView>,
    ) -> Result<()> {
        let first = scene.states.len();
        let f = Frame::for_type(self.kind);
        let [bx, by, bg] = f.back;
        let right = f.x + self.total.min(WIDTH);
        let id = image(scene, assets, "monster_hp_back", BASE, bg, [bx, by])?;
        scene.set_image_clip(id, Some([0, 0, right - bx, 480]))?;
        image(
            scene,
            assets,
            "monster_hp_cap",
            BASE,
            f.cap[1],
            [right, f.cap[0]],
        )?;
        if let Some((face, index)) = &self.face {
            image(scene, assets, "monster_hp_face", face, *index, [6, 41])?;
        } else if let Some(view) = apc {
            view.draw_apc_face(scene, assets)?;
        }
        if self
            .dead
            .is_some_and(|t| self.now.wrapping_sub(t) / 250 % 2 == 0)
        {
            image(scene, assets, "monster_hp_dead", BASE, 91, [6, 41])?;
        }
        let boss = dnf_game::combat::is_boss(self.kind);
        let mut fill = Fill {
            scene,
            assets,
            x: f.x,
            boss,
            offset: (self.now / 50).rem_euclid(38),
        };
        fill.range(0, self.history.current, None)?;
        for &(from, to, flash) in &self.history.trails {
            fill.range(from, to, Some(flash))?;
        }
        if self.layers() > 1 {
            let mut x = 486;
            let y = if boss { 43 } else { 33 };
            for digit in self.layers().to_string().bytes().rev() {
                image(
                    scene,
                    assets,
                    "monster_hp_count",
                    COMBO,
                    33 + i32::from(digit - b'0'),
                    [x, y],
                )?;
                x -= 17;
            }
            image(scene, assets, "monster_hp_times", COMBO, 176, [x, y])?;
        }
        let [mut x, y] = f.icons;
        for &icon in &self.icons {
            image(scene, assets, "monster_hp_category", CATEGORY, icon, [x, y])?;
            x += assets.sprite(CATEGORY, icon)?.canvas[0] + 1;
        }
        styled_text(
            scene,
            assets,
            font,
            "monster_hp_name",
            &self.label,
            [x + 2, y + 3],
            TextStyle {
                string_id: 0,
                width: (640 - x - 2) as u16,
                alignment: 0,
                bold: false,
                outline: true,
                line_limit: 1,
                rgba: [255; 4],
            },
        )?;
        scene.align_left_from(first);
        if scene.touch_controls {
            // 整组平移，不拉伸怪物条、头像和多段损失裁剪。窄屏留出一整行后再排状态图标。
            let dx = (scene.screen_view().width - 106 - 530).clamp(0, 218);
            let top = scene.touch_status_top;
            for state in &mut scene.states[first..] {
                state.position[0] += dx;
                state.position[1] += top - 37;
            }
            if dx < 214 {
                scene.touch_status_top = top + 45;
            }
            scene.touch_chat_top = top + 45 + 19;
        }
        Ok(())
    }
}

/// A417D0 按最后露出的两层分别裁剪，领主每 50 毫秒向左滚动一个像素。
struct Fill<'a> {
    scene: &'a mut Scene,
    assets: &'a mut Assets,
    x: i32,
    boss: bool,
    offset: i32,
}

impl Fill<'_> {
    /// 当前层左端覆盖前一层。一次伤害跨过多层时只绘制仍可见的部分。
    fn range(&mut self, from: i32, to: i32, flash: Option<u8>) -> Result<()> {
        if to <= from {
            return Ok(());
        }
        let first = (from - 1) / WIDTH;
        let last = (to - 1) / WIDTH;
        let left = from - first * WIDTH;
        let right = to - last * WIDTH;
        if first < last {
            self.slice(
                last - 1,
                if first + 1 == last { left } else { right },
                WIDTH,
                flash,
            )?;
            self.slice(last, 0, right, flash)
        } else {
            self.slice(last, left, right, flash)
        }
    }

    /// 受击区间先画灰色原层，再按该次受击的剩余时间叠加白色闪光。
    fn slice(&mut self, layer: i32, left: i32, right: i32, flash: Option<u8>) -> Result<()> {
        if right <= left {
            return Ok(());
        }
        let (y, base, light, step) = if self.boss {
            (40, 137, 142, 38)
        } else {
            (56, 93, 102, WIDTH)
        };
        let mut start = if self.boss { -self.offset } else { 0 };
        while start < right {
            if start + step > left {
                let clip = Some([
                    (left - start).max(0),
                    0,
                    right.min(start + step) - left.max(start),
                    480,
                ]);
                let pos = [self.x + start, y];
                let id = image(
                    self.scene,
                    self.assets,
                    "monster_hp_fill",
                    BASE,
                    base + layer % 5,
                    pos,
                )?;
                self.scene.set_image_clip(id, clip)?;
                if let Some(alpha) = flash {
                    self.scene.states[id.0].image_rgb = [150; 3];
                    if alpha > 0 {
                        let overlay = image(
                            self.scene,
                            self.assets,
                            "monster_hp_flash",
                            BASE,
                            light,
                            pos,
                        )?;
                        self.scene.set_image_clip(overlay, clip)?;
                        self.scene.set_alpha(overlay, alpha)?;
                    }
                }
            }
            start += step;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dnf_game::{
        dungeon::{
            MapCatalog, Room,
            battle::MonsterDifficulty,
        },
        world::CNRDMap,
    };
    use dnf_protocol::dungeon::{MapCreateInfo, MapInfo, MapMonster, StartMap};
    use dnf_pvf::{town::dungeon::DungeonScript, ui::Document};
    use std::path::Path;

    /// 对照原指令记录的逻辑宽度、半血时的取整、裁剪右边界与首尾两张 IMG。
    #[test]
    fn native_frames() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
        let assets = Assets::open(&root)?;
        let tables = dnf_pvf::monster::MonsterTables::load(&assets.pvf)?;
        let rows: Vec<serde_json::Value> = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/resources/evidence/monster-health.json"
        )))?;
        for row in rows {
            let n = |key: &str| row[key].as_i64().unwrap() as i32;
            let hp = n("hp");
            let total = extent(hp, tables.row(0, n("basis"))?[5]);
            let width = total.min(WIDTH);
            assert_eq!(
                row["gauge"],
                serde_json::json!([total, width, interpolate(total, hp / 2, hp)])
            );
            let f = Frame::for_type(n("kind") as u8);
            let right = f.x + width;
            assert_eq!(
                row["frame"],
                serde_json::json!([[0, 0, right, 480], f.back, [right, f.cap[0], f.cap[1]]])
            );
        }
        Ok(())
    }

    /// 以真实 MOB、中文表及打包的 IMG 离屏绘制四类目标，逐次检查受击、回血和注销显示。
    #[test]
    fn render_monsters() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
        let mut assets = Assets::open(&root)?;
        assets.load_chinese_numbered_strings()?;
        assets.mount("town-player-resources.json")?;
        assets.mount("dungeon-monster-hud.json")?;
        let mut font = Font::new(assets.font()?)?;
        let maps = MapCatalog::load(&assets.pvf)?;
        let map_index = 3;
        let entry = &maps.maps[&map_index];
        let mut room = Room {
            shadow_type: Default::default(),
            monster_difficulty: MonsterDifficulty::new(&DungeonScript::load(&assets.pvf, 1)?, 0)?,
            map_index,
            gates: vec![],
            start_area: None,
            collision: CNRDMap::load(&assets.pvf, &entry.path, &entry.map)?,
            start: StartMap {
                position: [0; 2],
                map_random_seed: 0,
                dungeon_flags: 0,
                info: MapInfo::Create(MapCreateInfo {
                    map_index,
                    items: vec![],
                    hell_enabled: 0,
                    monsters: (0..4)
                        .map(|kind| MapMonster {
                            prefix: 0,
                            list_index: 0,
                            monster_unique_id: 10000 + u16::from(kind),
                            monster_index: entry.map.dungeon.placement(0).unwrap().index as u16,
                            monster_level: if kind == 3 { 4 } else { 1 },
                            monster_type: kind,
                            is_box_monster: 0,
                            box_index: 0,
                        })
                        .collect(),
                }),
            },
        };
        let mut world = crate::town::MapScene::load_dungeon(&mut assets, &maps, &mut room)?;
        let combat = RoomCombat::load(&mut assets, &maps, &room, false, 0)?;
        let battle = &combat.battle;
        let mut labels = std::collections::BTreeSet::new();
        for (index, m) in battle.monsters.iter().enumerate() {
            let mut g = MonsterGauge::new(&assets, m, m.hp, battle.gauge_reference_hp, 0)?;
            assert!(labels.insert(g.label.clone()));
            assert!(g.face.is_some() && !g.icons.is_empty());
            assert!(g.advance(m.hp * 3 / 4, 0));
            assert!(g.advance(m.hp / 2, 150));
            assert_eq!(g.history.trails.len(), 2);
            if g.kind == 3 {
                assert!(g.layers() > 1);
            }
            crate::town::mobile::configure(16, 9);
            let mut scene = Scene::from_document(
                "monster_hp",
                Document {
                    encoding: "utf-8-bom",
                    controls: vec![],
                },
                &mut assets,
            )?;
            scene.enable_wide_preview();
            // 同一 MOB 的四个实例在首次命中之前就按通知类型决定头顶姓名。
            let [x, y] = world.screen_position(m.position(), dnf_pvf::town::Layer::Normal);
            world.camera[0] += x - 320;
            world.camera[1] += y - 320;
            combat.draw(&mut scene, &mut assets, &world, &mut font, index, 0, &[])?;
            let [kind, uid] = m.identity();
            let names = scene.find_all(&format!("mob-{kind}-{uid}-name"));
            assert_eq!(names.len(), usize::from(g.kind != 0));
            if let Some(&id) = names.first() {
                let state = scene.state(id)?;
                let height = assets.animation(m.idle_body())?.frames[0].bounds(&mut assets, 1.)?.top;
                let [x, _] = world.screen_position(m.position(), dnf_pvf::town::Layer::Normal);
                assert_eq!(state.position, [x - 75, 290 - height]);
                let name = state.text.as_deref().unwrap();
                if g.kind == 3 {
                    assert_eq!(name, assets.strings.getStr(873)?.replace("%s", &assets.script_text(&m.display().name)?));
                }
                assert_eq!(g.label, format!("Lv{} {name}", m.info.monster_level));
            }
            g.draw(&mut scene, &mut assets, &mut font, None)?;
            let mut canvas = crate::canvas::Canvas::mobile()?;
            scene.render(&mut assets, &mut font, &mut canvas)?;
            if let Some(&id) = names.first() {
                let [x, y] = scene.state(id)?.position;
                let left = (x + canvas.ime_origin_x()) as usize;
                let y = y as usize;
                let color = if g.kind == 1 { 0xb36bff } else { 0xff00f0 };
                assert!(canvas.pixels.chunks_exact(canvas.width).skip(y).take(font.height as usize)
                    .any(|row| row[left..left + 180].contains(&color)));
                let properties = scene.find_all(&format!("mob-{kind}-{uid}-name-property-0"));
                assert_eq!(properties.len(), usize::from(matches!(g.kind, 1 | 2)));
                if let Some(&line) = properties.first() {
                    let state = scene.state(line)?;
                    assert_eq!(state.text.as_deref(), Some(assets.strings.getStr(1590)?));
                    assert_eq!(state.position, [x, y as i32 - 15]);
                    assert!(canvas.pixels.chunks_exact(canvas.width).skip(y - 15).take(font.height as usize)
                        .any(|row| row[left..left + 180].contains(&0xffffff)));
                }
            }
            assert_ne!(canvas.pixels[57 * canvas.width + 50], canvas.pixels[0]);
            if let Some(output) = std::env::var_os("DNF_MONSTER_HUD_OUTPUT") {
                let path = Path::new(&output).join(format!("gauge-{}.png", g.kind));
                if !path.exists() {
                    canvas.save(&path)?;
                }
            }
            // 对比整组控件，包含头像、描边文字、分类图标、拖尾和多层计数。
            for (w,h) in [(2560,1456),(2400,1080)] {
                use crate::town::mobile;
                mobile::configure(w,h);
                let mut wide=Scene::from_document("monster_hp", Document {
                    encoding:"utf-8-bom",controls:vec![],
                }, &mut assets)?;
                wide.enable_wide_preview();
                g.draw(&mut wide,&mut assets,&mut font,None)?;
                let first=scene.find("monster_hp_back")?.index();
                assert_eq!(wide.states.len(), scene.states.len()-first);
                for (a,b) in wide.states.iter().zip(&scene.states[first..]) {
                    assert_eq!(
                        [a.position[0]+mobile::inset(),a.position[1]],
                        [b.position[0]+canvas.ime_origin_x(),b.position[1]]
                    );
                }
                let mut c=crate::canvas::Canvas::mobile()?;
                c.begin_frame();
                wide.render_frame(&mut assets,&mut font,&mut c)?;
                c.finish_frame();
                assert_ne!(c.pixels[57*c.width+50],c.pixels[0]);
                if let Some(folder)=std::env::var_os("DNF_WIDE_CASES") {
                    c.save(&Path::new(&folder).join(format!("hp-{}-{w}.png",g.kind)))?;
                }
            }
            assert!(g.advance(m.hp, 200));
            assert!(g.history.trails.is_empty());
            assert!(g.advance(0, 300));
            assert!(g.advance(0, 1299));
            assert!(!g.advance(0, 7000));
        }
        Ok(())
    }
}
