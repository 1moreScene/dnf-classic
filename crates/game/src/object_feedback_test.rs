use super::*;

/// 与48组原函数完整坐标/登记输出比对，并由正式WorldAnimation消费者更新跟随位置。
#[test]
fn noirpera_command_graphics()->Result<()> {
    let root=std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"),"/../../"));
    let pvf=crate::test_archive()?;
    let feedback=CommandFeedback::load(&pvf)?;
    let data:serde_json::Value=serde_json::from_slice(&std::fs::read(root.join("docs/pvf-script/evidence/noirpera-ador.json"))?)?;
    for row in data["original_command_graphics"].as_array().unwrap() {
        let point=|key:&str|std::array::from_fn(|i|row[key][i].as_i64().unwrap() as i32);
        let position=point("position");let offset:[i32;2]=std::array::from_fn(|i|row["offset"][i].as_i64().unwrap() as i32);
        let mut world=ObjectWorld::default();
        feedback.play(row["received"].as_bool().unwrap(),&mut world,[0x211,12],position,
            row["height"].as_i64().unwrap() as i32,row["floating"].as_i64().unwrap() as i32,offset,1000)?;
        let effect=&world.effects[0];
        let expected=row["events"].as_array().unwrap().iter().find(|event|event[0]=="position").unwrap();
        assert_eq!(effect.position,std::array::from_fn(|i|expected[i+1].as_i64().unwrap() as i32),"{row}");
        let resource=row["events"].as_array().unwrap().iter().find(|event|event[0]=="animation").unwrap();
        assert_eq!(effect.path,resource[1].as_str().unwrap().to_ascii_lowercase());
        assert!(effect.right && effect.independent);
        assert!(matches!(effect.reference,Some(GraphicReference{object:GraphicObject::Network([0x211,12]),before:false})));
        let expected=effect.position.map(|v|v+10);let parent=position.map(|v|v+10);
        world.advance(1010,parent,true)?;
        assert_eq!(world.effects[0].position,expected,"{row}");
    }
    Ok(())
}
