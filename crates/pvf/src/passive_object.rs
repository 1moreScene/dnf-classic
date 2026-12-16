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
    /// 相对路径中的斜线只在解析引用时规范化。
    pub fn first(&self) -> Result<&str> {
        Ok(self.values.first().context("missing declaration value")?)
    }
}
/// 词法层已区分反引号与标签，因此反引号内的 [on attack] 等仍是参数。
pub fn declarations(raw: &[u8]) -> Result<Vec<Declaration>> {
    let mut out: Vec<Declaration> = Vec::new();
    for token in text_and_tokens(raw)?.2.tokens {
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
    pub enabled: bool,
    pub follow: String,
    pub index: Option<i32>,
    pub velocity: [i32; 2],
    pub check_gap: Option<i32>,
    pub time: Option<i32>,
    pub keep_distance: Option<i32>,
    pub sync_rotation: bool,
    pub z_axis: bool,
    pub max_rotation: Option<i32>,
    pub initial_rotation: Option<i32>,
    pub diff_rotation: Option<i32>,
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
    pub observer_alpha: Option<i32>,
    pub can_beat_index: Option<i32>,
    pub follow_parent: Option<[i32; 3]>,
    pub die_with_parent: bool,
    pub following_immortal: bool,
    pub sync_target_move: bool,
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
impl PassiveObjectDocument {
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
        for d in &fields {
            if let Err(error) = doc.apply(d, playback) {
                doc.diagnostics
                    .push(format!("{} {} {error}", d.line, d.tag));
            }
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
    fn apply(&mut self, d: &Declaration, playback: bool) -> Result<()> {
        let one = || d.integer(0);
        let string = || d.first().map(str::to_owned);
        let homing = &mut self.homing;
        match d.tag.to_ascii_lowercase().as_str() {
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
            "[under gravity]" => self.under_gravity = one()? != 0,
            "[vanish on move collision]" => self.vanish_on_collision = Some(one()? == 1),
            "[trap]" => self.trap = one()? != 0,
            "[allow friend hit]" => self.allow_friend_hit = one()? != 0,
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
            "[hp destroy]" => self.hp_destroy = one()? != 0,
            "[hp gage]" => self.hp_gage = one()? != 0,
            "[is hp by difficulty]" => self.hp_by_difficulty = one()? != 0,
            "[object destroy condition]" => self.destroy.parse(d)?,
            "[time limite]" => self.destroy.time_limit = Some(one()?),
            "[sound category]" | "[add object effect]" => {
                let mut at = 0;
                for _ in 0..counted(d, &mut at)? {
                    let sound = d.tag == "[sound category]";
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
                if at < d.values.len() && d.tag == "[sound category]" {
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
            "[add particles]" => {}
            "[particle]" => self.particles.push(Particle::default()),
            "[file]" => {
                self.particles
                    .last_mut()
                    .context("file outside particle")?
                    .path = string()?
            }
            "[create delay]" => {
                self.particles
                    .last_mut()
                    .context("delay outside particle")?
                    .delay = one()?
            }
            "[create sound]" => {
                self.particles
                    .last_mut()
                    .context("sound outside particle")?
                    .sound = Some(string()?)
            }
            "[follow parent]" => self.follow_parent = Some(d.numbers()?),
            "[die when parent die]" => self.die_with_parent = one()? != 0,
            "[following immortal]" => self.following_immortal = one()? != 0,
            "[sync target move]" => self.sync_target_move = true,
            "[apply physics]" => self.physics = Some(one()?),
            "[is blocking obj]" => self.blocking = one()? != 0,
            "[can beat index]" => self.can_beat_index = Some(one()?),
            "[homing]" => *homing = Some(Homing::default()),
            "[homing use]" => {
                homing.as_mut().context("homing section missing")?.enabled = one()? != 0
            }
            "[homing follow]" => {
                let h = homing.as_mut().context("homing section missing")?;
                h.follow = string()?;
                if d.values.len() > 1 {
                    h.index = Some(d.integer(1)?);
                }
            }
            "[homing velocity]" => {
                homing.as_mut().context("homing section missing")?.velocity = d.numbers()?
            }
            "[homing check gap]" => {
                homing.as_mut().context("homing section missing")?.check_gap = Some(one()?)
            }
            "[homing time]" => {
                homing.as_mut().context("homing section missing")?.time = Some(one()?)
            }
            "[homing z axis]" => {
                homing.as_mut().context("homing section missing")?.z_axis = one()? != 0
            }
            "[homing keep distance]" => {
                homing
                    .as_mut()
                    .context("homing section missing")?
                    .keep_distance = Some(one()?)
            }
            "[max rotation]" => {
                homing
                    .as_mut()
                    .context("homing section missing")?
                    .max_rotation = Some(one()?)
            }
            "[init rotation]" => {
                homing
                    .as_mut()
                    .context("homing section missing")?
                    .initial_rotation = Some(one()?)
            }
            "[diff rotation]" => {
                homing
                    .as_mut()
                    .context("homing section missing")?
                    .diff_rotation = Some(one()?)
            }
            "[sync animation rotation]" => {
                homing
                    .as_mut()
                    .context("homing section missing")?
                    .sync_rotation = one()? != 0
            }
            "[for tournament]" => self.tournament = one()? != 0,
            "[for school]" => self.school = one()? != 0,
            "[transparent on meet player]" => self.transparent = Some(one()? != 0),
            "[pvp room transparent value for observer]" => self.observer_alpha = Some(one()?),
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
            | "[/add object effect]"
            | "[/particle]"
            | "[/add particles]"
            | "[/homing]" => {}
            _ => bail!("unrecognized OBJ tag"),
        }
        Ok(())
    }
}
