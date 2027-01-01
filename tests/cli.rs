use serde_json::Value;
use std::process::{Command, Output};
fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xxtop"))
        .args(args)
        .env("LANG", "C")
        .env("PATH", "/nonexistent")
        .output()
        .unwrap()
}
fn ok(args: &[&str]) -> String {
    let result = run(args);
    assert!(
        result.status.success(),
        "{} {:?}",
        String::from_utf8_lossy(&result.stderr),
        args
    );
    assert!(result.stderr.is_empty());
    let s = String::from_utf8(result.stdout).unwrap();
    assert!(!s.contains('\x1b'));
    s
}
fn json(args: &[&str]) -> Value {
    let mut v = vec!["--json"];
    v.extend_from_slice(args);
    serde_json::from_str(&ok(&v)).unwrap()
}
#[test]
fn cli_validation() {
    for args in [
        &["--interval", "500ms"][..],
        &["--timeout", "inf"],
        &["--count", "0"],
        &["--vendor", "unknown"],
        &["--vendor", "nvidia", "--backend", "sysfs"],
        &["--devices", "HY:1-0"],
        &["--devices", "NV:1.1"],
        &["--devices", "NP:999999"],
        &["--json", "--doctor"],
        &["--once", "--watch"],
        &["--no-processes", "--args"],
        &["--hy-smi-path", "./bad"],
        &["--demo", "--replay", "file"],
        &["--demo", "--devices", "HY:60"],
    ] {
        let r = run(args);
        assert!(!r.status.success());
        assert!(r.stdout.is_empty() && !r.stderr.is_empty());
    }
}
#[test]
fn demo_is_explicit() {
    let result = json(&[
        "--demo",
        "--hy-smi-path",
        "/not/a/program",
        "--nvidia-smi-path",
        "/missing",
    ]);
    assert_eq!(result["schema"], "xxtop/v1");
    assert_eq!(result["mode"], "demo");
    assert_eq!(result["devices"].as_array().unwrap().len(), 8);
    assert_eq!(result["stacks"].as_object().unwrap().len(), 4);
    assert!(!result["processes"].to_string().contains("command"));
    assert_eq!(result["warnings"], serde_json::json!([]));
    assert!(ok(&["--version"]).starts_with("xxtop "));
    assert!(ok(&["--licenses"]).contains("unicode-width"));
}
#[test]
fn command_filter_is_scoped() {
    let f = json(&["--demo", "--devices", "HY:0", "--pid", "24816", "--args"]);
    assert_eq!(f["devices"].as_array().unwrap().len(), 1);
    assert_eq!(f["processes"].as_array().unwrap().len(), 1);
    let p = &f["processes"][0];
    assert_eq!(p["allocations"].as_array().unwrap().len(), 1);
    assert_eq!(p["vram_mib"], 48640.);
    assert_eq!(p["all_cards_mib"], 94720.);
    assert!(p["command"].as_str().unwrap().contains("--batch-size"));
    assert!(!f["parents"].to_string().contains("train.py"));
    let filtered = json(&[
        "--demo",
        "-d",
        "0-1",
        "--vendor",
        "hy,huawei,nv",
        "--no-processes",
    ]);
    assert_eq!(filtered["devices"].as_array().unwrap().len(), 6);
    assert_eq!(filtered["processes"], serde_json::json!([]));
    assert_eq!(filtered["parents"], serde_json::json!([]));
    assert_eq!(filtered["stacks"]["ascend"]["process_source"], "disabled");
}
#[test]
fn hygon_unallocated_total() {
    let f = json(&["--replay", "tests/fixtures/hygon.txt"]);
    assert_eq!(f["devices"][0]["vram_total_mib"], 65536.);
    assert_eq!(f["devices"][1]["firmware"]["SMC"], "00.04.06.00");
    assert_eq!(f["stacks"]["hygon"]["tool_version"], "1.19.0");
    let p = &f["processes"][0];
    assert_eq!(p["vram_mib"], 16384.);
    assert!(p["allocations"][0]["vram_mib"].is_null());
    assert!(p["allocations"][1]["vram_mib"].is_null());
    assert_eq!(f["processes"][1]["allocations"][0]["vram_mib"], 2048.);
    let f = json(&["--replay", "tests/fixtures/hygon.txt", "-d", "HY:0"]);
    let p = &f["processes"][0];
    assert!(p["vram_mib"].is_null());
    assert_eq!(p["all_cards_mib"], 16384.);
}
#[test]
fn ascend_chip_identity() {
    let f = json(&["--replay", "tests/fixtures/ascend.txt"]);
    assert_eq!(f["devices"][0]["id"], "NP:2.0");
    assert_eq!(f["devices"][1]["id"], "NP:2.1");
    assert!(f["devices"][1]["power_w"].is_null());
    assert_eq!(f["devices"][2]["vram_total_mib"], 21527.);
    assert_eq!(f["processes"][0]["vram_mib"], 11234.);
    let single = json(&["--replay", "tests/fixtures/ascend.txt", "-d", "NP:2.0"]);
    assert_eq!(single["processes"][0]["vram_mib"], 3122.);
    assert!(!single.to_string().contains("hidden"));
}
#[test]
fn nvidia_compatibility_is_not_toolkit() {
    let f = json(&["--replay", "tests/fixtures/nvidia.txt"]);
    assert_eq!(f["devices"][0]["pci_bus"], "0000:81:00.0");
    assert_eq!(f["devices"][1]["util_pct"], 92.);
    assert_eq!(f["stacks"]["nvidia"]["cuda_max"], "12.8");
    assert_eq!(f["stacks"]["nvidia"]["toolkit"], "");
    assert_eq!(f["processes"][0]["vram_mib"], 92800.);
}
#[test]
fn go_snapshot_compatibility_and_privacy() {
    let f = json(&["--replay", "tests/fixtures/hcutop.json"]);
    assert_eq!(f["mode"], "replay");
    assert_eq!(f["host"]["kernel"], "5.10.0-test");
    assert_eq!(f["stacks"]["hygon"]["toolkit"], "25.04.2");
    assert_eq!(f["processes"][0]["allocations"][1]["device"], "HY:3");
    assert_eq!(f["processes"][0]["vram_mib"], 50176.);
    assert!(!f.to_string().contains("hidden"));
}
#[test]
fn redirected_text_and_metrics() {
    let plain = ok(&[
        "--demo",
        "--lang",
        "en",
        "--devices",
        "HY:0-1",
        "--pid",
        "24816",
    ]);
    for required in [
        "Kernel", "hy-smi", "DTK", "Driver", "BW101", "PID MiB", "CARD%", "46080", "48640",
    ] {
        assert!(plain.contains(required), "{required}")
    }
    assert_eq!(plain.matches("24816").count(), 2);
    let prom = ok(&["--prometheus", "--replay", "tests/fixtures/ascend.txt"]);
    assert_eq!(prom.matches("xxtop_power_watts{").count(), 2);
    assert!(prom.contains("device=\"NP:2.1\""));
    assert!(!prom.contains("244001"));
}

#[test]
fn single_vendor_demo_is_one_eight_device_node() {
    for (v, prefix) in [
        ("hygon", "HY:"),
        ("huawei", "NP:"),
        ("nvidia", "NV:"),
        ("amd", "AMD:"),
    ] {
        let f = json(&["--demo", "--vendor", v]);
        assert_eq!(f["stacks"].as_object().unwrap().len(), 1);
        let cards = f["devices"].as_array().unwrap();
        assert_eq!(cards.len(), 8);
        for d in cards {
            let id = d["id"].as_str().unwrap();
            assert!(id.starts_with(prefix));
            let used: f64 = f["processes"]
                .as_array()
                .unwrap()
                .iter()
                .flat_map(|p| p["allocations"].as_array().unwrap())
                .filter(|a| a["device"] == id)
                .map(|a| a["vram_mib"].as_f64().unwrap())
                .sum();
            assert!(used <= d["vram_used_mib"].as_f64().unwrap());
            assert!(d["vram_used_mib"].as_f64().unwrap() <= d["vram_total_mib"].as_f64().unwrap());
        }
    }
}

#[test]
fn apple_demo_is_explicit_and_shared() {
    let f = json(&["--demo", "--vendor", "apple"]);
    assert_eq!(f["mode"], "demo");
    assert_eq!(f["devices"].as_array().unwrap().len(), 1);
    assert_eq!(f["devices"][0]["id"], "AP:0");
    assert_eq!(f["devices"][0]["memory_scope"], "unified_system");
    assert_eq!(f["devices"][0]["vram_total_mib"], 16384.);
    assert_eq!(f["devices"][0]["temp_c"], Value::Null);
    assert!(f["processes"].as_array().unwrap().is_empty());
    assert!(
        ok(&[
            "--demo",
            "--vendor",
            "apple",
            "--devices",
            "AP:0",
            "--lang",
            "en"
        ])
        .contains("shared physical RAM")
    );
}
