//! 被动对象原始声明。保留同名标签的顺序、空路径、表内编号及异常正文。
use crate::script::{TokenKind, integer_value, text_and_tokens};
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct Declaration {
    pub tag: String,
    pub line: usize,
    pub values: Vec<String>,
}
/// 保留原始参数顺序，不能跨过结束标签继续读取下一节。
pub(crate) fn section(pvf: &crate::Archive, path: &str, name: &str) -> Result<Vec<String>> {
    let mut rows = declarations(&pvf.read(path)?)?.into_iter();
    let row = rows
        .find(|r| r.tag == format!("[{name}]"))
        .with_context(|| format!("{path}: missing {name}"))?;
    ensure!(
        rows.next().is_some_and(|r| r.tag == format!("[/{name}]")),
        "unterminated {name}"
    );
    Ok(row.values)
}

impl Declaration {
    /// 原整数读取器保留十六进制位模式与小数截断。
    pub fn integer(&self, index: usize) -> Result<i32> {
        integer_value(self.values.get(index).with_context(|| {
            format!("{} line {} parameter {index} missing", self.tag, self.line)
        })?)
    }
    /// 读取原单值或者向量的所有分量，缺项不能用零代替。
    pub fn numbers<const N: usize>(&self) -> Result<[i32; N]> {
        let mut result = [0; N];
        for (i, x) in result.iter_mut().enumerate() {
            *x = self.integer(i)?;
        }
        Ok(result)
    }
    /// 899610 读速度和角度时保留小数，装入运动控制器时再按用途截断。
    fn float(&self, index: usize) -> Result<f32> {
        crate::script::float_value(self.values.get(index).with_context(|| {
            format!("{} line {} parameter {index} missing", self.tag, self.line)
        })?)
    }
    /// 相对路径中的斜线只在解析引用时规范化。
    pub fn first(&self) -> Result<&str> {
        Ok(self.values.first().context("missing declaration value")?)
    }
}
/// 词法层已区分反引号与标签，因此反引号内的 [on attack] 等仍是参数。
pub fn declarations(raw: &[u8]) -> Result<Vec<Declaration>> {
    declarations_with(raw, |_, _| {})
}

/// 在通用分组之前让专用脚本按原始类型辨认结构标记与字符串参数。
pub(crate) fn declarations_with(
    raw: &[u8],
    mut classify: impl FnMut(Option<&mut Declaration>, &mut crate::script::Token),
) -> Result<Vec<Declaration>> {
    let mut out: Vec<Declaration> = Vec::new();
    for mut token in text_and_tokens(raw)?.2.tokens {
        classify(out.last_mut(), &mut token);
        if token.kind == TokenKind::Tag {
            out.push(Declaration {
                tag: token.value,
                line: token.line,
                values: Vec::new(),
            });
        } else {
            let value = if token.kind == TokenKind::Quoted {
                token.value[1..token.value.len() - 1].to_owned()
            } else {
                token.value
            };
            if out.is_empty() {
                out.push(Declaration {
                    tag: String::new(),
                    line: token.line,
                    values: Vec::new(),
                });
            }
            out.last_mut().unwrap().values.push(value);
        }
    }
    Ok(out)
}
/// 解析 ANI、ATK、ACT、PTL 的相对引用，拒绝越过 PVF 根目录。
pub fn relative(owner: &str, name: &str) -> Result<String> {
    ensure!(!name.is_empty(), "empty resource path");
    let joined = format!(
        "{}/{}",
        owner
            .rsplit_once('/')
            .context("resource owner without directory")?
            .0,
        name.replace('\\', "/")
    );
    let mut parts = Vec::new();
    for part in joined.split('/') {
        match part {
            "." | "" => {}
            ".." => {
                parts.pop().context("path leaves PVF")?;
            }
            _ => parts.push(part),
        }
    }
    Ok(parts.join("/").to_ascii_lowercase())
}
#[derive(Clone, Default, Debug, Serialize)]
pub struct Homing {
    pub sync_target_move: bool,
    pub enabled: bool,
    pub follow: String,
    pub index: Option<i32>,
    pub velocity: [f32; 2],
    pub check_gap: Option<i32>,
    pub time: Option<i32>,
    pub keep_distance: Option<i32>,
    pub sync_rotation: bool,
    pub z_axis: i32,
    pub max_rotation: Option<f32>,
    pub initial_rotation: Option<f32>,
    pub diff_rotation: Option<f32>,
}
#[derive(Clone, Default, Debug, Serialize)]
pub struct Destroy {
    pub condition: String,
    pub time_limit: Option<i32>,
    pub action: String,
    pub on_attack: String,
    pub indexes: Vec<i32>,
    pub on_attack_indexes: Vec<i32>,
    pub particle: Option<String>,
}
#[derive(Clone, Debug, Serialize)]
pub struct Sound {
    pub event: String,
    pub name: String,
    pub index: i32,
    pub frame: Option<i32>,
    pub trailing: Vec<String>,
}
#[derive(Clone, Default, Debug, Serialize)]
pub struct PassiveObjectDocument {
    pub name: Option<String>,
    pub width: Option<[i32; 2]>,
    pub floating_height: Option<i32>,
    pub layer: Option<String>,
    pub layer_level: Option<i32>,
    pub pass_type: Option<String>,
    pub piercing_power: Option<i32>,
    pub piercing_tolerance: Option<i32>,
    pub categories: Vec<String>,
    pub basic_motion: Option<String>,
    pub motions: Vec<String>,
    pub basic_action: Option<String>,
    pub last_action: Option<String>,
    pub actions: Vec<String>,
    pub attack: Option<String>,
    pub attacks: Vec<String>,
    pub int_data: Vec<i32>,
    pub string_data: Vec<String>,
    pub team: Option<i32>,
    pub hp_max: Option<i32>,
    pub hp_destroy: bool,
    pub hp_gage: bool,
    pub hp_by_difficulty: bool,
    pub trap: bool,
    pub blocking: bool,
    pub allow_friend_hit: bool,
    pub vanish_on_collision: Option<bool>,
    pub under_gravity: bool,
    pub physics: Option<i32>,
    pub quest: Option<String>,
    pub tournament: bool,
    pub school: bool,
    /// 90DD53 未声明为 FF，90183C 仅在出现标签时写入 0 或 1。
    pub transparent: Option<bool>,
    pub observer_alpha: Option<i16>,
    pub can_beat_index: Option<i32>,
    pub die_with_parent: bool,
    pub following_immortal: bool,
    pub homing: Option<Homing>,
    pub destroy: Destroy,
    pub destroy_particle: Option<String>,
    pub sounds: Vec<Sound>,
    pub effects: Vec<(String, i32)>,
    pub particles: Vec<Particle>,
    pub declarations: Vec<Declaration>,
    pub diagnostics: Vec<String>,
}
#[derive(Clone, Default, Debug, Serialize)]
pub struct Particle {
    /// 90140F 写到当前粒子记录，4ABEF5..4ABF19 对三个轴直接相加。
    pub follow_parent: Option<[i32; 3]>,
    pub path: String,
    pub delay: i32,
    pub sound: Option<String>,
}
/// 带数量的子表先核对声明长度，避免错误计数导致越界或无限分配。
fn counted(d: &Declaration, at: &mut usize) -> Result<usize> {
    let n = usize::try_from(d.integer(*at)?)?;
    *at += 1;
    ensure!(n <= d.values.len() - *at, "invalid list length");
    Ok(n)
}
impl Destroy {
    /// 原 900D25 的条件、销毁和命中行为是同一段内独立的子指令。
    fn parse(&mut self, d: &Declaration) -> Result<()> {
        let mut at = 0;
        while at < d.values.len() {
            let key = &d.values[at];
            at += 1;
            let v = d.values.get(at).context("destroy parameter missing")?;
            match key.as_str() {
                "[destroy condition]" => {
                    self.condition = v.clone();
                    self.time_limit = None;
                    at += 1;
                    if v == "[time limite]" {
                        self.time_limit = Some(d.integer(at)?);
                        at += 1;
                    }
                }
                "[destroy action]" => {
                    self.action = v.clone();
                    at += 1;
                }
                "[on attack]" => {
                    self.on_attack = v.clone();
                    at += 1;
                }
                "[add object index]" | "[add object index on attack]" => {
                    let list = if key == "[add object index]" {
                        &mut self.indexes
                    } else {
                        &mut self.on_attack_indexes
                    };
                    for _ in 0..counted(d, &mut at)? {
                        list.push(d.integer(at)?);
                        at += 1;
                    }
                }
                "[add object particle file]" => {
                    self.particle = Some(v.clone());
                    at += 1;
                }
                _ => bail!("unknown destroy parameter {key}"),
            }
        }
        Ok(())
    }
}
impl Homing {
    /// 90151C 的追踪字段只在本区段内生效，不修改外层 OBJ。
    fn apply(&mut self, d: &Declaration, key: &str) -> Result<()> {
        let one = || d.integer(0);
        let string = || d.first().map(str::to_owned);
        match key {
            "[homing use]" => self.enabled = one()? != 0,
            "[homing follow]" => {
                self.follow = string()?;
                self.index = match self.follow.as_str() {
                    "[CHARACTER]" | "[MONSTER]" => Some(d.integer(1)?),
                    "[ME]" | "[ENEMY]" => None,
                    _ => bail!("unknown homing target {}", self.follow),
                };
            }
            "[homing velocity]" => self.velocity = [d.float(0)?, d.float(1)?],
            "[homing check gap]" => self.check_gap = Some(one()?),
            "[homing time]" => self.time = Some(one()?),
            "[sync target move]" => self.sync_target_move = true,
            "[homing z axis]" => self.z_axis = one()?,
            "[homing keep distance]" => self.keep_distance = Some(one()?),
            "[max rotation]" => self.max_rotation = Some(d.float(0)?),
            "[init rotation]" => self.initial_rotation = Some(d.float(0)?),
            "[diff rotation]" => self.diff_rotation = Some(d.float(0)?),
            "[sync animation rotation]" => self.sync_rotation = one()? != 0,
            _ => bail!("unknown homing field"),
        }
        Ok(())
    }
}
impl Particle {
    /// 901336..901435 的四项只写入当前记录，关闭后不能再修改上一条。
    fn apply(&mut self, d: &Declaration, key: &str) -> Result<()> {
        match key {
            "[file]" => self.path = d.first()?.to_owned(),
            "[create delay]" => self.delay = d.integer(0)?,
            "[create sound]" => self.sound = Some(d.first()?.to_owned()),
            "[follow parent]" => self.follow_parent = Some(d.numbers()?),
            _ => bail!("unknown particle field"),
        }
        Ok(())
    }
}
/// 900C43 的声明值。90DC89 的 −1 表示不覆盖实例初值。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum QuestType {
    None = 0,
    MustBeDestroyed = 1,
    ChaosObject = 2,
}

impl PassiveObjectDocument {
    /// 4ACD9D 先安装声明，再由 4AD871 的陷阱标志覆盖对象 +518。
    pub fn quest_type(&self) -> Option<QuestType> {
        if self.trap {
            return Some(QuestType::MustBeDestroyed);
        }
        match self.quest.as_deref()? {
            "[none]" => Some(QuestType::None),
            "[must be destroyed]" => Some(QuestType::MustBeDestroyed),
            "[chaos object]" => Some(QuestType::ChaosObject),
            _ => None,
        }
    }
    /// 51FF59 登记房间状态和 51C3B0 检查清场使用同一条件。
    pub fn must_be_destroyed(&self) -> bool {
        self.quest_type() == Some(QuestType::MustBeDestroyed)
    }

    /// 保存诊断与原声明；运行时装载单独要求没有语义错误。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        Self::read(raw, false)
    }
    /// 归档检查保留缺参诊断，播放按 OBJ 读取函数的字段写入处理。
    pub fn parse_for_playback(raw: &[u8]) -> Result<Self> {
        Self::read(raw, true)
    }
    /// 运行时与审计共享有序声明及标签分派。
    fn read(raw: &[u8], playback: bool) -> Result<Self> {
        let mut doc = Self::default();
        let fields = declarations(raw)?;
        let mut particles = false;
        let mut particle = None;
        let mut homing = false;
        for d in &fields {
            let key = d.tag.to_ascii_lowercase();
            let result = match key.as_str() {
                "[add particles]" if !particles && !homing => {
                    particles = true;
                    Ok(())
                }
                "[particle]" if particles && particle.is_none() => {
                    particle = Some(Particle::default());
                    Ok(())
                }
                "[/particle]" if particle.is_some() => {
                    let item = particle.take().unwrap();
                    if item.path.is_empty() {
                        doc.diagnostics
                            .push(format!("{} missing particle file", d.line));
                    }
                    doc.particles.push(item);
                    Ok(())
                }
                "[/add particles]" if particles && particle.is_none() => {
                    particles = false;
                    Ok(())
                }
                _ if particles => particle
                    .as_mut()
                    .context("outside particle")
                    .and_then(|p| p.apply(d, &key)),
                "[homing]" if !homing => {
                    homing = true;
                    doc.homing.get_or_insert_with(Homing::default);
                    Ok(())
                }
                "[/homing]" if homing => {
                    homing = false;
                    Ok(())
                }
                _ if homing => doc.homing.as_mut().unwrap().apply(d, &key),
                _ => doc.apply(d, playback, &key),
            };
            if let Err(error) = result {
                doc.diagnostics
                    .push(format!("{} {} {error}", d.line, d.tag));
            }
        }
        if particles || homing {
            doc.diagnostics.push("unterminated OBJ section".into());
        }
        doc.declarations = fields;
        Ok(doc)
    }
    /// 编号来自 passiveobject.lst，不能用 PVF 条目序号代替对象编号。
    pub fn load(archive: &crate::Archive, index: u32) -> Result<(String, Self)> {
        let paths =
            crate::appearance::numbered_paths(&archive.read("passiveobject/passiveobject.lst")?)?;
        Self::load_indexed(archive, index, &paths)
    }
    /// 地图一次创建多个被动对象时，共用当次读取的编号表。
    pub fn load_indexed(
        archive: &crate::Archive,
        index: u32,
        paths: &std::collections::BTreeMap<u32, String>,
    ) -> Result<(String, Self)> {
        let path = format!(
            "passiveobject/{}",
            paths.get(&index).context("unknown passive object")?
        );
        let doc = Self::parse_for_playback(&archive.read(&path)?)?;
        ensure!(doc.diagnostics.is_empty(), "{path}: {:?}", doc.diagnostics);
        Ok((path, doc))
    }
    /// 0x900679..901847 主标签与分段子项；不同版本额外声明同样保留，证据范围见文档。
    fn apply(&mut self, d: &Declaration, playback: bool, key: &str) -> Result<()> {
        let one = || d.integer(0);
        let string = || d.first().map(str::to_owned);
        match key {
            "[name]" => self.name = Some(string()?),
            "[width]" => self.width = Some(d.numbers()?),
            "[floating height]" => self.floating_height = Some(one()?),
            "[layer]" => self.layer = Some(string()?),
            "[layer level]" => self.layer_level = Some(one()?),
            "[pass type]" => self.pass_type = Some(string()?),
            "[piercing power]" => self.piercing_power = Some(one()?),
            "[piercing tolerance]" => self.piercing_tolerance = Some(one()?),
            "[category]" => self.categories.extend(d.values.clone()),
            "[basic motion]" => self.basic_motion = Some(string()?),
            "[etc motion]" => self.motions.extend(d.values.clone()),
            "[basic action]" => self.basic_action = Some(string()?),
            "[last action]" => self.last_action = Some(string()?),
            "[etc action]" => self.actions.extend(d.values.clone()),
            "[under gravity]" => self.under_gravity |= one()? == 1,
            "[vanish on move collision]" => self.vanish_on_collision = Some(one()? == 1),
            "[trap]" => self.trap |= one()? == 1,
            "[allow friend hit]" => self.allow_friend_hit |= one()? == 1,
            "[team]" => self.team = Some(one()?),
            "[destroy particle]" => self.destroy_particle = d.values.first().cloned(),
            "[attack info]" => self.attack = d.values.first().cloned(),
            "[etc attack info]" => self.attacks.extend(d.values.clone()),
            "[int data]" => {
                for n in &d.values {
                    self.int_data.push(integer_value(n)?);
                }
            }
            "[string data]" => self.string_data.extend(d.values.clone()),
            "[quest type]" => self.quest = Some(string()?),
            "[hp max]" => self.hp_max = Some(one()?),
            "[hp destroy]" => self.hp_destroy = one()? == 1,
            "[hp gage]" => self.hp_gage = one()? != 0,
            "[is hp by difficulty]" => self.hp_by_difficulty = one()? != 0,
            "[object destroy condition]" => self.destroy.parse(d)?,
            // 900D81..900DEC 只在反引号子指令中设置计时条件。单独的标签保留在原声明。
            "[time limite]" => {
                d.integer(0)?;
            }
            "[sound category]" | "[add object effect]" => {
                let mut at = 0;
                for _ in 0..counted(d, &mut at)? {
                    let sound = d.tag.eq_ignore_ascii_case("[sound category]");
                    let event = if sound {
                        at += 1;
                        d.values.get(at - 1).context("sound event missing")?.clone()
                    } else {
                        String::new()
                    };
                    if playback && sound && event == "[after object create]" && at == d.values.len()
                    {
                        // 90104E 读取失败时仍沿用 901024 的同一字符串，901055 独立读取索引。
                        self.sounds.push(Sound {
                            name: event.clone(),
                            event,
                            index: 0,
                            frame: None,
                            trailing: vec![],
                        });
                        break;
                    }
                    let name = d.values.get(at).context("missing effect or sound")?.clone();
                    let index = d.integer(at + 1)?;
                    at += 2;
                    let frame = if event == "[on frame]" {
                        at += 1;
                        Some(d.integer(at - 1)?)
                    } else {
                        None
                    };
                    if sound {
                        self.sounds.push(Sound {
                            event,
                            name,
                            index,
                            frame,
                            trailing: Vec::new(),
                        });
                    } else {
                        self.effects.push((name, index));
                    }
                }
                if at < d.values.len() && d.tag.eq_ignore_ascii_case("[sound category]") {
                    let tail = &d.values[at..];
                    self.sounds
                        .last_mut()
                        .context("sound record missing")?
                        .trailing
                        .extend_from_slice(tail);
                    at = d.values.len();
                }
                ensure!(at == d.values.len(), "extra event parameters");
            }
            "[die when parent die]" => self.die_with_parent = one()? != 0,
            "[following immortal]" => self.following_immortal = one()? != 0,
            "[apply physics]" => self.physics = Some(one()?),
            "[is blocking obj]" => self.blocking = one()? != 0,
            "[can beat index]" => self.can_beat_index = Some(one()?),
            "[for tournament]" => self.tournament = one()? != 0,
            "[for school]" => self.school = one()? != 0,
            "[transparent on meet player]" => self.transparent = Some(one()? != 0),
            "[pvp room transparent value for observer]" => {
                self.observer_alpha = Some(one()? as i16)
            }
            "[/category]"
            | "[/etc motion]"
            | "[/etc action]"
            | "[/etc actioin]"
            | "[/etc attack info]"
            | "[/destroy particle]"
            | "[/int data]"
            | "[/string data]"
            | "[/object destroy condition]"
            | "[/sound category]"
            | "[/add object effect]" => {}
            _ => bail!("unrecognized OBJ tag"),
        }
        Ok(())
    }
}
