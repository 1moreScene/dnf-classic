// 独立的输入、场景与帧记录，所有技能走相同的客户端和角色 API。
use anyhow::{Context, Result, ensure};

use dnf_game::{
    character::{StateRequest, movement::MovementDirection as Direction, state::CharacterState},
    input::keyboard_index,
    jobs::{gunner::GunnerState, player::PlayerCharacter, swordman::state::SwordmanAttackState},
    random::INITIAL_GLOBAL_RANDOM_SEED,
};
use dnf_protocol::peer::*;
use dnf_pvf::Archive;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{fs, path::PathBuf};

const OWNER: [u16; 2] = [0x111, 11];
const SPIRIT: u8 = 68;

const CUBE: u32 = 3037;
const FIST: u32 = 22228;
const BOMB: u32 = 22244;

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
enum Skill {
    HardAttack,
    SingleKick,
    FastKnee,
    UpperSlash,
    Gaebolg,
    C4,
    Job(i32),
}
impl Skill {
    /// 同版本职业技能表序号。鬼剑士上挑参数与技能号相同。
    fn id(self) -> i32 {
        match self {
            Self::HardAttack => 5,
            Self::SingleKick => 46,
            Self::FastKnee => 7,
            Self::UpperSlash => SwordmanAttackState::UpperSlash.native_code(),
            Self::Gaebolg => 67,
            Self::C4 => 77,
            Self::Job(id) => id,
        }
    }
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
enum Stage {
    Screen,
    Room,
    Character,
    Action,
}
#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
enum Event {
    Stop,
    ChangeRoom,
    LowHp,
    LoseTarget,
    Reenter,
    MissingTarget,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    skill: Skill,
    job: u8,
    growth: u8,
    rank: u8,
    stage: Stage,
    end: i32,
    step: usize,
    keys: Vec<(String, i32, i32)>,
    #[serde(default)]
    events: Vec<(i32, Event)>,
    #[serde(default)]
    left: bool,

    #[serde(default)]
    weapon: usize,
    #[serde(default)]
    weapon_layers: Option<u32>,
    #[serde(default)]
    cancel: bool,
    #[serde(default)]
    basic: bool,
    #[serde(default)]
    learned: Vec<[u8; 2]>,
}

/// 默认 Cargo 回归只执行断言，跨版本回放显式指定结果目录。
fn output() -> Option<PathBuf> {
    std::env::var_os("SKILL_TRACE_DIR").map(PathBuf::from)
}

impl Case {
    /// 4BDEA0 由武器动作层提供鬼斩判定。无绘制器时也按第九槽实际 EQU 安装，不能从刀光复制判定框。
    fn install_weapon_layers(&self, a: &Archive, p: &mut PlayerCharacter, id: u32) -> Result<()> {
        use dnf_game::character::equipment::EquipmentRules;
        use dnf_protocol::player::EquippedItem;
        use dnf_pvf::equipment::Catalog;
        static CATALOG: std::sync::OnceLock<Catalog> = std::sync::OnceLock::new();
        let catalog = CATALOG.get_or_init(|| Catalog::load_runtime(a).expect("回放装备目录"));
        let item = EquippedItem {
            slot: 9,
            id,
            durability: 1,
            look: id,
            additional: 0,
            attribute: 0,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        };
        let worn = if id == dnf_protocol::default_weapon(self.job)? {
            &[][..]
        } else {
            std::slice::from_ref(&item)
        };
        let gear = EquipmentRules::load(a)?.collect(a, catalog, self.job, worn)?;
        ensure!(gear.weapon_id == id && gear.weapon_index()? == self.weapon);
        gear.install_motion_layers(a, catalog, &mut p.runtime.resources)
    }

    /// 统一使用同版 CHR 和 SKL。显式的武器号只安装动作层，不额外加入装备属性与词条。
    fn player(&self, a: &Archive, pos: [i32; 3], remote: bool) -> Result<PlayerCharacter> {
        let mut p = PlayerCharacter::load_job(
            a,
            self.job,
            pos.map(|v| v as f32),
            self.weapon,
            0,
            60,
            self.growth,
        )?;
        let id = self.skill.id();
        let mut skills = vec![[id as u8, self.rank]];
        skills.extend_from_slice(&self.learned);
        if self.skill == Skill::Gaebolg {
            skills.extend([[63, 5], [68, 1]]);
        }
        const CANCEL_UPPER_SLASH: u8 = 48;
        if self.cancel {
            skills.push([CANCEL_UPPER_SLASH, 1]);
        }
        p.install_skills(a, &skills)?;
        if let Some(id) = self.weapon_layers {
            self.install_weapon_layers(a, &mut p, id)?;
        }
        let entries = &mut p.runtime.skill_input.entries;
        if let Some(index) = entries.iter().position(|entry| *entry == Some(id)) {
            entries.swap(0, index);
        } else {
            entries[0] = Some(id);
        }
        p.runtime.network_identity = Some(OWNER);
        p.runtime.controlling = !remote;
        p.runtime.physics.locally_controlled = !remote;
        p.runtime.resources.facing = if self.left {
            Direction::Left
        } else {
            Direction::Right
        };
        p.skill_environment.network_identity = Some(OWNER);
        p.skill_environment.controlling = !remote;
        p.objects.install_scene(OWNER, remote, [].into());
        if !remote {
            p.skill_environment
                .inventory
                .observe(&dnf_protocol::inventory::Item {
                    slot: 169,
                    id: CUBE,
                    additional: 30,
                    ..Default::default()
                });
        }
        reset_clock(&mut p);
        p.update(0, &Default::default(), None)?;
        Ok(p)
    }

    /// 取时间段并集，允许同一按键先释放再按和多键指令。
    fn input(&self, t: i32) -> std::collections::BTreeMap<&str, bool> {
        let mut keys = std::collections::BTreeMap::new();
        for (key, start, end) in &self.keys {
            *keys.entry(key.as_str()).or_insert(false) |= (*start..*end).contains(&t);
        }
        keys
    }

    /// 外部事件一律走已有状态接收、离图及生命接口。
    fn interrupt(&self, p: &mut PlayerCharacter, t: i32) -> Result<()> {
        for (_, event) in self.events.iter().filter(|e| e.0 == t) {
            match event {
                Event::Stop => p.receive_state(&request(CharacterState::Standing, vec![]))?,
                Event::ChangeRoom => {
                    let [x, y, _] = p.runtime.position();
                    p.leave_room_objects(t)?;
                    p.place_in_scene(0, t, [x, y])?;
                }
                Event::LowHp => {
                    p.runtime.assign_hp(1, true);
                }
                Event::Reenter => {
                    p.receive_state(&request(CharacterState::NormalAttack, vec![0]))?
                }
                Event::LoseTarget | Event::MissingTarget => {}
            }
        }
        Ok(())
    }
}

/// 使用同一时钟输入和启动种子，避免把宿主时钟差异记为命中差异。
fn reset_clock(p: &mut PlayerCharacter) {
    p.runtime.damage.clock = || 0;
    p.runtime.damage.random.borrow_mut().seed = INITIAL_GLOBAL_RANDOM_SEED;
}

/// 接收已经提交的动作通知，保留原状态与参数。
fn request(state: CharacterState, arguments: Vec<i32>) -> StateRequest {
    StateRequest {
        state,
        arguments,
        priority: 1,
        sent: true,
    }
}

/// 每帧读取实际角色、有效框、物件身份与受击记录。消费材料请求与离屏输入互相隔离。
fn snapshot(c: &Case, p: &mut PlayerCharacter, t: i32) -> Value {
    let id = c.skill.id();
    let preview = p.shortcut_status(id, 0);
    let r = &p.runtime;
    let skill = &r.skills.skills[&id];
    let res = &r.resources;
    let mut result = json!({
        "ms":t,"state":format!("{:?}",r.action.state),"sub":p.attack_state_code(),
        "attack":r.action.attack_index,"motion":res.motions.current_path(),"frame":res.motions.motion_snapshot().map(|s|s.frame),
        "position":r.position(),"facing":format!("{:?}",res.facing),"clock":[res.state_started_ms,r.elapsed_ms(),res.animation_percent],
        "cancel":r.availability_state().cancel_requested,"pause":r.hit_pause.map(|h|h.until_ms),"boxes":res.motions.current_attack_boxes(),"armor":r.hit_damage_type(),
        "cool":skill.cool_time_end_ms,"mp":p.usage.mp.value,"hp":r.hp.value,"seed":r.damage.random.borrow().seed,
        "preview":[preview.reason,preview.mp,preview.hold.map(|h|(h.active,h.progress))],
        "stock":p.counted_gauges().map(|s|(s.stock,s.elapsed,s.duration)).collect::<Vec<_>>(),
        "effects":p.effects.animations.iter().map(|a|(&a.path,a.layer,a.attached,a.animation.frame,a.scale)).collect::<Vec<_>>(),
        "world":p.objects.effects.iter().map(|a|(&a.path,a.position,a.animation.frame,a.right)).collect::<Vec<_>>(),
        "zoom":format!("{:?}",p.effects.zoom_frame(t)),
        "objects":p.objects.instances.iter().map(|o|json!({"index":o.definition.index,"id":o.id,"network":o.network_identity(),
            "pos":o.position(),"hits":o.history.objects,"boxes":o.attack_boxes(),"attack":o.attack_enabled,
            "dead":o.dead,"frame":o.animation.as_ref().and_then(|a|a.frame)})).collect::<Vec<_>>(),
        "sounds":format!("{:?}",res.outputs),
    });
    if matches!(
        c.skill,
        Skill::HardAttack | Skill::SingleKick | Skill::FastKnee | Skill::Job(_)
    ) {
        result["melee"] = json!({
            "attack": res.motions.attack,
            "velocity": r.physics.axes.map(|a| a.velocity),
            "layers": p.effects.animations.iter().filter(|a|a.attached)
                .map(|a| (&a.path,a.offset,a.animation.speed_percent)).collect::<Vec<_>>(),
        });
    }
    result["cost"] = json!(
        p.skill_environment
            .inventory
            .take_request()
            .unwrap_or_default()
            .into_iter()
            .map(|m| (m.slot, m.id, m.amount))
            .collect::<Vec<_>>()
    );
    result
}

/// 每个独立输入都应真正发动。只允许向显式指定的结果目录写出回放。
fn run(skill: Skill, source: &str, check: fn(&Case, &[Value]) -> Result<()>) -> Result<()> {
    let cases: Vec<Case> = serde_json::from_str(source)?;
    let mut executed = 0;
    let mut context = ContextData::new()?;
    for c in cases {
        ensure!(c.skill == skill);
        let Some(trace) = context.capture(&c).with_context(|| c.name.clone())? else {
            continue;
        };
        if let Some(dir) = output() {
            fs::create_dir_all(&dir)?;
            fs::write(
                dir.join(format!("{}.json", c.name)),
                serde_json::to_vec(&trace)?,
            )?;
        }
        ensure!(
            trace.iter().any(|r| r["mp"] != trace[0]["mp"]),
            "技能未消耗 MP {}",
            c.name
        );
        validate(&c, &trace).with_context(|| c.name.clone())?;
        check(&c, &trace).with_context(|| c.name.clone())?;
        executed += 1;
    }
    ensure!(executed > 0);
    Ok(())
}
