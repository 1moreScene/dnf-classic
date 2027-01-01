//! 角色穿戴的称号由昵称和气球两条路径消费。角色动作、残影和窗口预览不持有称号。
use crate::{
    assets::{Assets, normalize},
    scene::{ControlId, Scene},
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::Character;
use dnf_pvf::{
    equipment::Equipment,
    title_balloon::TitleBalloonInfo,
    ui::{Control, Parameters},
};
use std::collections::{BTreeMap, BTreeSet};

const EXTRA: &str = "title-extra-resources.json";
const PARTY: &str = "equipment/character/common/title/titleanimation/powerupparty.ani";
const GRADES: [&str; 3] = [
    "equipment/character/common/title/titleanimation/gradeb.ani",
    "equipment/character/common/title/titleanimation/gradec.ani",
    "equipment/character/common/title/titleanimation/graded.ani",
];

/// 4B6268 为一行同时创建两份动作，首次 ADABE0 各自启动计时，即便文件名相同。
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum ClockKey {
    Balloon(usize, bool),
    Party,
    Equipped(String, u32),
}

/// 同一场景中共享气球与队伍动画的起点。个人动作只保留仍然穿戴的那一件。
#[derive(Default)]
pub(crate) struct Clocks {
    bindings: BTreeMap<usize, (ClockKey, bool)>,
    starts: BTreeMap<ClockKey, u64>,
    worn: BTreeSet<ClockKey>,
}

impl Clocks {
    /// 重排保留首次绘制的时刻。队伍覆盖结束后可恢复同一件已穿戴的称号。
    pub(crate) fn inherit(&mut self, previous: &Self) {
        self.starts.clone_from(&previous.starts);
        self.starts
            .retain(|key, _| !matches!(key, ClockKey::Equipped(..)) || self.worn.contains(key));
    }

    /// 共享文件名不足以区分两个动作。只有已定位到同一时钟时才可直接复用动画实例。
    pub(crate) fn reuse(&mut self, index: usize, previous: &Self, old: usize) {
        if let Some((key, ready)) = self.bindings.get_mut(&index) {
            *ready = previous
                .bindings
                .get(&old)
                .is_some_and(|(other, aligned)| *aligned && key == other);
        }
    }

    /// AD9BC0 清除启动位，AD5C10 → BC3BF0 首次可见时启动，随后再出现按既有时间定位。
    pub(crate) fn align(
        &mut self,
        index: usize,
        visible: bool,
        now: u64,
        clock: &mut dnf_game::animation::CNRDAnimation,
    ) -> Result<bool> {
        let Some((key, ready)) = self.bindings.get_mut(&index) else {
            return Ok(true);
        };
        if !*ready {
            if !visible {
                return Ok(false);
            }
            let start = *self.starts.entry(key.clone()).or_insert(now);
            clock.seek_elapsed(now.saturating_sub(start) as i32, now as i32)?;
            *ready = true;
        }
        Ok(true)
    }
}

/// 公开身份与队伍通知互不覆盖，APC 不以自己的对象编号查玩家资料。
#[derive(Default)]
pub(crate) struct Overrides {
    guilds: BTreeMap<u16, dnf_protocol::guild::PublicGuild>,
    guild_ranks: BTreeMap<u32, u8>,
    /// 440150 读取已连接频道类型，转区时跟随频道保留。
    pub(crate) on_air: bool,
    grades: BTreeMap<u16, usize>,
    bonus: BTreeSet<u16>,
    town_pet: BTreeMap<u16, (u32, bool, String)>,
}

impl Overrides {
    /// 返回选角或离开频道时，角色编号与该频道上次结算的公会名次均失效。
    pub(crate) fn clear(&mut self) {
        self.clear_area();
        self.guild_ranks.clear();
        self.on_air = false;
    }

    /// 同频道过门只重建本地角色和队友，继续使用上次结算的公会榜。
    pub(crate) fn clear_area(&mut self) {
        self.guilds.clear();
        self.grades.clear();
        self.bonus.clear();
        self.town_pet.clear();
    }

    /// 按公会号整榜替换。新一轮没有击杀的公会不能沿用以前的勋章。
    pub(crate) fn replace_guild_ranks(&mut self, ranks: BTreeMap<u32, u8>) -> bool {
        if self.guild_ranks == ranks {
            return false;
        }
        self.guild_ranks = ranks;
        true
    }

    /// 576609..576664 按公会记录 +0D 选取 Guild_Rank.img，独立于公会等级和角色品级。
    pub(crate) fn guild_rank_frame(&self, guild_id: u32) -> Option<i32> {
        match self.guild_ranks.get(&guild_id).copied()? {
            1 => Some(0),
            2..=5 => Some(1),
            6..=10 => Some(2),
            11..=20 => Some(3),
            21..=50 => Some(4),
            51..=100 => Some(5),
            _ => None,
        }
    }

    /// 424B24、424BF5 分别传递城镇宠物装备号和无法倾向。未携带宠物时删除旧号。
    pub(crate) fn set_profile(
        &mut self,
        actor: u16,
        profile: dnf_protocol::player::PublicProfile,
    ) -> bool {
        let item = profile.creature_item;
        let changed = if item == 0 {
            self.town_pet.remove(&actor).is_some()
        } else {
            let pet = (item, profile.creature_alive, profile.creature_name);
            let changed = self.town_pet.get(&actor) != Some(&pet);
            if changed {
                self.town_pet.insert(actor, pet);
            }
            changed
        };
        let guild_changed = if profile.guild.id == 0 {
            self.guilds.remove(&actor).is_some()
        } else if self.guilds.get(&actor) != Some(&profile.guild) {
            self.guilds.insert(actor, profile.guild);
            true
        } else {
            false
        };
        self.set_points(actor, profile.blacklist_points) || changed || guild_changed
    }

    /// 公会名与角色菜单共用同一份公开资料，不能从本地公会成员名单反推其他玩家。
    pub(crate) fn guild(&self, actor: u16) -> Option<&dnf_protocol::guild::PublicGuild> {
        self.guilds.get(&actor)
    }

    /// USERINFO0 中的出战物品与存活标记随 ActorId 同时更替。
    pub(crate) fn visible_pet(&self, actor: u16) -> u32 {
        match self.town_pet.get(&actor) {
            Some((item, true, _)) => *item,
            _ => 0,
        }
    }

    /// 与可见模板同时取昵称，穿戴明细先到时不借用上一只宠物的名称。
    pub(crate) fn visible_pet_name(&self, actor: u16, item: u32) -> Option<&str> {
        let (current, alive, name) = self.town_pet.get(&actor)?;
        (*alive && *current == item && !name.is_empty()).then_some(name.as_str())
    }

    /// 公开资料先于换装明细到达时，不把前一个实例的存活标记套用到另一个物品。
    pub(crate) fn creature_alive(&self, details: &dnf_protocol::player::CharacterDetails) -> bool {
        let item = self.visible_pet(details.actor_id);
        item != 0 && details.equipment.iter().any(|worn| worn.slot == 19 && worn.id == item)
    }

    /// 4B4C28 以有符号数比较 BLACKLIST，只在可见档位变化时重绘。
    pub(crate) fn set_points(&mut self, actor: u16, value: u32) -> bool {
        let grade = match value as i32 {
            ..100 => return self.grades.remove(&actor).is_some(),
            100..200 => 0,
            200..300 => 1,
            _ => 2,
        };
        self.grades.insert(actor, grade) != Some(grade)
    }

    /// 570970 的队伍标记按席位更新，不影响同队的其他公开资料。
    pub(crate) fn set_bonus(&mut self, actor: u16, bonus: bool) -> bool {
        if bonus {
            self.bonus.insert(actor)
        } else {
            self.bonus.remove(&actor)
        }
    }

    /// 570970 供队伍条直接检查队伍状态，独立于头顶称号被其它档位覆盖的情况。
    pub(crate) fn party_bonus(&self, actor: u16) -> bool {
        self.bonus.contains(&actor)
    }

    /// A2323F 与 425DD9 先查同一角色的黑名单档位，队伍称号不属于交易警告。
    pub(crate) fn blacklist_grade(&self, actor: u16) -> Option<usize> {
        self.grades.get(&actor).copied()
    }

    /// 4B4D40 的三档覆盖晚于 4B2600 / 4C6E60 取队伍称号。
    pub(crate) fn selected(&self, actor: u16) -> Option<&'static str> {
        self.blacklist_grade(actor)
            .map(|grade| GRADES[grade])
            .or_else(|| self.bonus.contains(&actor).then_some(PARTY))
    }
}

/// 只缓存已核对的模板和首图尺寸，播放由各场景的游戏动画时钟推进。
#[derive(Default)]
pub(crate) struct Catalog {
    loaded: bool,
    worn: BTreeMap<u32, Worn>,
    special: BTreeMap<&'static str, Clip>,
    balloons: BTreeMap<u32, (usize, [String; 2], [i32; 2])>,
    town_pets: BTreeMap<u32, bool>,
}

/// 4B8C34 在动画读取失败时仍保存实例，539BFC 的留高取决于实例存在性。
enum Worn {
    Absent,
    Unreadable,
    Loaded(Clip),
}

type Clip = (String, [i32; 2]);

/// 44E11C、4B6251、4B625D 查两列装备号，同一行的两个编号共享动画。
fn prepare(assets: &mut Assets) -> Result<()> {
    if assets.titles.loaded {
        return Ok(());
    }
    assets.mount("equipment-title-resources.json")?;
    assets.mount(EXTRA)?;
    let mut balloons = BTreeMap::new();
    for (row, info) in TitleBalloonInfo::load(&assets.pvf)?
        .entries
        .into_iter()
        .enumerate()
    {
        let paths = info.animations.map(|name| {
            normalize(&format!(
                "equipment/character/common/title/etcanimation/{name}"
            ))
        });
        for id in info.equipment {
            if id == -1 {
                continue;
            }
            ensure!(
                balloons
                    .insert(id.try_into()?, (row, paths.clone(), info.offset))
                    .is_none(),
                "duplicate title balloon {id}"
            );
        }
    }
    assets.titles.balloons = balloons;
    assets.titles.loaded = true;
    Ok(())
}

/// 4B52FA..4B5336 始终取第零帧图像的宽高，后续帧保留自己的偏移。
fn first_frame(assets: &mut Assets, path: String) -> Result<Clip> {
    let clip = assets.animation(&path)?;
    let (image, index) = clip
        .frames
        .first()
        .and_then(|f| f.image.as_ref())
        .context("missing title first frame")?;
    let sprite = assets.sprite(image, *index)?;
    assets.check_title_frames(&path)?;
    // B9A4C0..B9A4DA 的 +24/+26 是原始画布大小，+1C/+1E 才是裁剪后的像素大小。
    Ok((path, sprite.canvas))
}

/// 城镇虚拟角色仅在 EQU 首项非空时创建称号动作。
fn declared(item: &Equipment) -> Option<&str> {
    item.parameters
        .as_ref()?
        .custom_animation
        .first()
        .map(String::as_str)
        .filter(|name| !name.is_empty())
}

/// 466400、45E540 按 EQU 目录加载自定义动作首项。没有有效图像表时保留装备。
pub(super) fn title_clip(assets: &mut Assets, item: &Equipment) -> Result<Option<Clip>> {
    let Some(name) = declared(item) else {
        return Ok(None);
    };
    prepare(assets)?;
    let path = dnf_pvf::passive_object::relative(&item.path, name)?;
    // 原档包含图像表声明为零且正文不符合本版本布局的 ANI，不推测其图集或帧号。
    if assets.animation(&path).is_err() && assets.pvf.read(&path)?.get(2..4) == Some(&[0, 0]) {
        return Ok(None);
    }
    first_frame(assets, path).map(Some)
}

/// 4B8B98 / 4C6E60 只取第十槽，不从角色动作、贴图名或背包推测。
pub(crate) fn equipped(character: &Character) -> Option<u32> {
    character
        .appearance
        .iter()
        .find(|row| row.slot == 10 && row.item != u32::MAX)
        .map(|row| row.item)
}

/// 4B4BE2 伪装分支仅阻止昵称绘制，不释放 466400 已建的装备动作。
pub(crate) fn retain_equipment(scene: &mut Scene, character: &Character, prefix: &str) {
    if let Some(item) = equipped(character) {
        scene
            .title_clocks
            .worn
            .insert(ClockKey::Equipped(prefix.to_owned(), item));
    }
}

/// 4B4B70 昵称类型 1 的称号和角色名共用可见性与头顶坐标。返回城镇气泡应预留的高度。
pub(super) fn draw(
    scene: &mut Scene,
    assets: &mut Assets,
    actor: Option<u16>,
    character: &Character,
    prefix: &str,
    [x, head]: [i32; 2],
) -> Result<i32> {
    retain_equipment(scene, character, prefix);
    let special = actor.and_then(|id| assets.title_overrides.selected(id));
    let (clip, key) = if let Some(path) = special {
        if !assets.titles.special.contains_key(path) {
            prepare(assets)?;
            let clip = first_frame(assets, path.to_owned())?;
            assets.titles.special.insert(path, clip);
        }
        (&assets.titles.special[path], 0)
    } else if let Some(item) = equipped(character) {
        if !assets.titles.worn.contains_key(&item) {
            let items = assets.equipment()?;
            let equ = items.get(item)?;
            ensure!(equ.slot == 10, "invalid title slot {item}");
            let state = match title_clip(assets, equ)? {
                Some(clip) => Worn::Loaded(clip),
                None if declared(equ).is_some() => Worn::Unreadable,
                None => Worn::Absent,
            };
            assets.titles.worn.insert(item, state);
        }
        match &assets.titles.worn[&item] {
            Worn::Absent => return Ok(14),
            Worn::Unreadable => return Ok(30),
            Worn::Loaded(clip) => (clip, item),
        }
    } else {
        return Ok(14);
    };
    let (path, [width, height]) = clip;
    let id = scene.add_control(
        Control::new(
            format!("{prefix}-title-{key}"),
            [x - width / 2, head - 12 - height - 17],
            Parameters::Animation { path: path.clone() },
        )?,
        assets,
    )?;
    // 同名同装备在走动和切换段位时继续播放，换另一件共用同一 ANI 的称号也要重启。
    scene.use_game_animation(id, assets, false)?;
    let grade = special.is_some_and(|s| s != PARTY);
    if grade {
        scene.seek_animation(id, 0)?;
        scene.play_animation(id, false, false)?;
    } else {
        let source = if special == Some(PARTY) {
            ClockKey::Party
        } else {
            ClockKey::Equipped(prefix.to_owned(), key)
        };
        scene
            .title_clocks
            .bindings
            .insert(id.index(), (source, false));
    }
    scene.set_visible(id, !assets.show_rank)?;
    // 539BFC 查询 +1B0，此时尚未代入 GradeB/C/D。
    Ok(
        if grade && !actor.is_some_and(|id| assets.title_overrides.bonus.contains(&id)) {
            14
        } else {
            30
        },
    )
}

/// 58DB40、4B15D0 只给有效宠物种类建立 +734。城镇的挂点只用其存在性。
pub(crate) fn has_town_pet(assets: &mut Assets, actor: u16) -> Result<bool> {
    let Some(&(item, _, _)) = assets.title_overrides.town_pet.get(&actor) else {
        return Ok(false);
    };
    if let Some(&cached) = assets.titles.town_pets.get(&item) {
        return Ok(cached);
    }
    let items = assets.equipment()?;
    let has_pet = items.get(item).is_ok_and(|equ| equ.slot == 19)
        && items
            .item_info(&assets.pvf, item)?
            .number("[creature species]")
            .is_some_and(|id| id > 0);
    assets.titles.town_pets.insert(item, has_pet);
    Ok(has_pet)
}

/// 4B6A42、4E6AF1 仅在主体之前提交一次。面向控制挂点，水平速度单独控制动作和镜像。
pub(crate) fn draw_balloon(
    scene: &mut Scene,
    assets: &mut Assets,
    character: &Character,
    prefix: &str,
    [x, y]: [i32; 2],
    height: i32,
    left: bool,
    speed: f32,
    town_actor: Option<u16>,
) -> Result<Option<ControlId>> {
    let Some(item) = equipped(character) else {
        return Ok(None);
    };
    prepare(assets)?;
    let Some((row, paths, offsets)) = assets.titles.balloons.get(&item) else {
        return Ok(None);
    };
    let [dx, dy] = *offsets;
    let moving = speed.abs() > 5.;
    let mirrored = if moving { speed < 0. } else { left };
    let mut rise = height + dy;
    let row = *row;
    let path = paths[usize::from(moving)].clone();
    // 4B6A42 查城镇对象 +734，4E6ACB 则通过战斗角色的 +44C 查 19 号槽。
    let has_pet = match town_actor {
        Some(actor) => has_town_pet(assets, actor)?,
        None => character
            .appearance
            .iter()
            .any(|entry| entry.slot == 19 && entry.item != u32::MAX),
    };
    if has_pet {
        rise = rise.max(120);
    }
    let id = scene.add_control(
        Control::new(
            format!("{prefix}-title-balloon-{row}"),
            [if left { x - dx } else { x + dx }, y - rise],
            Parameters::Animation { path },
        )?,
        assets,
    )?;
    scene.use_game_animation(id, assets, mirrored)?;
    scene
        .title_clocks
        .bindings
        .insert(id.index(), (ClockKey::Balloon(row, moving), false));
    Ok(Some(id))
}

#[cfg(test)]
#[path = "title_test.rs"]
mod tests;
