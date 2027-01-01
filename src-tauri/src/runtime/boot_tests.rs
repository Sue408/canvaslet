use super::*;
use std::sync::atomic::{AtomicU32, Ordering};

static SEQ: AtomicU32 = AtomicU32::new(0);

const GOOD_BACKUP: &str = "schema_version = 1\n\n[canvas]\nclick_through = true\n";
const BROKEN: &str = "[[canvas.screens]\ntarget =";

fn backup_of(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".bak");
    PathBuf::from(name)
}

fn scratch_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "canvaslet-boot-test-{}-{}-{tag}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("创建临时目录");
    dir
}

fn setup_with_main(tag: &str, text: &str) -> (PathBuf, PathBuf) {
    let dir = scratch_dir(tag);
    let cwd = dir.join("cwd");
    let exe_dir = dir.join("exe");
    fs::create_dir_all(&cwd).expect("建 cwd");
    fs::create_dir_all(&exe_dir).expect("建 exe");
    fs::create_dir_all(exe_dir.join("sets").join("hello")).expect("建组件集目录");
    fs::write(
        exe_dir.join("sets").join("hello").join("index.html"),
        "<html></html>",
    )
    .expect("写入口");
    fs::write(exe_dir.join("canvaslet.toml"), text).expect("写配置");
    (cwd, exe_dir)
}

#[test]
fn default_template_parses_with_zero_bindings() {
    let config = config::parse(DEFAULT_CONFIG_TEMPLATE).expect("模板应合法");
    assert_eq!(config.schema_version, 1);
    assert!(config.log.is_some(), "模板包含 [log]");
    let canvas = config.canvas.expect("模板包含 [canvas]");
    assert!(canvas.click_through);
    assert!(canvas.screens.is_empty(), "模板零绑定");
}

#[test]
fn missing_config_writes_default_template() {
    let dir = scratch_dir("template");
    let cwd = dir.join("cwd");
    let exe_dir = dir.join("exe");
    fs::create_dir_all(&cwd).expect("建 cwd");
    fs::create_dir_all(&exe_dir).expect("建 exe");

    let boot = Bootstrap::discover_with(&cwd, Some(&exe_dir), None, 0);
    let main = exe_dir.join("canvaslet.toml");
    assert!(main.is_file(), "首启应写入默认模板");
    assert_eq!(fs::read_to_string(&main).unwrap(), DEFAULT_CONFIG_TEMPLATE);
    assert!(matches!(boot.bootstrap_state, BootstrapState::Created));
    assert!(boot.bindings.is_empty());
    assert!(boot.click_through, "模板 click_through=true");
}

#[test]
fn missing_main_restores_valid_backup() {
    let dir = scratch_dir("restore");
    let cwd = dir.join("cwd");
    let exe_dir = dir.join("exe");
    fs::create_dir_all(&cwd).expect("建 cwd");
    fs::create_dir_all(&exe_dir).expect("建 exe");
    let main = exe_dir.join("canvaslet.toml");
    fs::write(backup_of(&main), GOOD_BACKUP).expect("写备份");

    let boot = Bootstrap::discover_with(&cwd, Some(&exe_dir), None, 0);
    assert_eq!(
        fs::read_to_string(&main).unwrap(),
        GOOD_BACKUP,
        "备份写回主文件"
    );
    assert!(boot.click_through);
    assert!(matches!(boot.bootstrap_state, BootstrapState::Found));
}

#[test]
fn corrupt_main_falls_back_to_backup_without_overwrite() {
    let dir = scratch_dir("fallback");
    let cwd = dir.join("cwd");
    let exe_dir = dir.join("exe");
    fs::create_dir_all(&cwd).expect("建 cwd");
    fs::create_dir_all(&exe_dir).expect("建 exe");
    let main = exe_dir.join("canvaslet.toml");
    fs::write(&main, BROKEN).expect("写坏配置");
    fs::write(backup_of(&main), GOOD_BACKUP).expect("写备份");

    let boot = Bootstrap::discover_with(&cwd, Some(&exe_dir), None, 0);
    assert_eq!(fs::read_to_string(&main).unwrap(), BROKEN, "坏主文件不覆盖");
    assert!(boot.click_through, "使用备份配置");
    assert!(matches!(boot.bootstrap_state, BootstrapState::Found));
}

#[test]
fn both_bad_records_failed_and_keeps_running() {
    let dir = scratch_dir("unavailable");
    let cwd = dir.join("cwd");
    let exe_dir = dir.join("exe");
    fs::create_dir_all(&cwd).expect("建 cwd");
    fs::create_dir_all(&exe_dir).expect("建 exe");
    let main = exe_dir.join("canvaslet.toml");
    fs::write(&main, BROKEN).expect("写坏配置");
    fs::write(backup_of(&main), BROKEN).expect("写坏备份");

    let boot = Bootstrap::discover_with(&cwd, Some(&exe_dir), None, 0);
    assert!(boot.bindings.is_empty());
    assert!(matches!(boot.bootstrap_state, BootstrapState::Failed(_)));
    assert_eq!(boot.state_label(), "failed");
    assert!(boot.state_reason().is_some());
}

#[test]
fn valid_main_parses_bindings_and_launcher() {
    let text = "schema_version = 1\n\n[canvas]\nclick_through = false\n\n\
[[canvas.screens]]\ntarget = \"primary\"\nset = \"sets/hello/index.html\"\n\n\
[[canvas.screens]]\ntarget = \"secondary\"\nset = \"sets/missing/index.html\"\n\n\
[launcher]\nnotes = \"notepad.exe\"\n";
    let (cwd, exe_dir) = setup_with_main("bindings", text);
    let boot = Bootstrap::discover_with(&cwd, Some(&exe_dir), None, 0);
    assert!(!boot.click_through);
    assert_eq!(boot.bindings.len(), 2);
    assert!(matches!(boot.bindings[0].entry, Entry::Ready(_)));
    match &boot.bindings[1].entry {
        Entry::Failed(reason) => assert!(reason.contains("not found"), "{reason}"),
        other => panic!("缺失入口应为 Failed：{other:?}"),
    }
    assert_eq!(
        boot.launcher.get("notes").map(String::as_str),
        Some("notepad.exe")
    );
}

#[test]
fn reload_from_applies_valid_config_and_rejects_invalid_without_touching_old() {
    let initial = "schema_version = 1

[canvas]
click_through = true

[[canvas.screens]]
target = \"primary\"
set = \"sets/hello/index.html\"
";
    let (cwd, exe_dir) = setup_with_main("reload", initial);
    let boot = Bootstrap::discover_with(&cwd, Some(&exe_dir), None, 0);
    assert!(boot.click_through);
    assert_eq!(boot.bindings.len(), 1);

    fs::create_dir_all(exe_dir.join("alt").join("sets").join("alt")).expect("建 alt 根");
    fs::write(
        exe_dir
            .join("alt")
            .join("sets")
            .join("alt")
            .join("index.html"),
        "<html>alt</html>",
    )
    .expect("写 alt 入口");
    let next_text = "schema_version = 1

[canvas]
click_through = false
root = \"alt\"

[[canvas.screens]]
target = \"primary\"
set = \"sets/alt/index.html\"

[launcher]
notepad = \"notepad.exe\"
";
    let next = boot.reload_from(next_text).expect("合法新配置应可应用");
    assert!(!next.click_through);
    assert_eq!(
        next.service_root,
        exe_dir.join("alt").canonicalize().unwrap()
    );
    assert_eq!(next.bindings.len(), 1);
    assert!(
        matches!(&next.bindings[0].entry, Entry::Ready(url) if url.path().contains("sets/alt/index.html"))
    );
    assert_eq!(
        next.launcher.get("notepad").map(String::as_str),
        Some("notepad.exe")
    );
    assert_eq!(next.config_path, boot.config_path);

    let err = boot
        .reload_from(
            "[[canvas.screens]
target =",
        )
        .expect_err("坏配置应拒绝");
    assert!(err.contains("TOML parse error"), "{err}");
    assert!(boot.click_through, "旧快照保持不变");
    assert_eq!(boot.service_root, exe_dir.canonicalize().unwrap());
    assert!(boot.launcher.is_empty());
    assert!(
        boot.reload_from(
            "schema_version = 2
"
        )
        .is_err(),
        "版本不符应拒绝"
    );
    assert!(
        boot.reload_from(
            "schema_version = 1
[log]
file = \"../x.log\"
"
        )
        .is_err(),
        "[log].file 校验仍在 reload 生效"
    );
}
