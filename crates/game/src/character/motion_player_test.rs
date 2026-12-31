use super::*;

/// 将原 CPU 夹具的帧框逐项装入正式动画结构，不由被测最大值反推期待数据。
fn clip(frames:&serde_json::Value)->AnimationClip {
    AnimationClip {looping:false,frames:frames.as_array().unwrap().iter().map(|boxes|AnimationFrame {
        image_rate_x:None,flip_override:None,delay_ms:10,loop_target:None,loop_repetitions:0,flag:None,shadow:None,sound:None,damage_type:None,
        attack_boxes:boxes.as_array().unwrap().iter().map(|bounds|std::array::from_fn(|i|bounds[i].as_i64().unwrap() as i32)).collect(),
        damage_boxes:Vec::new(),
    }).collect()}
}

/// 拔击换向先移除旧框、再安装新框。主体的受击框始终只缩放一次。
#[test]
fn gunner_launcher_scaled_draw() -> Result<()> {
    let a = crate::test_archive()?;
    let (path, _) = Document::for_job(&a, 2)?;
    let mut motions = CharacterMotionPlayer::load(&a, &path, 0)?;
    let motion = motions.load_extra(&a, 17, 0)?;
    motions.setCurrentAnimation(Some(motion))?;
    let boxes = [vec![[8,-15,6,25,30,40]], vec![[16,-15,14,30,30,20]]];
    motions.replace_attack_boxes(2, &boxes)?;
    motions.current_mut().unwrap().set_action_size(Some(1.5));
    let scaled = motions.getCurrentAnimation().unwrap().1.clip.clone();
    motions.replace_attack_boxes(2, &[vec![], vec![]])?;
    motions.replace_attack_boxes(2, &boxes)?;
    for (before, after) in scaled.frames.iter().zip(&motions.getCurrentAnimation().unwrap().1.clip.frames) {
        assert_eq!(before.damage_boxes, after.damage_boxes);
        assert_eq!(before.attack_boxes, after.attack_boxes);
    }
    Ok(())
}

/// 原 24 组带超大非第五帧的记录，验证按武器层读取指定帧，空武器不误用主体范围。
#[test]
fn noirpera_mage_thrust_extent()->Result<()> {
    let a=crate::test_archive()?;
    let document:serde_json::Value=serde_json::from_slice(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"),"/../../docs/pvf-script/evidence/noirpera-mage-native.json"))?)?;
    let mut motions=CharacterMotionPlayer::load(&a,"character/mage/mage.chr",0)?;
    motions.load_extra(&a,1,0)?;motions.load_extra(&a,29,0)?;
    for row in document["thrust_extent"].as_array().unwrap() {
        let key=BodyMotion {action:ActionMotion::Extra,index:if row["powder"].as_bool().unwrap(){29}else{1}};
        motions.bodies.get_mut(&key).unwrap().animation.clip=Arc::new(clip(&row["body"]));
        motions.weapon_bodies.clear();
        if row["weapon"].as_bool().unwrap() {
            motions.install_weapon_bodies(key,row["weapons"].as_array().unwrap().iter().map(|v|Arc::new(clip(v))).collect())?;
        }
        assert_eq!(motions.weapon_attack_extent(key,5,true),row["maximum"].as_i64().unwrap() as i32,"{row}");
    }
    Ok(())
}
