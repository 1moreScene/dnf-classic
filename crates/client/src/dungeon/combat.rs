//! 副本帧更新、地面物品、退出房间和结算。所有命令均通过当前频道发送。
use dnf_game::global::animation::{GetAnimationFrameIndex, IsEnd};
use dnf_game::global::object::{
    GetDirection, GetDuegonIndex, GetMapIndex, GetState, GetYPos, IsBoss, IsMyControlObject,
};
use super::*;
use dnf_game::dungeon::battle::death::DeathScene;
use dnf_game::dungeon::Direction;
#[cfg(test)]
use dnf_game::character::input::LogicalKey;
mod gate;
mod tower;
use dnf_game::dungeon::battle::Battle;
use dnf_protocol::{Reader, dungeon::*};
use dnf_pvf::ui::{Control, Parameters};
use std::collections::{BTreeMap, BTreeSet};

use crate::assets::gold_field;

#[cfg(test)]
mod temple_spirits;

#[cfg(test)]
mod invincible_test;
#[cfg(test)]
mod status_projection;

#[cfg(test)]
mod bloodhell_gate;

#[cfg(test)]
mod jungle_device;

impl ActiveCharacter {
    /// 42B5E8…42B962 在站立后创建冲击波，并对同一受体启动两种独立的保护。
    pub(super) fn revive_in_dungeon(&mut self, pvf: &dnf_pvf::Archive, seat: u8, divisor: i32) -> Result<()> {
        let now = self.player.runtime.resources.now_ms;
        self.effects.clear_holy_blessing();
        self.player.revive(divisor)?;
        self.player.revival_blast(pvf, seat, now)?;
        // 42B931 的消息 1 与神灵的庇佑共用保护位，+10 为零，不登记 5Fh。
        const PROTECTION_MS: i32 = 0x9c4;
        self.effects.buffs.apply("unbreakable", now, PROTECTION_MS);
        self.effects.buffs.sync(&mut self.player, pvf, now)?;
        self.player.protect_mp(PROTECTION_MS)?;
        self.player.runtime.resources.play("COIN_INSERT");
        Ok(())
    }
}

/// 掉落使用已注册物品的落地图像。未声明时沿用图标，避免每次落地重新遍历两张 LST。
fn item_image(assets: &Assets, item: GroundItem) -> Result<(String, i32)> {
    let index = item.index;
    if index == 0 {
        return Ok(("item/fieldimage.img".to_owned(), gold_field(item.additional).0));
    }
    let catalog = assets.equipped_catalog()?;
    if let Some(item) = catalog.1.stackables.get(&index) {
        let image = item.field_image.as_ref().or(item.icon.as_ref()).context("missing STK image")?;
        return Ok((image.path.clone(), image.frame));
    }
    let fields = catalog.item_info(&assets.pvf, index)?;
    let tag = if fields.field("[field image]").is_some() { "[field image]" } else { "[icon]" };
    let frame = fields.args(tag).get(1).context("missing EQU image")?;
    Ok((fields.value(tag).to_owned(), dnf_pvf::script::integer_value(frame)?))
}

/// 角色层共用 AIC 职业、装扮和当前 EQU，2E 新增的 APC 不再单独绘制待机图。
fn prepare_apc(assets: &mut Assets, actor: &mut dnf_game::dungeon::battle::Apc)
    -> Result<crate::actor_view::ActorView> {
    let profile = &actor.ai.scripts.character.profile;
    let name = assets.optional_script_text(&profile.identity.name)?.unwrap_or_default();
    let character = dnf_protocol::Character {
        slot: actor.info.list_index.into(), name, job: profile.identity.job,
        growth: profile.identity.growth, level: actor.info.monster_level,
        pvp_grade: 0, appearance: actor.appearance(),
    };
    crate::actor_view::ActorView::prepare(assets, &mut actor.player, character)
}

pub(super) struct Drop {
    motion: Option<dnf_game::dungeon::buildings::DropMotion>,
    rotation: f32,
    check_at: Option<i32>,
    sparkle_at: i32,
    label: String,
    color: [u8; 4],
    choice: bool,
    rarity: u8,
    item: GroundItem,
    position: [i32; 3],
    image: String,
    frame: i32,
}
pub(super) struct RoomCombat {
    pub(super) application: super::dispatch::Application,
    pub(super) pending_damage: Vec<dnf_game::character::equipment_effects::EventContext>,
    pub(super) battle: Battle,
    pub(super) apc_views:Vec<crate::actor_view::ActorView>,
    pub(super) gauge: Option<super::gauge::MonsterGauge>,
    pub(super) monster_balloons:BTreeMap<[u16;2],crate::game_ui::MessageBalloon>,
    overhead_names: monster_name::OverheadNames,
    pub(super) deaths: DeathScene,
    pub(super) finale: finale::Finale,
    boss_checks: BTreeSet<u16>,
    pub(super) impacts: crate::hit_layers::HitLayers,
    pub(super) position: [u8; 2],
    ground: BTreeMap<u16, Drop>,
    ground_time: i32,
    passage: gate::Passage,
    tower: tower::Tower,
    moving: bool,
    pub(super) loot: loot::Loot,
    pub(super) tower_window: Option<result::TowerWindow>,
    pub(super) window: Option<result::ResultWindow>,
    pub(super) cleared: bool,
    /// 本房世界 +12C 的逐帧判断，首帧尚未更新动作时由小地图按需读取。
    pub(super) room_clear: Option<bool>,
    gates_open: bool,
    result: Option<[u8; 7]>,
    pub(super) reward: Option<(u32, u32, u32)>,
    owners: Option<[u8; 4]>,
    claimed: bool,
}

mod loot;
mod feedback;

/// 深度排序只重排下标。保留本帧的物件引用，避免每画一个物件都从第一只怪物重新查找。
pub(super) type MonsterObject<'a> = ([u16; 2], &'a dnf_game::passive_object::PassiveObject);

impl Drop {
    /// 4A1F96、4A2027 根据离地高度换层，选中只改变描边和名称框。
    pub(super) fn layer(&self) -> Layer {
        if self.position[2] > 0 { Layer::Normal } else { Layer::Bottom }
    }

    /// 物品直接按深度表的引用绘制，避免每件物品重新遍历怪物和地面表。
    pub(super) fn draw(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        world: &MapScene,
        selected: Option<u16>,
    ) -> Result<()> {
        // 4A1B63 以图像画布中心为旋转原点，保留裁剪偏移。
        let [x, y] = world.screen_position(self.position, self.layer());
        let [ax, ay] = assets
            .sprite(&self.image, self.frame)?
            .canvas
            .map(|v| v / 2);
        let id = crate::layout::image(
            scene,
            assets,
            &format!("drop-{}", self.item.uid),
            &self.image,
            self.frame,
            [x - ax, y - ay],
        )?;
        if selected == Some(self.item.uid) {
            scene.sprite_outlines.insert(id.index(), [255, 240, 0]);
        }
        if self.rotation != 0. {
            scene.set_image_scale(id, [ax, ay], [1.; 2])?;
            scene.sprite_styles.entry(id.index()).or_default().rotation = self.rotation;
        }
        Ok(())
    }

    /// 首次触地立即校正。当前没有可站立的起点时，沿用 4A2164 的一秒重试时钟。
    fn check_ground(&mut self, area: Option<&dnf_game::world::WalkableArea>, now: i32) {
        if let Some(area) = area {
            let [x, y, _] = self.position;
            let [a, b] = area.landing([x, y]);
            self.position = [a, b, 0];
            self.check_at = None;
        } else {
            self.check_at = Some(now.wrapping_add(1000));
        }
    }

    /// 落地当帧转交给普通地面拾取表，后续不再计算轨迹。
    fn advance(&mut self, now: i32, map: Option<&dnf_game::world::CNRDMap>) -> Result<()> {
        if let Some(motion) = &mut self.motion {
            (self.position, self.rotation) = motion.advance_on_map(now, map)?;
            if self.position[2] == 0 {
                self.motion = None;
                self.check_at = Some(now);
            }
        }
        Ok(())
    }
}

pub(super) const COMBAT_RESOURCES: &[&str] = &[
    "dungeon-loot.json",
    "loot-feedback.json",
    "dungeon-monsters-resources.json",
    "gunner-skill-resources.json",
    "gunner-spitfire-resources.json",
    "gunner-ranger-shot-resources.json",
    "gunner-ranger-awakening-resources.json",
    "gunner_ranger_rapid-resources.json",
    "at_spitfire-resources.json",
    "gunner-mechanic-resources.json",
    "at_mechanic-resources.json",
    "gunner-ranger-hawk-resources.json",
    "at_ranger_sonic-resources.json",
    "throw-resources.json",
    "priest_common-resources.json",
    "priest_awakening-resources.json",
    // 独立房间和组队回放同样需要落雷、粒子和附层的共享图包。
    "passive-special-resources.json",
    "bloodcolumn-resources.json",
    "elementalist-resources.json",
    "dungeon-noirpera-apc-resources.json",
    "priest-protection-resources.json",
    "priest_monk-resources.json",
    "priest_area-resources.json",
    "at_ranger-resources.json",
    "at_ranger_dance-resources.json",
    "gunner-launcher-resources.json",
    "at_launcher-resources.json",
    // 男女枪的激光炮满蓄层使用鬼斩的 HardAttackFullCharge 图集。
    "ghost-resources.json",
    "crusader-attacks-resources.json",
    "crusader-blessings-resources.json",
    "fighter-skill-resources.json",
    "nen-skill-resources.json",
    "striker-skill-resources.json",
    "brawler-skill-resources.json",
    "exorcist-resources.json",
    "grappler-resources.json",
    "grappler-storm-resources.json",
    // 怪物 ACT 的附层引用武器精通、幻影剑舞和暴风式的图集，其他职业进图也需要挂载。
    "mastery-resources.json",
    "illusion-resources.json",
    "hundredsword-resources.json",
    "reflectguard-resources.json",
    "dungeon-monster-actions-resources.json",
    "dungeon-bloodhell-resources.json",
    "dungeon-monster-objects-resources.json",
    "dungeon-monster-equipment-resources.json",
    "dungeon-monster-height-resources.json",
    "dungeon-monster-attacks-resources.json",
    "dungeon-zealot-resources.json",
    "dungeon-jungle-resources.json",
    "dungeon-monster-hud.json",
    "dungeon-summons-resources.json",
    "equipment-apc-resources.json",
    "apc-gauge-resources.json",
    "dungeon-deaths-resources.json",
    "dungeon-cityhall-resources.json",
    "dungeon-finale-resources.json",
];

impl RoomCombat {
    /// 6206C9 使用已分配的实际物品实例。拾取确认和怪物掉落共用 ground。
    fn place_drop(
        &mut self,
        assets: &Assets,
        item: GroundItem,
        motion: dnf_game::dungeon::buildings::DropMotion,
        now: i32,
    ) -> Result<()> {
        let (image, frame) = item_image(assets, item)?;
        let fields = assets.equipped_catalog()?.item_info(&assets.pvf, item.index)?;
        let (label, color) = feedback::field_label(assets, &fields, item)?;
        let mut drop = Drop {
            label,
            color,
            sparkle_at: loot::next_sparkle(now),
            choice: fields.loot_choice(),
            rarity: fields.number("[rarity]").unwrap_or_default().try_into()?,
            motion: Some(motion),
            rotation: 0.,
            check_at: None,
            item,
            position: [0; 3],
            image,
            frame,
        };
        drop.advance(now, None)?;
        if drop.position[2] > 0 {
            self.loot.sounds.push("ITEM_DROP");
        }
        self.ground.insert(drop.item.uid, drop);
        Ok(())
    }
    /// 地图行在前，2E 追加或随行的对象仅在缺少外观时装载。
    pub(super) fn prepare_apc_views(&mut self, assets: &mut Assets) -> Result<()> {
        for a in self.battle.apcs.iter_mut().skip(self.apc_views.len()) {
            self.apc_views.push(prepare_apc(assets, a)?);
        }
        Ok(())
    }

    /// 从房间记录准备动画素材及动作实例，不在地图滑动时重建对象。
    pub(super) fn load(
        assets: &mut Assets,
        catalog: &MapCatalog,
        room: &Room,
        reuse: bool,
        now: i32,
    ) -> Result<Self> {
        for &name in COMBAT_RESOURCES {
            assets.mount(name)?;
        }
        let catalog_items = assets.equipment()?;
        let equipment=if !reuse && matches!(&room.start.info,MapInfo::Create(data)|MapInfo::Recreate(data) if data.monsters.iter().any(MapMonster::is_apc)){
            Some(catalog_items)
        }else{None};
        let mut battle=Battle::load_with_equipment(&assets.pvf,catalog,room,reuse,now,equipment.as_deref())?;
        let apc_views = battle.apcs.iter_mut().map(|a| prepare_apc(assets, a)).collect::<Result<_>>()?;
        Ok(Self {
            application: Default::default(),
            pending_damage: vec![],
            overhead_names: Default::default(),
            monster_balloons:BTreeMap::new(),
            gauge: None,
            finale: Default::default(),
            boss_checks: Default::default(),
            deaths: DeathScene::load(&assets.pvf)?,
            impacts: Default::default(),
            battle,apc_views,
            position: room.start.position,
            ground: BTreeMap::new(),
            ground_time: now,
            passage: Default::default(),
            tower: Default::default(),
            moving: false,
            loot: loot::Loot::load(assets)?,
            tower_window: None,
            window: None,
            cleared: false,
            room_clear: None,
            gates_open: false,
            result: None,
            reward: None,
            owners: None,
            claimed: false,
        })
    }
    /// 51F090 的引用身份与脚底深度在同一次遍历中登记，拾取后仍按房间掉落编号识别剩余物品。
    pub(super) fn add_depths(
        &self,
        ys: &mut Vec<i32>,
        keys: &mut Vec<Option<crate::town::DrawKey>>,
    ) -> (Vec<&Drop>, Vec<MonsterObject<'_>>) {
        use crate::town::DrawKey;
        let mut add = |y, key| {
            ys.push(y);
            keys.push(key);
        };
        let mut count = 0;
        for m in &self.battle.monsters {
            add(m.position()[1], Some(DrawKey::network(m.identity())));
            count += m.objects.instances.len();
        }
        let mut objects = Vec::with_capacity(count);
        for m in &self.battle.monsters {
            let owner = m.identity();
            for o in &m.objects.instances {
                // 仍登记原顺序及身份，包括本帧刚结束的物件，引用关系在退场后由公共排序器摘除。
                add(o.drawing_y(), o.network_identity().map(DrawKey::network));
                objects.push((owner, o));
            }
        }
        for a in &self.battle.apcs {
            add(
                GetYPos(&a.player.runtime),
                Some(DrawKey::network(a.identity())),
            );
        }
        for circle in self.battle.monster_circles().iter() {
            add(circle.position[1], None);
        }
        let mut ground = Vec::with_capacity(self.ground.len());
        for (&uid, drop) in &self.ground {
            add(drop.position[1], Some(DrawKey::Drop(uid)));
            ground.push(drop);
        }
        (ground, objects)
    }
    /// 7FBC30 和 7FAF3D 挂在目标角色的前层，跟随目标当前投影和绘制顺序。
    pub(super) fn draw_dogri(&self,scene:&mut Scene,assets:&mut Assets,world:&MapScene,actor:&ActiveCharacter)->Result<()> {
        let runtime=&actor.player.runtime;
        let Some(target)=runtime.network_identity else{return Ok(())};
        for m in &self.battle.monsters {
            let [owner,uid]=m.identity();
            for (n,(key,path,clock,[dx,dy],blue)) in m.dogri_layers().enumerate() {
                if key!=target {continue}
                let [x,y,z]=runtime.position();
                let id=scene.add_control(Control::new(format!("mob-dogri-{owner}-{uid}-{n}"),
                    world.screen_position([x+dx,y+dy,z],Layer::Normal),Parameters::Animation{path:path.to_owned()})?,assets)?;
                scene.sync_game_animation(id,clock,GetDirection(&runtime.resources)==dnf_game::character::movement::MovementDirection::Left,1.)?;
                if blue {scene.states[id.index()].animation_color=Some([0,0,255,255]);}
            }
        }
        Ok(())
    }

    /// 复用游戏帧时钟，主体、装备和投掷对象都由同一张地图投影。
    pub(super) fn draw(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        world: &MapScene,
        font: &mut crate::font::Font,
        index: usize,
        local_team: u16,
        objects: &[MonsterObject<'_>],
    ) -> Result<()> {
        // 独立动画不属于穿戴层，不能重复参与主体叠画。
        let draw_scaled = |scene: &mut Scene, assets: &mut Assets, name: String, path: &str, pos,
                    right: bool, clock: &dnf_game::animation::CNRDAnimation, alpha: u8, scale:f32| -> Result<()> {
            let screen = world.screen_position(pos, Layer::Normal);
            let id = scene.add_control(
                Control::new(name, screen, Parameters::Animation { path: path.to_owned() })?,
                assets,
            )?;
            scene.set_alpha(id, alpha)?;
            scene.states[id.index()].animation_color = self.battle.monsters.get(index)
                .and_then(|m| m.attached_color(clock));
            if let Some(m)=self.battle.monsters.get(index)
                && let Some(overlay)=m.absorption_overlay()
                && m.attached.iter().any(|(layer,_)|std::ptr::eq(&layer.clock,clock)) {
                scene.states[id.index()].animation_overlay=Some(overlay);
            }
            scene.sync_game_animation(id, clock, !right, scale)
        };
        let draw = |scene: &mut Scene, assets: &mut Assets, name: String, path: &str, pos,
                    right: bool, clock: &dnf_game::animation::CNRDAnimation, alpha: u8| {
            draw_scaled(scene,assets,name,path,pos,right,clock,alpha,1.)
        };
        if let Some(m) = self.battle.monsters.get(index) {
            if m.visible() {
                let [owner, uid] = m.identity();
                let body = m.body_layer();
                let layers = m.layers();
                let color = m.action_color();
                let body_tint = m.frenzy_color();
                // ADDC40 已覆盖每帧的实际比例，不能再次乘 ANI 或怪物原始体型。
                let scale = if m.animation.image_rate.is_some() { 1. } else { m.motion_scale() };
                // AD8760 的末参为零，按负层、主体、非负层重画当前外观。只给常规绘制登记影子和霸体。
                let appearance = |scene: &mut Scene, assets: &mut Assets, name: &str, pos, alpha,
                                  tint: Option<[u8; 4]>| -> Result<Option<usize>> {
                    // ADABCD 的 ACT 空主体没有可绘制的帧和影子。独立附层和异常仍照常绘制。
                    if m.animation.clip.frames.is_empty() {
                        return Ok(None);
                    }
                    let first = scene.states.len();
                    // 4A71F3、4A74F0 只平移当前外观的屏幕原点，保留影子、碰撞与深度排序的世界位置。
                    let [x,y] = world.screen_position(pos, Layer::Normal);
                    let [dx,dy] = m.object_draw_offset();
                    let screen = [x + dx, y + dy];
                    let contact=m.absorption_overlay().or_else(||scene.contact_overlay(m.identity()));
                    for (n, path) in layers.iter().enumerate() {
                        let path = if n == body {
                            path.clone()
                        } else {
                            // 4DBD90 在装配时只复制双方共有的帧延迟。
                            let timing = if std::ptr::eq(m.layer_animation(n), &m.animation) { &layers[body] } else { path };
                            assets.varied_animation(path, m.layer_variation(n).unwrap_or_default(), timing)?
                        };
                        let id = scene.add_control(
                            Control::new(format!("{name}-{n}"), screen, Parameters::Animation { path })?,
                            assets,
                        )?;
                        scene.set_alpha(id, alpha)?;
                        let state = &mut scene.states[id.index()];
                        state.animation_color = tint.or_else(|| color.map(|v| v.0));
                        if n == body {
                            if tint.is_none() {
                                state.animation_overlay = contact.or_else(||m.eye_death_overlay()).or_else(|| body_tint.map(|rgba| (2, rgba)));
                            }
                            scene.sync_game_animation(id, &m.animation, !m.right, scale)?;
                        } else {
                            // AD8030 短附层的空帧只跳过本层，卸装的部件也不能在叠画中重新出现。
                            state.visible = m.layer_enabled(n);
                            if tint.is_none() {
                                state.animation_overlay = contact.or_else(||m.weapon_overlay(n));
                            }
                            scene.sync_game_layer(id, m.layer_animation(n), !m.right, scale)?;
                        }
                    }
                    Ok(Some(first))
                };
                // 7AD5E3 登记的临时 ACT 独立于入场主体，共用地图投影和动画绘制。
                if let Some((right, layers)) = m.entrance_layers() {
                    for (n, (layer, [dx, dy])) in layers.enumerate() {
                        let mut pos = m.position();
                        pos[0] += if right { dx } else { -dx };
                        pos[1] += dy;
                        draw(scene, assets, format!("mob-entry-{owner}-{uid}-{n}"), &layer.path,
                             pos, right, &layer.clock, m.alpha())?;
                    }
                }
                let mut first = None;
                for (n, (position, alpha)) in m.knight_traces().into_iter().enumerate() {
                    appearance(scene, assets, &format!("mob-trace-{uid}-{n}"), position, alpha, None)?;
                }
                // 848870 后层画上校残影，前层画普通脉动或两种伊凡共用的预警。
                let ivan = |scene: &mut Scene, assets: &mut Assets, front| -> Result<()> {
                    if let Some(([dx, dy], rgba)) = m.ivan_overlay(front) {
                        let [x, y, z] = m.position();
                        appearance(scene, assets, &format!("mob-ivan-{owner}-{uid}-{front}"),
                            [x + dx, y + dy, z], 255, Some(rgba))?;
                    }
                    Ok(())
                };
                // 7EB042、7EB0A6 的末参恒为 1。两遍直接绘制在 5052D0 外侧，独立于主体朝向。
                let stones = |scene: &mut Scene, assets: &mut Assets, back| -> Result<()> {
                    if let Some(sub) = m.nugol_stone(back) {
                        draw_scaled(scene, assets, format!("mob-stones-{owner}-{uid}-{back}"),
                            &sub.path, m.position(), false, &sub.clock, 255, sub.scale)?;
                    }
                    Ok(())
                };
                stones(scene, assets, true)?;
                ivan(scene, assets, false)?;
                for back in [true, false] {
                    if !back {
                        first = appearance(scene, assets, &format!("mob-{owner}-{uid}"),
                            m.position(), m.alpha(), None)?;
                    }
                    // AE3AC0…AE3B73 负层在主体后面。翻面只对 X 偏移取反。
                    for (n, (sub, [dx, dy])) in m.attached.iter().chain(m.native_appendage_layers()).chain(m.script_armor_layers()).enumerate() {
                        if (sub.layer < 0) != back {
                            continue;
                        }
                        let mut pos = m.position();
                        pos[0] += if m.right { *dx } else { -*dx };
                        pos[1] += *dy;
                        // ADDAC0 的实例倍率由绘制器在 ANI 逐帧倍率之后乘一次，不能丢失怪物附层的缩放。
                        draw_scaled(
                            scene, assets,
                            format!("mob-sub-{owner}-{uid}-{n}"),
                            &sub.path,
                            pos,
                            m.right,
                            &sub.clock,
                            m.alpha(), sub.scale)?;
                    }
                    if let Some(statuses) = &m.statuses {
                        let projection = crate::actor_view::status::Projection {
                            screen: world.screen_position(m.position(), Layer::Normal),
                            height: m.hit_height(),
                            z: m.position()[2],
                            mirrored: !m.right,
                            damage: m.state == dnf_game::dungeon::battle::State::Damage,
                            alpha: m.alpha(),
                        };
                        for (n, layer) in statuses
                            .layers()
                            .enumerate()
                            .filter(|(_, l)| l.back == back)
                        {
                            projection.draw(
                                scene,
                                assets,
                                format!("mob-status-{owner}-{uid}-{n}"),
                                layer,
                                first
                                    .map(|start| start + body)
                                    .filter(|_| GetAnimationFrameIndex(&m.animation).is_some()),
                            )?;
                        }
                    }
                }
                for (n,(path,clock,pos,scale)) in m.vilmark_layers().enumerate() {
                    let id=scene.add_control(Control::new(format!("mob-vilmark-{owner}-{uid}-{n}"),
                        world.screen_position(pos,Layer::Normal),Parameters::Animation{path:path.to_owned()})?,assets)?;
                    scene.set_alpha(id,m.alpha())?;
                    scene.sync_game_animation(id,clock,!m.right,scale)?;
                }
                ivan(scene, assets, true)?;
                stones(scene, assets, false)?;
                // 861310 在 5052D0 之后再走 AD8760，只按历史坐标重画当前动作。
                for (n, (position, alpha)) in m.elite_traces().into_iter().enumerate() {
                    appearance(scene, assets, &format!("mob-trace-{uid}-{n}"), position, alpha, None)?;
                }
                if let Some((path, clock, alpha)) = m.heart_light() {
                    draw(scene, assets, format!("mob-heart-light-{owner}-{uid}"), path, m.position(), m.right, clock, alpha)?;
                }
                // 86252A、86261D 与 80AA20 都向 AD8760 提交单色加色叠画。
                if let Some(([dx, dy], rgba)) = m.knight_overlay().or_else(||m.ridge_overlay(rand::random)) {
                    let [x, y, z] = m.position();
                    appearance(scene, assets, &format!("mob-tint-{uid}"),
                        [x + dx, y + dy, z], 255, Some(rgba))?;
                }
                for (n, visual) in m.recovery.iter().enumerate() {
                    let mut point=m.position();
                    point[2]+=visual.effect.offset[2];
                    draw(scene, assets, format!("mob-recovery-{}-{n}",m.identity()[1]),&visual.effect.path,
                        point,true,&visual.effect.animation,m.alpha())?;
                }
                for (n, (path, clock)) in m.act_layers().enumerate() {
                    draw(scene, assets, format!("mob-act-{}-{n}",m.identity()[1]),path,m.position(),true,clock,255)?;
                }
                for(n,(path,clock,point,right))in m.knight_layers().into_iter().enumerate(){
                    draw(scene, assets, format!("mob-title-{}-{n}",m.identity()[1]),path,point,right,clock,255)?;
                }
                if let Some(first) = first {
                    let position = m.position();
                    scene.shadows.register(first..first + layers.len(), body,
                        world.screen_position(position, Layer::Normal), position);
                }
                if let Some(first) = first
                    && let Some(effect) = crate::actor_view::BodyEffects::monster(m, layers.len(), body) {
                    scene.actor_effects.insert(first,effect);
                }
                for (n, visual) in m.buff_visuals().enumerate() {
                    scene.add_common_visual(
                        assets,
                        world,
                        format!("mob-buff-{}-{}-{n}", m.identity()[0], m.identity()[1]),
                        m.position(),
                        visual,
                    )?;
                }
                if m.shows_overhead_gauge() {
                    let [x, y] = world.screen_position(m.position(), Layer::Normal);
                    crate::appearance::draw_monster_gauge(
                        scene, assets, &format!("mob-{owner}-{uid}"), [x, y - m.hit_height()],
                        crate::game_ui::GaugeValue { current: m.hp, maximum: m.max_hp() },
                    )?;
                }
                if let Some(width)=m.casting_gauge_width(){
                    crate::actor_view::ActorView::draw_casting_gauge(
                        &format!("mob-{}-{}",m.identity()[0],m.identity()[1]),scene,assets,
                        world.screen_position(m.position(),Layer::Normal),m.hit_height(),width)?;
                }
                // 公共头顶排版让气泡避开实际绘制的姓名和所有属性行。
                let position = world.screen_position(m.position(), Layer::Normal);
                // 7CAEA3…7CAF8B 每一位均取 Ez8_Num 的原始帧，站立及跳向光标时跟随同一世界锚点。
                if let Some(digits)=m.ez8_display(local_team) {
                    let [owner,uid]=m.identity();
                    for (frame,dx) in digits.into_iter().zip([-31,-16,-1,6,18]) {
                        crate::layout::image(scene,assets,&format!("ez8-{owner}-{uid}-{dx}"),
                            "Monster/Gunner/Ez8/Ez8_Num.img",frame,[position[0]+dx,position[1]-63])?;
                    }
                }
                let top = self.overhead_names.draw(scene, assets, font, m, position, local_team)?;
                if let Some(balloon) = self.monster_balloons.get(&m.identity()) {
                    balloon.draw_object(scene, assets, font, m.identity(), [position[0], top])?;
                }
            }
            return Ok(());
        }
        let i = index - self.battle.monsters.len();
        if let Some(&([owner, uid], o)) = objects.get(i) {
            if !o.dead
                && let Some(clock) = &o.animation
            {
                // 69B240 的四层倍率与角色物件共用显示接口，碰撞框已在实例安装时缩放。
                for back in [true,false] {
                    if !back {
                        draw_scaled(
                            scene, assets,
                            format!(
                                "mob-{}-{}-object-{}",
                                owner,
                                uid,
                                o.id
                            ),
                            o.animation_path(),
                            o.position(),
                            o.animation_right(),
                            clock,
                            o.motion.opacity(), o.body_scale())?;
                    }
                    for (j, sub) in o.object_layers().iter().enumerate() {
                        if sub.ground || (sub.layer < 0) != back {continue;}
                        draw_scaled(
                            scene, assets,
                            format!(
                                "mob-{}-{}-object-{}-layer-{j}",
                                owner,
                                uid,
                                o.id
                            ),
                            &sub.path,
                            o.position(),
                            o.motion.right,
                            &sub.clock,
                            o.motion.opacity(), sub.scale * o.layer_scale(sub.layer))?;
                    }
                }
                // 6BE4F0 的前景覆盖只复用同一帧，不能复制攻击物件。
                if let Some(color)=o.native_overlay(){
                    let id=scene.add_control(Control::new(format!("mob-overlay-{owner}-{uid}-{}",o.id),
                        world.screen_position(o.position(),Layer::Normal),Parameters::Animation{path:o.animation_path().to_owned()})?,assets)?;
                    scene.sync_game_animation(id,clock,!o.motion.right,o.body_scale())?;
                    scene.states[id.index()].animation_color=Some(color);
                }
                for (j, ([dx, dz], tile)) in o.laser_segments().enumerate() {
                    let [x, y, z] = o.position();
                    draw(
                        scene, assets,
                        format!(
                            "mob-{}-{}-object-{}-tile-{j}",
                            owner,
                            uid,
                            o.id
                        ),
                        &tile.path,
                        [x + dx, y, z + dz],
                        o.motion.right,
                        &tile.clock,
                        o.motion.opacity())?;
                }
            }
            return Ok(());
        }
        let i = i - objects.len();
        if let Some(a) = self.battle.apcs.get(i) {
            if !a.acknowledged {
                // 创建消息可在两帧之间抵达；下一次战斗更新统一装载角色层。
                let Some(view) = self.apc_views.get(i) else { return Ok(()) };
                view.draw_in_map_body(scene, assets, world, &a.player, false, a.unsummoning())?;
                let r = &a.player.runtime;
                if let Some(clock) = a.unsummon_animation() {
                    let screen = world.screen_position(r.position(), Layer::Normal);
                    let id = scene.add_control(
                        Control::new(format!("apc-unsummon-{}", a.identity()[1]), screen,
                            Parameters::Animation { path: dnf_game::dungeon::battle::Apc::UNSUMMON.into() })?,
                        assets,
                    )?;
                    scene.sync_game_animation(id, clock, false, 1.)?;
                }
                let [x, y] = world.screen_position(r.position(), Layer::Normal);
                let head = [x, y - r.height];
                view.draw_apc_status(scene, assets, font, a, head)?;
                view.balloon.draw(scene, assets, font, a.identity()[1], head)?;
            }
            return Ok(());
        }
        if let Some(c) = self.battle.monster_circles().get(i - self.battle.apcs.len()) {
            for (layer, (path, clock)) in c.layers.iter().enumerate() {
                if !IsEnd(clock) {
                    draw(scene, assets, format!("monster-circle-{i}-{layer}"), path, c.position, c.right, clock, 255)?;
                }
            }
        }
        Ok(())
    }
    /// 仅输出离屏测试数据，不向游戏画面添加文字。
    pub(super) fn inspect(&self) -> serde_json::Value {
        let frame = self.deaths.scene.frame();
        // 物件行只在离屏快照中采集，单独构造以免扩展整份房间宏。
        let monsters=self.battle.monsters.iter().map(|m| {
            let objects=m.objects.instances.iter().filter(|o|!o.dead)
                .map(|o|(o.local_identity(),o.definition.index,o.position(),o.level)).collect::<Vec<_>>();
            serde_json::json!({
                "uid":m.info.monster_unique_id,"identity":m.identity(),"source":m.source(),"team":m.team(),
                "master":m.master(),"ai_condition":m.ai_condition(),"index":m.info.monster_index,"kind":m.info.monster_type,
                "position":m.position(),"hp":m.hp,"max_hp":m.max_hp(),"level":m.info.monster_level,
                "state":format!("{:?}",m.state),"frame":m.animation.frame,"hostile":m.hostile,
                "statuses":m.statuses.iter().flat_map(|s|s.active().map(|(kind,_)|kind)).collect::<Vec<_>>(),
                "confirmed":m.acknowledged,"visible":m.visible(),"alpha":m.alpha(),
                "projectiles":m.objects.instances.len(),"object_rows":objects
            })
        }).collect::<Vec<_>>();
        serde_json::json!({"paid_gold":self.window.as_ref().and_then(|w|w.paid_gold()),"paid_owners":self.window.as_ref().map(|w|w.paid),"card_cost":self.window.as_ref().map(|w|w.reward.cost),"owners":self.owners,"peer_hits":self.battle.received_hits,"object_hits":self.battle.received_object_hits,"result_stage":self.window.as_ref().map(crate::global::stage::GetResultState),"result_ms":self.window.as_ref().map(|w|w.elapsed),"party_exp":self.window.as_ref().map(|w|w.reward.party),"channel_exp":self.window.as_ref().map(|w|w.reward.channel),"impacts":self.impacts.len(),"open":self.battle.open(),"locked":self.passage.locked(),"gate_directions":self.passage.directions,"moving":self.moving,"clear":self.cleared,"result":self.result,"reward":self.reward,"claimed":self.claimed,
        "gauge":self.gauge.as_ref().map(super::gauge::MonsterGauge::inspect),
        "finale_ms":self.finale.elapsed,"death_particles":self.deaths.scene.particles.len(),
        "particle_frame":[frame.grade,frame.score,frame.room_start],
        "death_effects":self.battle.death_effects.iter().map(|e|
            (e.identity,e.action,e.position,e.image,e.at)).collect::<Vec<_>>(),
        "pieces":self.deaths.scene.particles.iter().filter_map(|p|p.image.as_ref().map(|(path,frame)| (path,frame,p.motion.position))).collect::<Vec<_>>(),
        "loot_choice":self.loot.choice.as_ref().map(|v|v.uid),
        "loot_dice":self.loot.dice.iter().map(|d|(&d.points,d.winner)).collect::<Vec<_>>(),
        "ground_images":self.ground.values().map(|d|(&d.image,d.frame,d.rotation)).collect::<Vec<_>>(),
        "ground":self.ground.values().map(|d|(&d.item,d.position)).collect::<Vec<_>>(),
        "monsters":monsters})
    }
}

impl DungeonScene {
    /// 4DE7C0、4E3C90 使用本图实际出生点。地面物品保留 UID、归属和拾取记录。
    #[cfg(all(debug_assertions, not(feature = "packaged")))]
    pub(crate) fn rescue(&mut self, active: &mut ActiveCharacter, items: bool) {
        use dnf_game::character::state::CharacterState;
        let used = &mut self.rescued[usize::from(items)];
        if *used || self.pvp.is_some() || self.transition.is_some() || self.confirmed_at.is_none() {
            return;
        }
        let [x, y] = self.map_start;
        if items {
            for drop in self.combat.ground.values_mut() {
                drop.position = [x, y, 0];
                drop.motion = None;
                drop.rotation = 0.;
                drop.check_at = None;
                *used = true;
            }
        } else {
            let player = &mut active.player.runtime;
            if GetState(&player.action) == CharacterState::Standing
                && !player.hp.dead
                && player.teleport(self.world.collision_map(), [x, y, 0])
            {
                self.world.follow_world([x, y]);
                self.previous = None;
                *used = true;
            }
        }
    }

    /// 494893…494A03、495D17 只在建房时计算。换房后重访保留已经消耗的绑定。
    pub(super) fn bind_map_contents(&mut self, local: &ActiveCharacter) -> Result<()> {
        let Some(traps) = &mut self.world.traps else {
            return Ok(());
        };
        if traps.bound {
            return Ok(());
        }
        let room = self.entry.room().context("missing room")?;
        let start = &room.start;
        let mut seats = [None; 4];
        seats[usize::from(self.local_seat.unwrap_or_default())] = Some(local.actor_id);
        for m in &self.others {
            seats[usize::from(m.seat)] = Some(m.active.actor_id);
        }
        traps.dungeon_index = GetDuegonIndex(&self.entry);
        let cell = if let Some(layout) = self.entry.layout() {
            self.entry.script().mazes[usize::from(layout.info.maze_index)].cell(start.position.map(i32::from))?
        } else {
            ensure!(self.entry.tower_floor().is_some() && self.world.map.dungeon.special_passive_objects.is_empty(),
                "missing maze for special objects");
            0
        };
        let seed = start
            .map_random_seed
            .wrapping_add(u32::from(GetMapIndex(room)))
            .wrapping_add(u32::from(cell))
            .wrapping_add(seats.iter().flatten().count() as u32)
            .wrapping_add(
                seats
                    .into_iter()
                    .map_while(|s| s)
                    .map(u32::from)
                    .sum::<u32>(),
            );
        let offset = self.world.map.passive_objects.len() + room.gates.len();
        let contents = dnf_game::dungeon::buildings::Contents::bind(
            &self.world.map.dungeon.special_passive_objects,
            start,
            seed,
        )?;
        for (i, value) in contents.into_iter().enumerate() {
            traps.contents.insert((i + offset).try_into()?, value);
        }
        // 629930 的 +114 → +94 → +A4 来自 495F6B，+B8 才是基准等级。
        traps.minimum_required_level = self.entry.script().minimum_required_level;
        traps.basis_level = self.entry.script().basis_level;
        traps.reference_hp = self.combat.battle.gauge_reference_hp;
        traps.world.map_random_seed = start.map_random_seed;
        traps.bound = true;
        Ok(())
    }

    /// 释放一次即移出绑定表，掉落、隐藏怪和残留足迹都使用同一 MAP 实例。
    pub(super) fn release_map_contents(&mut self, assets: &Assets, now: i32) -> Result<()> {
        let pvf = &assets.pvf;
        let Some(traps) = &mut self.world.traps else {
            return Ok(());
        };
        let releases = traps.world.take_map_releases();
        for (team, position) in traps.world.take_bells() {
            self.combat.battle.ring_bell(team, position, now);
        }
        for [net, row] in releases {
            if net != dnf_protocol::peer::MAP_OBJECT_NETWORK {
                continue;
            }
            let Some(contents) = traps.contents.remove(&row) else {
                continue;
            };
            let motions = dnf_game::dungeon::buildings::DropMotion::scatter(&contents, row, now);
            let mut source = traps.world.instances.iter_mut().find(|o|
                !contents.grass && !o.dead && o.local_identity() == [net, row]);
            for (item, mut motion) in contents.items.into_iter().zip(motions) {
                if let Some(o) = source.as_deref_mut() {
                    motion.register_source(o);
                }
                self.combat.place_drop(assets, item.ground(), motion, now)?;
            }
            for m in contents.monsters {
                self.combat.battle.release_box_monster(
                    pvf,
                    self.entry.room().context("missing room")?,
                    m,
                    contents.position,
                    now,
                )?;
            }
        }
        self.world.refresh_map_collision();
        Ok(())
    }
    /// 622390 → 622260 在战斗状态改变时切换通道附件，敌人重新入场时关闭已打开的门。
    fn sync_gates(&mut self, assets: &mut Assets) -> Result<()> {
        let open = self.combat.battle.open();
        if self.combat.gates_open == open {
            return Ok(());
        }
        let room = self.entry.current_mut().context("missing room")?;
        let gates = pathgates(assets, room, open)?;
        let start = self
            .world
            .objects
            .len()
            .checked_sub(gates.len())
            .context("missing gates")?;
        for (old, new) in self.world.objects[start..].iter_mut().zip(gates) {
            ensure!(old.id == new.id, "pathgate order changed");
            old.animations = new.animations;
        }
        self.combat.gates_open = open;
        Ok(())
    }
    /// 通知 29 切图，按返回方向选门和朝向，不重新创建角色或恢复生命。
    pub(crate) fn change_room(
        &mut self,
        assets: &mut Assets,
        maps: &MapCatalog,
        frame: &Frame,
        active: &mut ActiveCharacter,
        data: &mut dnf_protocol::player::PlayerData,
        now: i32,
    ) -> Result<()> {
        let old = self.combat.position;
        let tower = self.entry.tower_floor().is_some();
        let reuse = !tower && matches!(StartMap::parse(&frame.body)?.info, MapInfo::Reuse);
        self.entry.notify(&assets.pvf, maps, frame)?;
        let room = self.entry.loading_room()?;
        let mut world = MapScene::load_dungeon(assets, maps, room)?;
        let mut combat = RoomCombat::load(assets, maps, room, reuse, now)?;
        combat.battle.enter_from(&self.combat.battle, now);
        if reuse && let Some(mut saved)=self.saved_objects.remove(&combat.position) {
            combat.battle.hell_waves = std::mem::take(&mut saved.hell_waves);
            world.objects.retain(|o|!o.dynamic());
            world.collision_map.passive_objects.clear();
            world.collision_map.passive_objects.extend(world.objects.iter().filter_map(|o| o.collision.clone()));
            world.traps=Some(saved);
            world.refresh_map_collision();
            room.collision.passive_objects.clone_from(&world.collision_map().passive_objects);
        }
        let (area, facing) = if tower {
            (room.start_area.context("missing tower spawn")?, dnf_game::character::movement::MovementDirection::Right)
        } else {
            let gate = room.gates.iter().find(|g| g.destination == Some(old.map(i32::from)))
                .context("missing return gate")?;
            (gate.area(), gate.entry_facing())
        };
        let mut members = [None; 4];
        members[usize::from(self.local_seat.unwrap_or_default())] = Some(active.actor_id);
        for m in &self.others {
            members[usize::from(m.seat)] = Some(m.active.actor_id);
        }
        let living: Vec<_> = std::iter::once(&*active)
            .chain(self.others.iter().map(|m| &m.active))
            .filter(|a| !a.player.runtime.hp.dead)
            .filter_map(|a| a.player.runtime.network_identity)
            .collect();
        let old_ids = self.combat.battle.apcs.iter().map(|a| a.identity()[1]).collect::<Vec<_>>();
        self.combat.battle.release_fire_resistance_auras(std::iter::once(&mut active.player)
            .chain(self.others.iter_mut().map(|m|&mut m.active.player)))?;
        let apcs = combat.battle.transfer_apcs_at(
            &mut self.combat.battle, &mut self.summons, room, area, facing, &living, now,
        )?;
        // 继续使用已装载的职业、装扮和装备层。上一帧刚创建且还未绘制的对象在末尾补齐。
        combat.apc_views.extend(old_ids.into_iter().zip(self.combat.apc_views.drain(..))
            .filter_map(|(uid, view)| apcs.contains_key(&uid).then_some(view)));
        combat.prepare_apc_views(assets)?;
        if self.others.is_empty() {
            combat.battle.drain_solo_removals(&mut self.outgoing);
        }
        let place = |a: &mut ActiveCharacter| -> Result<[i32; 2]> {
            let point = room.spawn_at(a.actor_id, a.player.runtime.footprint, area)?;
            a.player.runtime.resources.statuses.transfer_sources(&members, &apcs);
            a.player.leave_room_objects(now)?;
            a.effects.change_room(room.start.map_random_seed, now);
            for axis in &mut a.player.runtime.physics.axes {
                axis.velocity = 0.;
            }
            a.player.runtime.resources.facing = facing;
            party::place(room, a, now, point)?;
            Ok(point)
        };
        let map_start = place(active)?;
        #[cfg(all(debug_assertions, not(feature = "packaged")))]
        { self.map_start = map_start; }
        world.follow_world(map_start);
        for m in &mut self.others {
            place(&mut m.active)?;
            m.reset_room();
        }
        self.impacts = Default::default();
        self.shake = Default::default();
        self.npcs.clear();
        self.equipment_state = None;
        self.equipment_dead = active.player.runtime.hp.dead;
        self.last_object_hit = None;
        self.last_object_stuck = -1;
        self.materials.change_room(active)?;
        if !tower {
            self.ground.insert(old, std::mem::take(&mut self.combat.ground));
            combat.ground = self.ground.remove(&combat.position).unwrap_or_default();
        }
        for drop in combat.ground.values_mut() {
            drop.check_at = Some(now);
        }
        combat.battle.score = std::mem::take(&mut self.combat.battle.score);
        combat.battle.score.reset_room_attacks();
        combat.battle.score.spawn(combat.battle.monsters.iter().filter(|m|m.is_map_monster()).count()+combat.battle.apcs.iter().filter(|a|a.hostile()).count());
        if !tower && let Some(mut previous)=self.world.traps.take(){
            // 550C45 → 51DB91 撤下离场受体。631820 清池子的受体计时，4FEAF0 删除普通命中历史。
            // 回访保留机关实例、动作和掉落绑定，离场的玩家、APC 与怪物均不留在场地接触表中。
            previous.egg_fields.clear();
            previous.world.clear_map_gravity();
            for o in previous.world.instances.iter_mut().filter(|o| o.target_controlled_field()) {
                o.history.reset_for_attack();
            }
            previous.hell_waves = std::mem::take(&mut self.combat.battle.hell_waves);
            self.saved_objects.insert(old,previous);
        }
        self.combat = combat;
        self.previous = None;
        self.world = world;
        self.confirmed_at = None;
        self.loaded_at = 0;
        self.sync_gates(assets)?;
        if !reuse {
            self.consume_room_fatigue(data);
        }
        Ok(())
    }
    /// 命令 127 的槽表校验由网络发送入口追加。
    fn report_boss(commands: &mut Vec<(u16, Vec<u8>)>, actor: u16, uid: u16) {
        let mut body = actor.to_le_bytes().to_vec();
        body.extend(uid.to_le_bytes());
        commands.push((BOSS_CHECK, body));
    }
    /// 领主控制者在 38 和 127 之间离开时，由当前房主补交本人校验。
    pub(super) fn resume_deaths(&mut self) {
        for m in &self.combat.battle.monsters {
            if m.is_map_monster()
                && m.acknowledged
                && IsBoss(m.info.monster_type)
                && m.master().is_none()
            {
                Self::report_boss(
                    &mut self.commands,
                    self.combat.battle.local_actor(),
                    m.info.monster_unique_id,
                );
            }
        }
        // retain_control 已将离线控制者的 APC 交给现任房主，收到过 127 的对象无需重交。
        let c = &mut self.combat;
        for a in &c.battle.apcs {
            let uid = a.info.monster_unique_id;
            if a.hostile()
                && IsBoss(a.info.monster_type)
                && a.acknowledged
                && IsMyControlObject(&a.player.runtime)
                && c.boss_checks.insert(uid)
            {
                Self::report_boss(&mut self.commands, c.battle.local_actor(), uid);
            }
        }
    }
    /// 首次本地击杀只报告对象身份，掉落和开门必须等频道确认。
    pub(super) fn advance_battle(
        &mut self,
        active: &mut ActiveCharacter,
        now: i32,
        assets: &mut Assets,
    ) -> Result<()> {
        self.collect_apc_contacts(active,now)?;
        let training=self.training();
        let c = &mut self.combat;
        let id = active.actor_id;
        if c.battle.hell_waves.take_start() {
            self.commands.push((dnf_protocol::dungeon::HELLPARTY_START, Vec::new()));
        }
        c.prepare_apc_views(assets)?;
        let player = &mut active.player;
        for member in &mut self.others {
            c.battle
                .resolve_controlled_areas(&mut member.active.player, now, true)?;
        }
        let targets = self
            .others
            .iter()
            .map(|m| &m.active.player)
            .collect::<Vec<_>>();
        if let Some(traps) = &mut self.world.traps {
            c.battle.sync_chandeliers(&mut traps.world, now)?;
        }
        c.battle.install_attack_targets(self.world.traps.as_ref().map(|t| &t.world));
        for object in self.world.objects.iter_mut().filter(|o| matches!(o.id, 1066..=1068)) {
            if object.siroco_scream(now, c.battle.open()) {
                player.runtime.resources.play("R_SIROCO_SCREAM");
                c.battle.siroco_scream(now)?;
            }
        }
        c.battle.include_static_objects(self.world.objects.iter()
            .filter(|o|o.map_row.is_some() && !o.dynamic()).map(|o|(o.id,o.position,o.team)));
        c.battle.refresh_apc_summons(&self.summons);
        let deaths = c.battle.update_with_objects(
            player, &self.world.collision_map, now, &targets,
            self.world.traps.as_mut().map(|t| &mut t.world),
        )?;
        c.battle.deliver_apc_skill_circles(&assets.pvf, &mut self.summons, now,
            std::iter::once(&player.objects).chain(targets.iter().map(|p| &p.objects))
                .chain(self.world.traps.iter().map(|t| &t.world)))?;
        drop(targets);
        c.battle.apply_status_mirrors(self.others.iter_mut().map(|m|&mut m.active.player))?;
        c.battle.apply_consumed_objects(self.others.iter_mut().map(|m|&mut m.active.player))?;
        for member in &mut self.others {
            c.battle.apply_native_actor_commands(&mut member.active.player,self.world.collision_map())?;
            c.battle.resolve_smasher(&mut member.active.player,Some(&mut player.objects),true,now)?;
            c.battle.sync_body_hits(&mut member.active.player,true,now)?;
            if let Some(seat)=self.local_seat{
                member.active.player.publish_gravity_landings(&mut player.objects,seat,&mut self.outgoing)?;
            }
        }
        // 501510 由怪物自己的文字对象显示。05 回放与本地切换复用同一词条和气泡。
        for m in c.battle.monsters.iter_mut().filter(|m| !m.acknowledged) {
            let id = m.identity();
            if let Some(text) = m.take_speech(|| player.runtime.damage.random_value())
                && let Some(line) = assets.optional_script_text(text)? {
                c.monster_balloons.entry(id).or_default().show(&line);
            }
        }
        // 6C31C0 的数字与普通发言使用同一个 539A70 文字对象。
        for (target,seconds) in c.battle.take_counter_balloons() {
            let text=seconds.to_string();
            if player.runtime.network_identity==Some(target) {
                self.view.balloon.show(&text);
            } else if let Some(member)=self.others.iter_mut().find(|m|m.active.player.runtime.network_identity==Some(target)) {
                member.view.balloon.show(&text);
            } else if let Some((_,view))=c.battle.apcs.iter().zip(&mut c.apc_views).find(|(a,_)|a.identity()==target && !a.acknowledged) {
                view.balloon.show(&text);
            } else if c.battle.monsters.iter().any(|m|m.identity()==target && !m.acknowledged) {
                c.monster_balloons.entry(target).or_default().show(&text);
            }
        }
        let targets=self.others.iter().map(|m|&m.active.player).collect::<Vec<_>>();
        #[cfg(all(feature = "probe", not(feature = "packaged")))]
        let previous_count = c.battle.monsters.len();
        c.battle.resolve_monster_summons(
            &assets.pvf, self.world.collision_map(), player, &mut c.deaths.scene, now,
        )?;
        #[cfg(all(feature = "probe", not(feature = "packaged")))]
        if let Some(first) = c.battle.monsters.get(previous_count) {
            let added = &c.battle.monsters[previous_count..];
            let index = first.info.monster_index;
            let count = added.iter().filter(|m| m.info.monster_index == index).count();
            eprintln!("probe_spawn={index},{count},{now}");
        }
        for m in &mut c.battle.monsters {
            if let Some((text, duration)) = m.take_lord_balloon() {
                c.monster_balloons.entry(m.identity()).or_default().show_for(text, duration);
            }
        }
        c.battle.resolve_zealots(&assets.pvf, self.world.collision_map(), player, now)?;
        c.battle.create_apc_objects(&assets.pvf,self.world.collision_map(),player,&targets,now)?;
        for (a,view) in c.battle.apcs.iter_mut().zip(&mut c.apc_views) {
            if !a.acknowledged && !a.unsummoning() {
                if a.apply_pending_equipment(
                    &assets.pvf,
                    assets.equipped_catalog()?,
                    &active.equipment_rules,
                    now,
                )? {
                    let mut character = view.character.clone();
                    character.appearance = a.appearance();
                    view.refresh_appearance(assets, &mut a.player, &character)?;
                }
                if IsMyControlObject(&a.player.runtime) {
                    a.install_item_summon(&assets.pvf, &mut self.summons, self.local_seat.unwrap_or_default(), now)?;
                }
                // 本帧新建的 APC 也使用房间的投影与画质样本，和队友一样不计本机来源加成。
                let frame = dnf_game::particle_quality::EffectFrame {
                    local_owner: false,
                    ..player.particles.frame()
                };
                a.player.particles.configure(frame, &assets.particle_random);
                a.player.advance_particles(&assets.pvf)?;
                if let Some(text) = a.take_speech()
                    && let Some(line) = assets.optional_script_text(&text)?
                {
                    view.balloon.show(&line);
                }
            }
        }
        let local = player
            .runtime
            .network_identity
            .context("missing damage viewer")?;
        let mut reports = Vec::new();
        let mut damage_messages = Vec::new();
        for (p,position) in c.battle.take_native_damage_reports() {
            reports.push((p,position));
        }
        for a in &mut c.battle.apcs {
            let r = &mut a.player.runtime;
            let position = r.position();
            self.impacts.numbers.statuses(
                &mut r.resources.statuses,
                position,
                r.height,
                local,
                false,
                now,
            );
            for p in r.damage.reports.drain(..) {
                reports.push((p, position));
                if !targets.is_empty() {
                    damage_messages.push(p.message());
                }
            }
        }
        let mut statuses = Vec::new();
        let mut inflicted=Vec::new();
        for m in &mut c.battle.monsters {
            let target=m.identity();
            let position = m.position();
            for p in m.take_damage_reports() {
                reports.push((p, position));
                if !targets.is_empty() {
                    m.publish_damage_report(p, &mut damage_messages);
                }
            }
            if m.statuses.is_none() {
                continue;
            }
            let height = m.hit_height();
            // 523D10 只在实际创建时读取受击图；既有冰层及碎片保留自己的比例。
            let freeze_body = m.statuses.as_ref().filter(|s| s.needs_freeze_frame())
                .and_then(|_| m.first_damage_body())
                .map(|path| (path.to_owned(), m.motion_scale()));
            if let Some(states) = &mut m.statuses {
                if let Some((path, scale)) = freeze_body {
                    crate::actor_view::status::install_freeze_frame(assets, states, &path, scale)?;
                }
                if m.hostile {
                    for kind in states.take_inflicted_by(local) {inflicted.push((target,position,kind));}
                }
                for packet in states.outgoing.drain(..) {
                    if !targets.is_empty() {
                        statuses.push(packet.message()?);
                    }
                }
                self.impacts
                    .numbers
                    .statuses(states, position, height, local, false, now);
                states.advance_visuals(
                    &assets.pvf,
                    &mut player.particles,
                    position,
                    m.right,
                    now,
                )?;
            }
        }
        for &(p, position) in &reports {
            let own = c.battle.damage_owner(p.attacker, player);
            if training && p.damage>0 && c.battle.monsters.iter().any(|m|m.hostile && m.identity()==p.target) {
                self.analysis.record(p);
            }
            self.impacts.numbers.hit(
                p,
                position,
                own,
                Some(local),
                &mut player.runtime.damage,
                &self.world,
                now,
            );
        }
        if self.pvp.is_none() {
            if !training {c.advance_finale(now);}
            c.update_gauge(assets, now)?;
        }
        for m in &c.battle.monsters {
            if !training && m.needs_boss_check() && c.boss_checks.insert(m.info.monster_unique_id) {
                Self::report_boss(&mut self.commands, id, m.info.monster_unique_id);
            }
        }
        for effect in &c.battle.death_effects {
            c.deaths.emit(effect)?;
        }
        c.deaths.advance(now, player.particles.quality)?;
        if !targets.is_empty() {
            let first = self.outgoing.len();
            c.battle.collect_peer(
                player.runtime.network_identity.context("missing actor")?,
                c.position,
                now,
                &mut self.outgoing,
            )?;
            let index = self.outgoing[first..]
                .iter()
                .rposition(|m| m.opcode == dnf_protocol::peer::HIT)
                .map_or(first, |i| first + i + 1);
            self.outgoing.splice(
                index..index,
                statuses.into_iter().chain(damage_messages),
            );
            // 69B030 在命中回调中创建物件。先交付父物件的 13，再发子物件的 15。
            self.outgoing.extend(player.objects.take_messages());
        } else {
            c.battle.finish_solo_frame()?;
        }
        // 频道的击杀、评分、死亡及通关均为地下城流程。决斗场 46、47 由对战逻辑提交。
        if training {
            for (row,_) in &deaths {
                if let Some(m)=c.battle.monsters.iter_mut().find(|m|m.info.monster_unique_id==row.monster_unique_id && m.is_map_monster()) {
                    m.confirm_death()?;
                }
            }
        }
        if self.entry.is_arena() {
            c.battle.score.pending.clear();
            c.impacts.advance(c.battle.effects.drain(..), assets, now)?;
            return self.cast_apc_circles(active, now);
        }
        for delta in c.battle.score.pending.drain(..) {
            if !targets.is_empty() {
                self.outgoing.push(delta.message());
            }
        }
        for (m, killer) in deaths {
            let uid = m.monster_unique_id;
            let cmd = c.battle.death_command(&m, killer, rand::random())?;
            self.commands.push((DIE_MONSTER, cmd.body()?));
            if IsBoss(m.monster_type) && c.boss_checks.insert(uid) {
                Self::report_boss(&mut self.commands, id, uid);
            }
        }
        c.impacts.advance(c.battle.effects.drain(..), assets, now)?;
        // 本帧的新增敌人和死亡都已结算。席位召唤没有频道 38，不能只在收包时更新门。
        self.cast_apc_circles(active, now)?;
        self.sync_gates(assets)?;
        let c = &mut self.combat;
        let player = &mut active.player;
        let [x, y, _] = player.runtime.position();
        if player.runtime.hp.dead && !self.death_sent && !c.cleared {
            let mut body = (x as u16).to_le_bytes().to_vec();
            body.extend((y as u16).to_le_bytes());
            self.commands.push((DIE_CHARACTER, body));
            self.death_sent = true;
        }
        let Some(room) = self.entry.room() else {
            return Ok(());
        };
        // 54F1ED 只取有角色且未死亡的队伍席位。死亡队长仍须替存活队员提交。
        let mut positions = [None; 4];
        if !player.runtime.hp.dead {
            positions[usize::from(self.local_seat.unwrap_or_default())] = Some([x, y]);
        }
        for member in &self.others {
            let runtime = &member.active.player.runtime;
            if !runtime.hp.dead {
                let [px, py, _] = runtime.position();
                positions[usize::from(member.seat)] = Some([px, py]);
            }
        }
        if let Some(floor) = self.entry.tower_floor() {
            if let Some(elapsed)=c.tower.recovery(c.battle.open(),now) {
                let rate=self.entry.tower_recovery_rate(elapsed);
                for member in std::iter::once(player).chain(self.others.iter_mut().map(|m|&mut m.active.player)) {
                    member.tower_recovery(rate,now)?;
                }
            }
            if c.battle.is_host() && positions.iter().any(Option::is_some) && !c.moving {
                c.tower.attacks = c.battle.room_attack_counts();
                if let Some(body) = c.tower.stage(c.battle.open()) {
                    self.commands.push((DEATHTOWER_STAGE_COMMAND, body));
                } else if let Some(cmd) = c.tower.movement(floor, room.start.position, [x, y], now) {
                    c.moving = true;
                    self.commands.push((MOVE_MAP, cmd.body()));
                }
            }
        } else if let Some(cmd) = c.gate_request(&room.gates, positions, [x, y], now) {
            self.commands.push((MOVE_MAP, cmd.body()));
        }
        for r in c.battle.apcs.iter_mut().map(|a|&mut a.player.runtime) {
            if let Some(target)=r.network_identity {
                for kind in r.resources.statuses.take_inflicted_by(local) {
                    inflicted.push((target,r.position(),kind));
                }
            }
        }
        for (target,position,kind) in inflicted {
            self.inflicted_status(active,&assets.pvf,target,position,now,kind)?;
        }
        Ok(())
    }
    /// 通知 38 包含物品数及领主坐标，通知 31 后提交普通评分，35 后启动通关窗口。
    pub(crate) fn battle_frame(
        &mut self,
        assets: &mut Assets,
        frame: &Frame,
        seat: u8,
        local: &mut ActiveCharacter,
    ) -> Result<Option<dnf_pvf::quest::QuestEvent>> {
        use dnf_pvf::quest::{QuestEvent,ClearResult};
        let mut quest=None;
        let c = &mut self.combat;
        let mut r = Reader::new(&frame.body);
        match frame.opcode {
            REVIVAL_CHARAC_TIMEOUT => {
                // 437F7D 不读角色号，只有持有者接收通知并移除本机的 60h。
                r.finish()?;
                local.effects.clear_holy_blessing();
            }
            CHANGE_CHARAC_LIVE => {
                let actor = r.u16()?;
                let alive = r.u8()?;
                r.finish()?;
                ensure!(alive <= 2, "invalid character life state");
                let own = actor == local.actor_id;
                let target = if own {
                    local
                } else if let Some(m) = self.others.iter_mut().find(|m| m.active.actor_id == actor)
                {
                    &mut m.active
                } else {
                    return Ok(None);
                };
                let runtime = &mut target.player.runtime;
                // 重复的复活通知不能清掉后来才登记的状态，也不应重复创建冲击波。
                if alive != 0 && !runtime.hp.dead {
                    return Ok(None);
                }
                if own {
                    self.death_sent = alive == 0;
                    self.status_hud.reset_life();
                }
                if alive == 0 {
                    target.effects.clear_holy_blessing();
                    runtime.assign_hp(0, true);
                } else {
                    // 42B5E8..42B651 的 2 为三分之一恢复，币复活为 1。
                    if alive == 1 {
                        self.revivals = self.revivals.saturating_add(1);
                    }
                    target.revive_in_dungeon(&assets.pvf, seat, if alive == 2 { 3 } else { 1 })?;
                    target.projection.enter_dungeon(&mut target.player, &self.entry)?;
                }
            }
            USE_COIN if frame.kind == 1 => {
                self.coin_pending = false;
                if r.u8()? == 1 {
                    r.u16()?;
                } else {
                    r.u8()?;
                }
                r.padding()?;
            }
            MONSTER_DIED => {
                let death = MonsterDied::parse(&frame.body)?;
                let [x,y,_]=if let Some(a)=c.battle.apcs.iter_mut().find(|a|a.hostile()&&a.info.monster_unique_id==death.uid){
                    if a.acknowledged{return Ok(None)}
                    if !self.death_sent {
                        quest = Some(QuestEvent::Killed {
                            dungeon: GetDuegonIndex(&self.entry)
                                .context("missing dungeon index")?,
                            difficulty: self.entry.difficulty(),
                            enemy: u32::from(a.info.monster_index),
                            enemy_type: 2,
                        });
                    }
                    a.acknowledged=true;
                    a.player.runtime.assign_hp(0,true);
                    a.player.runtime.position()
                }else{
                    let m=c.battle.monsters.iter_mut().find(|m|m.is_map_monster()&&m.info.monster_unique_id==death.uid)
                        .context("unknown dead monster")?;
                    if m.acknowledged{return Ok(None)}
                    if m.hostile && !self.death_sent {
                        quest = Some(QuestEvent::Killed {
                            dungeon: GetDuegonIndex(&self.entry)
                                .context("missing dungeon index")?,
                            difficulty: self.entry.difficulty(),
                            enemy: u32::from(m.info.monster_index),
                            enemy_type: 1,
                        });
                    }
                    m.confirm_death()?;
                    if m.hostile { *self.gate_kills.entry(i32::from(m.info.monster_index)).or_default() += 1; }
                    m.drop_origin()
                };
                if let Some(n) = std::num::NonZeroU32::new(death.drops.len().try_into()?) {
                    let [x,y] = self.world.collision_map().drop_position([x,y], false).unwrap_or([x,y]);
                    for item in death.drops {
                        let motion = dnf_game::dungeon::buildings::DropMotion::monster(
                            death.uid, n, &item, [x, y, 0], c.ground_time,
                        );
                        c.place_drop(assets, item, motion, c.ground_time)?;
                    }
                }
                self.sync_gates(assets)?;
            }
            DROP_ITEM => {
                let (_, position, item) = GroundItem::read_drop(&frame.body)?;
                let motion = dnf_game::dungeon::buildings::DropMotion::discard(position, c.ground_time);
                c.place_drop(assets, item, motion, c.ground_time)?;
            }
            ITEM_PICKED => {
                c.confirm_pickup(&mut r, seat, assets)?;
            }
            BOSS_CHECK => {
                ensure!(r.u8()? == 1, "boss check rejected");
                let last = r.u8()?;
                ensure!(last <= 1, "invalid last boss flag");
                let uid = r.u16()?;
                r.finish()?;
                c.battle.boss_checked(uid, last == 1)?;
                if last == 1 && c.battle.is_host()
                    && let Some(traps) = &mut self.world.traps
                {
                    traps.world.destroy_required_objects(100)?;
                    self.world.refresh_map_collision();
                }
                c.boss_checks.insert(uid);
            }
            DEATHTOWER_RANKING if self.entry.tower_floor().is_some() && !c.cleared => {
                let ranking=TowerRanking::parse(&frame.body)?;
                assets.mount("dungeon-tower.json")?;
                c.tower_window=Some(result::TowerWindow::new(ranking));
                c.cleared=true;
            }
            DEATHTOWER_REWARD if c.tower_window.is_some() => {
                c.tower_window.as_mut().unwrap().reward(TowerRewards::parse(&frame.body)?);
            }
            DEATHTOWER_EPLP if c.tower_window.is_some() => {
                let remain=r.u8()?;
                r.finish()?;
                c.tower_window.as_mut().unwrap().rights(remain);
            }
            DUNGEON_CLEAR if !c.cleared => {
                r.finish()?;
                c.cleared = true;
                self.report = c.battle.score.report(self.others.len() + 1);
                self.commands.push((SET_PLAY_RESULT, self.report.body()));
            }
            PLAY_RESULT => {
                let bytes=r.take(7)?;
                r.finish()?;
                if c.result.is_none(){
                    let [hits, style, technique] = c.battle.score.quest_metrics();
                    quest = Some(QuestEvent::Cleared(ClearResult {
                        dungeon: self
                            .entry
                            .layout()
                            .context("missing dungeon layout")?
                            .info
                            .dungeon_index,
                        difficulty: self.entry.difficulty(),
                        members: (self.others.len() + 1).try_into()?,
                        elapsed_ms: u32::from_le_bytes(bytes[1..5].try_into()?).into(),
                        revivals: Some(self.revivals),
                        hits: Some(hits),
                        style: Some(style),
                        technique: Some(technique),
                        rank: Some(self.report.grade.into()),
                    }));
                }
                c.result=Some(bytes.try_into()?);
            }
            CLEAR_REWARD if c.reward.is_none() => {
                let reward = ClearReward::parse(&frame.body)?;
                ensure!(seat < 4, "invalid reward seat");
                reward.total()?;
                let window = result::ResultWindow::new(assets, reward, seat)?;
                c.reward = Some((
                    window.reward.base,
                    window.reward.rank,
                    window.gold(seat).unwrap_or_default(),
                ));
                c.window = Some(window);
            }
            SCORE_SCROLL_STATE if frame.kind == 1 && r.u8()? == 1 => {
                r.finish()?;
                if let Some(w) = &mut c.window {
                    w.score_scrolled();
                }
            }
            CARD_SELECT_RIGHT_STATE if frame.kind==1 && r.u8()?==1 =>{
                let rights=[r.u16()?,r.u16()?,r.u16()?,r.u16()?];
                r.finish()?;
                if let Some(w)=&mut c.window{w.rights(rights);}
            }
            SELECT_CARD if frame.kind == 1 => {
                if r.u8()? == 1 {
                    let mut owners = [255; 4];
                    let mut paid=[255;4];
                    let mut items:[Vec<(u32,u32)>;4]=Default::default();
                    for i in 0..4{
                        owners[i]=r.u8()?;
                        paid[i]=r.u8()?;
                        ensure!(paid[i]<4||paid[i]==255,"invalid paid card owner");
                        for _ in 0..r.u8()?{items[i].push((r.u32()?,r.u32()?));}
                    }
                    r.finish()?;
                    c.claimed |= owners.contains(&seat);
                    ensure!(
                        owners.iter().all(|&s| s == 255 || s < 4),
                        "invalid card owner"
                    );
                    c.owners = Some(owners);
                    if let Some(w) = &mut c.window {
                        w.confirm(owners);
                        w.confirm_paid(paid,items);
                    }
                }
            }
            DEATHTOWER_STAGE_COMMAND if frame.kind == 1 => {
                c.tower.reply(r.u8()? == 1, local.player.runtime.resources.now_ms);
            }
            MOVE_MAP if frame.kind == 1 => {
                c.moving = false;
                // 40FB70 只解除已提交标志，48FE51 仍限制再次提交的间隔。
            }
            _ => {}
        }
        Ok(quest)
    }
}

/// 真实怪物主体和装备同步后，左右朝向各绘制一次，对照关闭霸体的同帧像素。
#[cfg(test)]
#[test]
fn monster_armor_pixels() -> Result<()> {
    use crate::{canvas::Canvas, font::Font};
    use dnf_game::character::action_effects::ArmorFrame;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut dungeon, mut active) = super::meteor_test::setup(&mut assets, 0)?;
    let mut font = Font::new(assets.font()?)?;
    for right in [true, false] {
        let m = &mut dungeon.combat.battle.monsters[0];
        m.animation.advance(0)?;
        m.right = right;
        m.armor = Some(ArmorFrame { scale_delta: 0., color: [255, 0, 0], hit_offset: None });
        let [x, y, _] = m.position();
        dungeon.world.follow_world([x, y]);
        let mut scene = dungeon.scene(&mut assets, &mut font, &mut active)?;
        assert_eq!(scene.actor_effects.len(), 1);
        let mut with = Canvas::mobile()?;
        scene.render(&mut assets, &mut font, &mut with)?;
        scene.actor_effects.clear();
        let mut without = Canvas::mobile()?;
        scene.render(&mut assets, &mut font, &mut without)?;
        assert!(with.pixels.iter().zip(&without.pixels).any(|(a, b)| a != b));
    }
    Ok(())
}

/// 7D6281 只改变 HitRapid 实例。用原动画和怪物附层消费者检查两侧逐帧缩放、色值与实绘像素。
#[cfg(test)]
#[test]
fn fighter_nen_flower_hit_scale() -> Result<()> {
    use crate::{canvas::Canvas, font::Font};
    use dnf_game::{animation::AnimationClip, passive_object::AttachedAnimation};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("nen-skill-resources.json")?;
    let (mut dungeon, mut active) = super::meteor_test::setup(&mut assets, 0)?;
    let mut font = Font::new(assets.font()?)?;
    let path = "monster/fighter/animation/nenflower/hitrapid.ani";
    let ani = dnf_pvf::ani::Animation::parse_for_playback(&assets.pvf.read(path)?)?;
    let mut clock = dnf_game::global::animation::CreateAnimation(std::sync::Arc::new(AnimationClip::from_animation(&ani)?), 0)?;
    clock.advance(80)?;
    clock.rgb_override = Some([255, 255, 128]);
    let m = &mut dungeon.combat.battle.monsters[0];
    m.animation.advance(0)?;
    let [x, y, _] = m.position();
    let [owner, uid] = m.identity();
    let n = m.attached.len();
    m.attached.push((AttachedAnimation {
        offset: [0; 2], scale: 1., ground: false, path: path.into(), clock, layer: 11,
    }, [0, -33]));
    dungeon.world.follow_world([x, y]);
    for right in [false, true] {
        let mut frames = Vec::new();
        for scale in [0.8, 1.2] {
            let m = &mut dungeon.combat.battle.monsters[0];
            m.right = right;
            m.attached[n].0.scale = scale;
            let mut scene = dungeon.scene(&mut assets, &mut font, &mut active)?;
            let id = scene.find(&format!("mob-sub-{owner}-{uid}-{n}"))?;
            let player = scene.players[id.index()].as_ref().unwrap();
            let (frame, image) = player.drawing_frame(!right);
            assert!(image.is_some());
            assert_eq!(frame.scale, [if right { scale } else { -scale }, scale]);
            assert_eq!(scene.states[id.index()].animation_rgb, Some([Some(255), Some(255), Some(128)]));
            let mut canvas = Canvas::mobile()?;
            scene.render(&mut assets, &mut font, &mut canvas)?;
            frames.push(canvas.pixels);
        }
        assert!(frames[0] != frames[1], "HitRapid scale had no effect right={right}");
    }
    Ok(())
}

/// 61508 的武器由 ACT 附加。实际推进待机并分别核对左右朝向的武器像素。
#[cfg(test)]
#[test]
fn monster_action_pixels() -> Result<()> {
    use crate::{canvas::Canvas, font::Font};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut dungeon, mut active) = super::meteor_test::setup(&mut assets, 0)?;
    // 夹具不预挂职业包，验证进图后即可解码动作附层、光环主体和受体粒子。
    for path in [
        "sprite/character/swordman/effect/chargecrash/charge.img",
        "sprite/character/swordman/effect/illusionslash/slash.img",
        "sprite/character/mage/effect/bellatrix/supergirl_change_glows.img",
        "sprite/common/etc/auramaster.img",
        "sprite/common/etc/iceauraminionparticle.img",
    ] {
        assert!(assets.sprite_count(path)? > 0, "{path}");
    }
    let mut font = Font::new(assets.font()?)?;
    let mut maps = MapCatalog::load(&assets.pvf)?;
    let room = dungeon.entry.loading_room()?;
    let MapInfo::Create(data) = &mut room.start.info else { unreachable!() };
    maps.maps.get_mut(&room.map_index).unwrap().map.dungeon.monsters[0].index = 61508;
    data.monsters[0].monster_index = 61508;
    let mut battle = Battle::load(&assets.pvf, &maps, room, false, 0)?;
    battle.install_control(active.actor_id, None, 0);
    battle.update(&mut active.player, dungeon.world.collision_map(), 0, &[])?;
    dungeon.combat.battle = battle;
    for right in [true, false] {
        let m = &mut dungeon.combat.battle.monsters[0];
        assert_eq!(m.attached.len(), 1);
        assert!(m.attached[0].0.path.ends_with("/weapon/stay_wp.ani"));
        m.right = right;
        let [x, y, _] = m.position();
        dungeon.world.follow_world([x, y]);
        let [owner, id] = m.identity();
        let mut scene = dungeon.scene(&mut assets, &mut font, &mut active)?;
        let mut with = Canvas::mobile()?;
        scene.render(&mut assets, &mut font, &mut with)?;
        let control = scene.find(&format!("mob-sub-{owner}-{id}-0"))?;
        scene.set_alpha(control, 0)?;
        let mut without = Canvas::mobile()?;
        scene.render(&mut assets, &mut font, &mut without)?;
        assert!(with.pixels != without.pixels, "right={right}");
    }
    Ok(())
}

/// 复用洛兰的可见出生点，分别移除所有装备层，检查正反方向上主体以外的可见像素。
#[cfg(test)]
#[test]
fn monster_equipment_pixels() -> Result<()> {
    use crate::{canvas::Canvas, font::Font};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut dungeon, mut active) = super::meteor_test::setup(&mut assets, 0)?;
    let mut font = Font::new(assets.font()?)?;
    let mut maps = MapCatalog::load(&assets.pvf)?;
    for (index, count) in [(11, 3), (15, 6), (21, 5), (31, 5), (402, 2), (700, 7), (760, 6)] {
        let room = dungeon.entry.loading_room()?;
        let MapInfo::Create(data) = &mut room.start.info else { unreachable!() };
        maps.maps.get_mut(&room.map_index).unwrap().map.dungeon.monsters[0].index = i32::from(index);
        data.monsters[0].monster_index = index;
        dungeon.combat.battle = Battle::load(&assets.pvf, &maps, room, false, 0)?;
        // 摩根起身时用独立的附加动作，站立后才应绘制构造器装配的服装。
        if index == 402 {
            let m = &mut dungeon.combat.battle.monsters[0];
            m.state = dnf_game::dungeon::battle::State::Waiting;
            let clip = assets.game_animation(&m.layers()[m.body_layer()])?;
            m.animation = dnf_game::global::animation::CreateAnimation(clip, 0)?;
        }
        // 11 的第二个攻击只有五帧牛角，身体有六帧。模拟进入主体末帧。
        if index == 11 {
            let m = &mut dungeon.combat.battle.monsters[0];
            m.state = dnf_game::dungeon::battle::State::Attack(1);
            let clip = assets.game_animation(&m.layers()[m.body_layer()])?;
            assert_eq!(clip.frames.len(), 6);
            m.animation = dnf_game::global::animation::CreateAnimation(clip, 0)?;
            m.animation.seek_to_frame(5, 0)?;
        }
        // 驱逐者先播独立的起身 ANI，结束后才穿上构造器登记的六件装备。
        let now = if index == 700 {
            super::expeller_test::approach(&mut dungeon, &mut active);
            for t in [0, 2000, 4400] {
                super::expeller_test::step(&mut dungeon, &mut active, &assets, t)?;
            }
            4400
        } else { 0 };
        for right in [true, false] {
            let m = &mut dungeon.combat.battle.monsters[0];
            m.animation.advance(now)?;
            m.right = right;
            let [x, y, _] = m.position();
            dungeon.world.follow_world([x, y]);
            let id = m.identity();
            let body = m.body_layer();
            assert_eq!(m.layers().len(), count, "MOB {index} {:?}", m.layers());
            let mut scene = dungeon.scene(&mut assets, &mut font, &mut active)?;
            let mut with = Canvas::mobile()?;
            scene.render(&mut assets, &mut font, &mut with)?;
            for n in 0..count {
                if n != body {
                    let control = scene.find(&format!("mob-{}-{}-{n}", id[0], id[1]))?;
                    scene.set_alpha(control, 0)?;
                }
            }
            let mut without = Canvas::mobile()?;
            scene.render(&mut assets, &mut font, &mut without)?;
            assert!(with.pixels != without.pixels, "MOB {index} right={right}");
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "gbl_test.rs"]
mod gbl_test;

/// 在原 6206 的第三条 MAP 出生点绘制市政厅，单独隐藏出怪附层和召唤物，检查可见像素。
#[cfg(test)]
#[test]
fn city_hall_pixels() -> Result<()> {
    use crate::{canvas::Canvas, font::Font};
    use super::meteor_test::{ASTRAY_THIEF, setup_monsters};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut dungeon, mut active) = setup_monsters(&mut assets, 0, 1, ASTRAY_THIEF)?;
    let mut font = Font::new(assets.font()?)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let room = dungeon.entry.loading_room()?;
    room.map_index = 6206;
    room.start.position = [2, 1];
    room.gates.clear();
    let entry = &maps.maps[&room.map_index];
    room.collision = dnf_game::world::CNRDMap::load(&assets.pvf, &entry.path, &entry.map)?;
    let MapInfo::Create(data) = &mut room.start.info else { unreachable!() };
    data.map_index = room.map_index;
    let row = &mut data.monsters[0];
    row.list_index = 2;
    row.monster_index = entry.map.dungeon.placement(2).context("missing 6206 gate")?.index.try_into()?;
    row.monster_level = 51;
    dungeon.world = MapScene::load_dungeon(&mut assets, &maps, room)?;
    dungeon.combat.battle = Battle::load(&assets.pvf, &maps, room, false, 0)?;
    dungeon.combat.battle.install_control(active.actor_id, None, 0);
    dungeon.world.follow_world([875, 151]);
    // 8742C0 在首次普通 AI 时刻启动 +3060，保持攻击后 300ms、700ms 两次采样。
    for now in [0, 334, 2335, 2635, 3035] {
        active.player.runtime.resources.now_ms = now;
        let battle = &mut dungeon.combat.battle;
        if now == 3035 {
            battle.monsters[0].confirm_death()?;
        }
        let map = dungeon.world.collision_map();
        battle.update(&mut active.player, map, now, &[])?;
        battle.resolve_monster_summons(
            &assets.pvf, map, &mut active.player, &mut dungeon.combat.deaths.scene, now,
        )?;
        dungeon.combat.deaths.advance(now, active.player.particles.quality)?;
        if now < 2635 { continue; }
        if now == 3035 {
            assert_eq!(battle.monsters.len(), 16);
            assert!(!dungeon.room_clear(&active));
        }
        for right in [true, false] {
            let mut names = vec![];
            for m in &mut dungeon.combat.battle.monsters {
                m.right = right;
                let [owner, uid] = m.identity();
                if now == 2635 {
                    names.push(format!("mob-sub-{owner}-{uid}-0"));
                } else if !m.is_map_monster() {
                    names.extend((0..m.layers().len()).map(|i| format!("mob-{owner}-{uid}-{i}")));
                }
            }
            let mut scene = dungeon.scene(&mut assets, &mut font, &mut active)?;
            let mut with = Canvas::desktop()?;
            scene.render(&mut assets, &mut font, &mut with)?;
            for name in names {
                let id = scene.find(&name)?;
                scene.set_alpha(id, 0)?;
            }
            let mut without = Canvas::desktop()?;
            scene.render(&mut assets, &mut font, &mut without)?;
            assert!(with.pixels != without.pixels, "now={now} right={right}");
            if now == 3035 {
                use dnf_game::particle_scene::Visual;
                let parts = &dungeon.combat.deaths.scene.particles;
                let index = parts.iter().position(|p| {
                    matches!(&p.visual, Visual::Animation(path, _) if path.ends_with("cityhallgate_destroyed.ani"))
                }).context("missing city hall remains")?;
                let id = scene.find(&format!("monster-death-{index}"))?;
                scene.set_alpha(id, 0)?;
                let mut bare = Canvas::desktop()?;
                scene.render(&mut assets, &mut font, &mut bare)?;
                assert!(without.pixels != bare.pixels, "remains right={right}");
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod last_actions;

#[cfg(test)]
mod noirpera_gates;
