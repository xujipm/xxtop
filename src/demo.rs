//! Synthetic fixtures with deliberately different per-card allocations.
use crate::model::*;
pub fn sample(n: u64, node: Option<Vendor>) -> Frame {
    at(n as f64, node)
}
/// Only the interactive demo preloads earlier synthetic observations.
pub fn past(n: usize, node: Option<Vendor>) -> impl Iterator<Item = Frame> {
    (1..=n).rev().map(move |i| {
        let t = i as f64;
        let mut frame = at(-t, node);
        // Synthetic prehistory only. Simulate batches, synchronized
        // checkpoints and successive changes in reserved memory.
        for (index, d) in frame.devices.iter_mut().enumerate() {
            let cycle = (t + index as f64 * 0.6) % 71.;
            let checkpoint = if (9.0..25.).contains(&cycle) {
                ((cycle - 9.) * std::f64::consts::PI / 16.).sin() * 0.71
            } else {
                0.
            };
            let batch = 1. + 0.14 * (t * 0.18).sin() + 0.1 * (t * 0.045).sin();
            d.util_pct = d
                .util_pct
                .map(|u| (u * batch * (1. - checkpoint)).clamp(0., 100.));
            d.temp_c = d.util_pct.map(|u| 32. + 0.45 * u);
            d.power_w = d
                .util_pct
                .zip(d.power_cap_w)
                .map(|(u, w)| w * (0.07 + 0.84 * u / 100.));
            let phase = (t + index as f64 * 2.) % 117.;
            let factor = match phase as usize {
                0..=19 => 1.,
                20..=46 => 0.86,
                47..=58 => 0.62,
                59..=88 => 0.76,
                _ => 0.94,
            };
            d.vram_used_mib = d.vram_used_mib.map(|m| m * factor);
            d.vram_pct = ratio(d.vram_used_mib, d.vram_total_mib);
        }
        frame
    })
}
fn at(t: f64, node: Option<Vendor>) -> Frame {
    if node == Some(Vendor::Apple) {
        return crate::demo::apple_demo(t);
    }
    let mut f = Frame::new("demo");
    let wave =
        |i: usize| (t * 0.47 + i as f64 * 2.8).sin() * 5. + (t * 0.27 + i as f64 * 0.45).cos() * 3.;
    f.host = Host {
        name: "lab-08".into(),
        os: "Rocky Linux 9.5".into(),
        kernel: "5.14.0-503.el9.x86_64".into(),
        cpu_pct: Some(46. + wave(7)),
        ram_used_mib: Some(388000. + t.sin() * 256.),
        ram_total_mib: Some(1048576.),
        swap_used_mib: Some(0.),
        swap_total_mib: Some(8192.),
        load: vec![15.12, 16.83, 14.79],
        uptime_s: Some(435499. + t),
    };
    for (v, driver, kit, tool, source, ids, procs) in [
        (
            Vendor::Hygon,
            "6.3.31-V1.5.3",
            "25.04.2",
            "1.19.0",
            "sysfs",
            "hy-smi",
            "KFD",
        ),
        (
            Vendor::Ascend,
            "25.2.0",
            "8.2.RC1",
            "25.2.0",
            "npu-smi",
            "NPU.Chip",
            "npu-smi",
        ),
        (
            Vendor::Nvidia,
            "570.124.06",
            "12.6",
            "570.124.06",
            "nvidia-smi",
            "index",
            "compute-apps",
        ),
        (Vendor::Amd, "6.12.1", "6.3.3", "", "sysfs", "drm", "KFD"),
    ] {
        let mut stack = Stack {
            driver: driver.into(),
            toolkit: kit.into(),
            tool_version: tool.into(),
            source: source.into(),
            id_space: ids.into(),
            process_source: procs.into(),
            ..Default::default()
        };
        if v == Vendor::Hygon {
            stack.hyhal = "2.3.4".into()
        }
        if v == Vendor::Nvidia {
            stack.cuda_max = "12.8".into()
        }
        if v == Vendor::Ascend {
            stack.firmware = "7.5.0".into()
        }
        f.stacks.insert(v, stack);
    }
    let profiles = [
        (Vendor::Hygon, 0, "BW101", 55296., 65520., 91., 400.),
        (Vendor::Hygon, 1, "BW101", 49664., 65520., 78., 400.),
        (Vendor::Ascend, 0, "Ascend 910B3", 33840., 65536., 62., 350.),
        (Vendor::Ascend, 1, "Ascend 910B3", 23832., 65536., 45., 350.),
        (Vendor::Nvidia, 0, "H100 SXM", 75460., 81559., 96., 700.),
        (Vendor::Nvidia, 1, "H100 SXM", 53152., 81559., 72., 700.),
        (
            Vendor::Amd,
            4,
            "Instinct MI300X",
            82782.,
            196592.,
            48.,
            750.,
        ),
        (Vendor::Amd, 5, "Instinct MI300X", 1570., 196592., 5., 750.),
    ];
    let mut scales = [1.0; 8];
    for (i, &(original, index, _, used, _, util, _)) in profiles.iter().enumerate() {
        let v = node.unwrap_or(original);
        let idx = if node.is_some() { i as u32 } else { index };
        let &(_, _, name, _, total, _, cap) = profiles
            .iter()
            .find(|profile| profile.0 == v)
            .expect("profile for every vendor");
        scales[i] = ((total * 0.95_f64) / used).min(1.);
        let used = used * scales[i];
        let mut d = Device::new(v, idx, (v == Vendor::Ascend).then_some(0));
        d.name = name.into();
        d.pci_bus = format!("0000:{:02x}:00.0", 0x11 + i * 0x10);
        d.vram_used_mib = Some(used + (t * 0.07 + i as f64).sin() * 60.);
        d.vram_total_mib = Some(total);
        let phase = (t + i as f64 * 11.).rem_euclid(53.);
        let checkpoint = if (13.0..21.0).contains(&phase) {
            ((phase - 13.) * std::f64::consts::PI / 8.).sin() * 0.66
        } else {
            0.
        };
        let u = (util * (1. - checkpoint) + wave(i)).clamp(0., 100.);
        d.util_pct = Some(u);
        d.temp_c = Some(32. + 0.45 * u + wave(i + 2) * 0.2);
        d.power_w = Some(cap * (0.07 + 0.84 * u / 100.));
        d.power_cap_w = Some(cap);
        d.health = "OK".into();
        d.runtime_status = "active".into();
        if v != Vendor::Ascend {
            d.sclk_mhz = Some((750. + 11.0 * u).round());
            d.mclk_mhz = Some(1800.);
        }
        if v == Vendor::Hygon {
            d.vbios_version = "6.312.002400Q.984889".into();
            d.firmware.insert("SMC".into(), "00.04.06.00".into());
            d.firmware.insert("MEC".into(), "48".into());
            d.junction_c = d.temp_c.map(|x| x + 7.);
        }
        f.devices.push(d);
    }
    for (pid, ppid, user, name, cpu, rss, secs, alloc) in [
        (
            24816,
            24001,
            "train",
            "sglang::scheduler",
            108.,
            9168.,
            1031.,
            vec![(0, 48640.), (1, 46080.)],
        ),
        (
            25042,
            24001,
            "train",
            "sglang::detoken",
            24.,
            3010.,
            1027.,
            vec![(0, 5120.), (1, 2688.)],
        ),
        (
            31880,
            31500,
            "infer",
            "python3",
            87.2,
            7021.,
            5367.,
            vec![(2, 31680.), (3, 20800.)],
        ),
        (
            52048,
            51928,
            "lab",
            "torchrun",
            182.,
            21374.,
            14776.,
            vec![(4, 68128.), (5, 49856.)],
        ),
        (
            52088,
            52048,
            "lab",
            "torch::worker",
            56.,
            5012.,
            13824.,
            vec![(4, 4096.)],
        ),
        (
            55801,
            55001,
            "data",
            "vllm-engine",
            65.,
            9987.,
            492.,
            vec![(6, 79360.)],
        ),
        (
            56603,
            55001,
            "data",
            "python3",
            9.,
            810.,
            421.,
            vec![(7, 768.)],
        ),
    ] {
        let mut p = Process {
            pid,
            ppid,
            user: user.into(),
            name: name.into(),
            command: format!("{name} --model /models/example --batch-size 8"),
            state: "R".into(),
            start_ticks: pid as u64 * 10,
            cpu_pct: Some((cpu + wave((pid % 17) as usize)).max(0.)),
            rss_mib: Some(rss),
            elapsed_s: Some(secs + t),
            ..Default::default()
        };
        for (index, mem) in alloc {
            let d = &f.devices[index];
            p.add(
                &d.id,
                Some((mem * scales[index]).round()),
                matches!(d.vendor, Vendor::Hygon | Vendor::Amd),
            );
        }
        f.processes.push(p)
    }
    for (pid, user, name) in [
        (1, "root", "systemd"),
        (24001, "train", "sglang"),
        (31500, "infer", "scheduler"),
        (51928, "lab", "train.py"),
        (55001, "data", "worker"),
    ] {
        f.parents.push(Process {
            pid,
            ppid: if pid == 1 { 0 } else { 1 },
            user: user.into(),
            name: name.into(),
            ..Default::default()
        })
    }
    f
}

fn apple_demo(t: f64) -> Frame {
    let mut frame = Frame::new("demo");
    frame.host = Host {
        name: "mac-demo".into(),
        os: "macOS (simulated)".into(),
        ram_total_mib: Some(16384.),
        ram_used_mib: Some(10240.),
        ..Default::default()
    };
    let mut d = Device::new(Vendor::Apple, 0, None);
    d.name = "Apple Silicon (demo)".into();
    d.memory_scope = "unified_system".into();
    d.util_pct = Some(35. + (t * 0.3).sin() * 20.);
    d.vram_used_mib = Some(3072. + (t * 0.1).sin() * 512.);
    d.vram_total_mib = frame.host.ram_total_mib;
    d.vram_pct = ratio(d.vram_used_mib, d.vram_total_mib);
    frame.devices.push(d);
    frame.stacks.insert(
        Vendor::Apple,
        Stack {
            source: "simulated".into(),
            id_space: "AGX".into(),
            process_source: "unavailable".into(),
            ..Default::default()
        },
    );
    frame
}
