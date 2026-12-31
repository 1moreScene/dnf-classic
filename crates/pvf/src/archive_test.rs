use super::*;

struct Fixture(std::path::PathBuf);
impl Drop for Fixture {
    /// 测试失败时也清理本次独占文件，先创建的守卫最后释放。
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// 首次访问前截断源文件并原子替换，跨页读取仍应取得原始副本。第二次打开读取新内容。
#[cfg(target_os = "macos")]
#[test]
fn macos_pvf_survives_truncation_and_replacement() -> Result<()> {
    let name = format!(
        "dnf-pvf-test-{}-{}.PVF",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos()
    );
    let fixture = Fixture(std::env::temp_dir().join(name));
    let replacement = Fixture(fixture.0.with_extension("new"));
    let original = vec![17; 1024 * 1024];
    fs::write(&fixture.0, &original)?;
    let bytes = FileBytes::open(&fixture.0)?;
    assert!(matches!(&bytes.storage, FileStorage::Snapshot(_)));
    fs::write(&fixture.0, b"x")?;
    fs::write(&replacement.0, b"replacement")?;
    fs::rename(&replacement.0, &fixture.0)?;
    assert_eq!(&*bytes, original);
    assert_eq!(&*FileBytes::open(&fixture.0)?, b"replacement");
    fs::remove_file(&fixture.0)?;
    assert_eq!(bytes.read_range(1024..4096)?, original[1024..4096]);
    Ok(())
}

/// Windows 映射期必须拒绝写入和删除；其它平台的独立快照必须不受外部写入影响。
#[test]
fn file_bytes_keep_immutable_snapshot() -> Result<()> {
    use std::io::Write;
    let name = format!(
        "dnf-file-bytes-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    );
    let fixture = Fixture(std::env::temp_dir().join(name));
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&fixture.0)?
        .write_all(b"original bytes")?;
    let bytes = FileBytes::open(&fixture.0)?;
    assert_eq!(&*bytes, b"original bytes");
    assert_eq!(bytes.read_range(1..9)?, b"riginal ");
    assert!(bytes.read_range(14..14)?.is_empty());
    assert!(bytes.read_range(14..15).is_err());
    std::thread::scope(|scope| {
        for _ in 0..4 {
            let bytes = &bytes;
            scope.spawn(move || {
                for _ in 0..100 {
                    assert_eq!(bytes.read_range(2..13).unwrap(), b"iginal byte");
                }
            });
        }
    });
    #[cfg(windows)]
    {
        assert!(fs::OpenOptions::new().write(true).open(&fixture.0).is_err());
        assert!(fs::remove_file(&fixture.0).is_err());
    }
    #[cfg(not(windows))]
    fs::write(&fixture.0, b"changed")?;
    assert_eq!(&*bytes, b"original bytes");
    drop(bytes);
    fs::write(&fixture.0, b"changed")?;
    assert_eq!(fs::read(&fixture.0)?, b"changed");
    Ok(())
}
