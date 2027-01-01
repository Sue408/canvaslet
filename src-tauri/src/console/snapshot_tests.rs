use super::*;
use crate::console::resources::ResourceSample;
use crate::domain::binding::Selector;
use crate::domain::plan::CanvasSlot;

fn monitor(number: u32, primary: bool, id: &str) -> MonitorMeta {
    MonitorMeta {
        name: format!(r"\\.\DISPLAY{number}"),
        number: Some(number),
        primary,
        position: (0, 0),
        size: (1920, 1080),
        scale: 1.0,
        id: Some(id.to_string()),
        friendly: Some(format!("Friendly {number}")),
    }
}

fn ready(target: &str, set: &str) -> Binding {
    Binding {
        raw_target: target.to_string(),
        selector: Selector::parse(target).expect("selector"),
        entry: Entry::Ready(url::Url::parse("http://localhost/set/index.html").expect("url")),
        set_display: set.to_string(),
    }
}

fn failed(target: &str, set: &str, reason: &str) -> Binding {
    Binding {
        raw_target: target.to_string(),
        selector: Selector::parse(target).expect("selector"),
        entry: Entry::Failed(reason.to_string()),
        set_display: set.to_string(),
    }
}

fn slot(label: &str, binding_idx: usize, monitor_name: &str) -> CanvasSlot {
    CanvasSlot {
        label: label.to_string(),
        binding_idx,
        monitor_name: monitor_name.to_string(),
        entry_key: "ready".to_string(),
    }
}

fn item(name: &str, updated_at: u64) -> LibraryItem {
    LibraryItem {
        name: name.to_string(),
        entry: format!("sets/{name}/index.html"),
        updated_at,
    }
}

fn base_inputs(monitors: Vec<MonitorMeta>, bindings: Vec<Binding>) -> SnapshotInputs {
    SnapshotInputs {
        revision: 7,
        paused: false,
        autostart: false,
        config_path: r"C:\tmp\canvaslet.toml".to_string(),
        config_unavailable: false,
        config_error: None,
        service_root: r"C:\tmp\service".to_string(),
        log_path: r"C:\tmp\logs\canvaslet.log".to_string(),
        log_level: "info".to_string(),
        monitors,
        bindings,
        slots: Vec::new(),
        loaded: HashSet::new(),
        library: Vec::new(),
        resources: Vec::new(),
    }
}

#[test]
fn pins_and_shared_rule_affected_screen_counts() {
    let monitors = vec![
        monitor(1, true, "P1"),
        monitor(2, false, "S2"),
        monitor(3, false, "S3"),
    ];
    let bindings = vec![
        ready("primary", "sets/epoch/index.html"),
        ready("secondary", "sets/storm/index.html"),
        failed("id:OFF", "sets/graph/index.html", "entry not found"),
    ];
    let mut inputs = base_inputs(monitors, bindings);
    inputs.library = vec![
        item("epoch", 10),
        item("storm", 20),
        item("minimal", 30),
        item("graph", 40),
    ];
    let snapshot = assemble(inputs);
    assert_eq!(snapshot.revision, 7);
    assert_eq!(snapshot.version, env!("CARGO_PKG_VERSION"));
    assert_eq!(snapshot.monitors.len(), 3);
    assert_eq!(snapshot.monitors[0].pin, Some(Pin::Primary));
    assert_eq!(snapshot.monitors[1].pin, Some(Pin::Shared));
    assert_eq!(snapshot.monitors[2].pin, Some(Pin::Shared));
    assert_eq!(snapshot.monitors[0].affected_screens, 1);
    assert_eq!(snapshot.monitors[1].affected_screens, 2);
    assert_eq!(snapshot.monitors[2].affected_screens, 2);
    assert_eq!(snapshot.monitors[0].target.as_deref(), Some("primary"));
    assert_eq!(snapshot.monitors[1].binding_index, Some(1));
    assert_eq!(snapshot.monitors[1].number, 2);
    assert_eq!(snapshot.monitors[1].friendly, "Friendly 2");
    assert_eq!(snapshot.offline.len(), 1);
    assert_eq!(snapshot.offline[0].index, 2);
    assert_eq!(snapshot.offline[0].target, "id:OFF");
    assert_eq!(snapshot.offline[0].entry, EntryStatus::Failed);
    assert_eq!(
        snapshot.offline[0].reason.as_deref(),
        Some("entry not found")
    );
    let states: Vec<(String, LibraryStatus)> = snapshot
        .library
        .iter()
        .map(|set| (set.name.clone(), set.state))
        .collect();
    assert_eq!(
        states,
        vec![
            ("epoch".to_string(), LibraryStatus::InUse),
            ("graph".to_string(), LibraryStatus::Pending),
            ("minimal".to_string(), LibraryStatus::Unused),
            ("storm".to_string(), LibraryStatus::InUse),
        ]
    );
}

#[test]
fn offline_uses_claim_result_and_shadowed_binding_is_pending() {
    let monitors = vec![monitor(1, true, "P1"), monitor(2, false, "S2")];
    let bindings = vec![
        ready("primary", "sets/epoch/index.html"),
        ready("id:P1", "sets/storm/index.html"),
        ready("id:S2", "sets/minimal/index.html"),
        ready("id:DEAD", "sets/graph/index.html"),
    ];
    let mut inputs = base_inputs(monitors, bindings);
    inputs.library = vec![
        item("epoch", 1),
        item("storm", 1),
        item("minimal", 1),
        item("graph", 1),
    ];
    let snapshot = assemble(inputs);
    assert_eq!(snapshot.monitors[0].binding_index, Some(0));
    assert_eq!(snapshot.monitors[1].binding_index, Some(2));
    let offline: Vec<usize> = snapshot.offline.iter().map(|entry| entry.index).collect();
    assert_eq!(offline, vec![1, 3], "被更早规则遮住的 id: 绑定算离线");
    let state = |name: &str| {
        snapshot
            .library
            .iter()
            .find(|set| set.name == name)
            .map(|set| set.state)
    };
    assert_eq!(state("epoch"), Some(LibraryStatus::InUse));
    assert_eq!(state("minimal"), Some(LibraryStatus::InUse));
    assert_eq!(state("storm"), Some(LibraryStatus::Pending));
    assert_eq!(state("graph"), Some(LibraryStatus::Pending));
}

#[test]
fn canvas_state_covers_missing_slot_failed_starting_and_running() {
    let monitors = vec![
        monitor(1, true, "P1"),
        monitor(2, false, "S2"),
        monitor(3, false, "S3"),
        monitor(4, false, "S4"),
    ];
    let bindings = vec![
        ready("id:P1", "sets/a/index.html"),
        ready("id:S2", "sets/b/index.html"),
        failed("id:S3", "sets/c/index.html", "entry not found"),
        ready("id:S4", "sets/d/index.html"),
    ];
    let mut inputs = base_inputs(monitors, bindings);
    inputs.slots = vec![
        slot("canvas-0-DISPLAY1", 0, r"\\.\DISPLAY1"),
        slot("canvas-1-DISPLAY2", 1, r"\\.\DISPLAY2"),
        slot("canvas-2-DISPLAY3", 2, r"\\.\DISPLAY3"),
    ];
    inputs.loaded.insert("canvas-1-DISPLAY2".to_string());
    inputs.loaded.insert("canvas-2-DISPLAY3".to_string());
    let snapshot = assemble(inputs);
    let canvas = |index: usize| snapshot.monitors[index].canvas.clone();
    assert_eq!(
        canvas(0),
        Some(CanvasState {
            label: "canvas-0-DISPLAY1".to_string(),
            state: CanvasStatus::Starting,
            error: None
        }),
        "未加载完成 = starting"
    );
    assert_eq!(
        canvas(1),
        Some(CanvasState {
            label: "canvas-1-DISPLAY2".to_string(),
            state: CanvasStatus::Running,
            error: None
        }),
        "页面加载完成 = running"
    );
    assert_eq!(
        canvas(2),
        Some(CanvasState {
            label: "canvas-2-DISPLAY3".to_string(),
            state: CanvasStatus::EntryFailed,
            error: Some("entry not found".to_string())
        }),
        "入口失败优先于加载状态"
    );
    assert_eq!(canvas(3), None, "无槽位 = null");
}

#[test]
fn config_state_is_tri_state_and_error_clears() {
    let monitors = vec![monitor(1, true, "P1")];
    let bindings = vec![ready("primary", "sets/a/index.html")];

    let mut inputs = base_inputs(monitors.clone(), bindings.clone());
    inputs.config_unavailable = true;
    inputs.config_error = Some("bootstrap failed".to_string());
    let boot = assemble(inputs);
    assert_eq!(boot.config.state, ConfigStatus::Unavailable);
    assert_eq!(boot.config.error.as_deref(), Some("bootstrap failed"));

    let mut inputs = base_inputs(monitors.clone(), bindings.clone());
    inputs.config_error = Some("bad toml".to_string());
    let invalid = assemble(inputs);
    assert_eq!(invalid.config.state, ConfigStatus::Invalid);
    assert_eq!(invalid.config.error.as_deref(), Some("bad toml"));

    let mut inputs = base_inputs(monitors, bindings);
    inputs.config_error = None;
    let ok = assemble(inputs);
    assert_eq!(ok.config.state, ConfigStatus::Ok);
    assert!(ok.config.error.is_none());
}

#[test]
fn library_matching_normalizes_slashes_case_and_ignores_http() {
    let monitors = vec![monitor(1, true, "P1"), monitor(2, false, "S2")];
    let bindings = vec![
        ready("primary", r".\sets\Epoch\index.html"),
        failed("id:OFFLINE", "./sets/Graph/index.html", "missing"),
        failed("id:HTTP", "http://localhost:5173", "missing"),
    ];
    let mut inputs = base_inputs(monitors, bindings);
    inputs.library = vec![
        item("epoch", 1),
        item("graph", 2),
        item("http", 3),
        item("unused", 4),
    ];
    let snapshot = assemble(inputs);
    let state = |name: &str| {
        snapshot
            .library
            .iter()
            .find(|set| set.name == name)
            .map(|set| set.state)
    };
    assert_eq!(state("epoch"), Some(LibraryStatus::InUse));
    assert_eq!(state("graph"), Some(LibraryStatus::Pending));
    assert_eq!(state("http"), Some(LibraryStatus::Unused));
    assert_eq!(state("unused"), Some(LibraryStatus::Unused));
}

#[test]
fn snapshot_serializes_contract_camel_case_fields() {
    let monitors = vec![monitor(1, true, "P1")];
    let bindings = vec![ready("primary", "sets/epoch/index.html")];
    let mut inputs = base_inputs(monitors, bindings);
    inputs.revision = 9;
    inputs.paused = true;
    inputs.autostart = true;
    inputs.library = vec![item("epoch", 12345)];
    inputs.resources = vec![ResourceSample {
        at: 1000,
        cpu: 0.5,
        mem_mb: 128.5,
        gpu: None,
    }];
    let snapshot = assemble(inputs);
    assert!(snapshot.paused);
    assert!(snapshot.autostart);
    assert_eq!(snapshot.log.path, r"C:\tmp\logs\canvaslet.log");
    assert_eq!(snapshot.log.level, "info");
    assert_eq!(
        snapshot.resources[0],
        ResourceSample {
            at: 1000,
            cpu: 0.5,
            mem_mb: 128.5,
            gpu: None,
        }
    );
    let value = serde_json::to_value(&snapshot).expect("serialize");
    assert_eq!(value["revision"], 9);
    assert_eq!(value["serviceRoot"], r"C:\tmp\service");
    assert_eq!(value["monitors"][0]["bindingIndex"], 0);
    assert_eq!(value["monitors"][0]["affectedScreens"], 1);
    assert_eq!(value["monitors"][0]["pin"], "primary");
    assert_eq!(value["library"][0]["updatedAt"], 12345);
    assert_eq!(value["library"][0]["state"], "in_use");
    assert_eq!(value["resources"][0]["memMb"], 128.5);
    assert_eq!(value["resources"][0]["gpu"], serde_json::Value::Null);
    assert_eq!(value["config"]["state"], "ok");
}
