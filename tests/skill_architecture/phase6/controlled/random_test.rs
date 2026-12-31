// 临时构建只记共享随机源的输入、调用处和输出，不改变递推、抽取顺序或发包内容。
/// 由测试指定的目录隔离两席。一个进程只有客户端主线程写自己的日志。
fn record_draw(
    site: &std::panic::Location<'_>,
    shared: &SeededRandom,
    before: u32,
    clock: u32,
    result: u32,
) {
    use std::io::Write;
    let Some(path) = std::env::var_os("DNF_H_TICK") else {
        return;
    };
    let path = std::path::PathBuf::from(path);
    let time = std::fs::read_to_string(&path).unwrap();
    let log = path.with_file_name(format!("draws-{}.tsv", std::process::id()));
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
        .unwrap();
    writeln!(
        f,
        "{}\t{:p}\t{}\t{}\t{}\t{}\t{}\t{}",
        time,
        shared,
        site.file(),
        site.line(),
        before,
        clock,
        shared.seed,
        result
    )
    .unwrap();
}
