use crate::{
    cli::{Layout, Options, Sort, matches_search},
    model::*,
};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, VecDeque},
    time::Duration,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Overview,
    History,
    Tree,
    Users,
    System,
}
impl View {
    pub const ALL: [Self; 5] = [
        Self::Overview,
        Self::History,
        Self::Tree,
        Self::Users,
        Self::System,
    ];
    pub fn title(self, zh: bool) -> &'static str {
        let (cn, en) = match self {
            Self::Overview => ("总览", "Overview"),
            Self::History => ("趋势", "History"),
            Self::Tree => ("进程树", "Tree"),
            Self::Users => ("用户", "Users"),
            Self::System => ("系统", "System"),
        };
        if zh { cn } else { en }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Overlay {
    #[default]
    None,
    Help,
    Job,
    Card,
}
#[derive(Clone, Copy, Debug)]
pub enum Hit {
    Tab(View),
    Device(usize),
    Row(usize),
    Sort(Sort),
    User(usize),
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Row {
    pub pid: usize,
    pub allocation: usize,
    pub device: Option<usize>,
    pub depth: usize,
    pub parent: bool,
}
impl Row {
    pub fn process(self, f: &Frame) -> &Process {
        if self.parent {
            &f.parents[self.pid]
        } else {
            &f.processes[self.pid]
        }
    }
    pub fn alloc(self, f: &Frame) -> Option<&Allocation> {
        (!self.parent).then(|| &f.processes[self.pid].allocations[self.allocation])
    }
    pub fn card(self, f: &Frame) -> Option<&Device> {
        self.device.map(|i| &f.devices[i])
    }
    pub fn id(self, f: &Frame) -> &str {
        self.alloc(f).map_or("", |a| a.device.as_str())
    }
    pub fn memory(self, f: &Frame) -> Metric {
        self.alloc(f)?.vram_mib
    }
    fn key(self, f: &Frame) -> (u32, u64, String) {
        let p = self.process(f);
        (p.pid, p.start_ticks, self.id(f).to_owned())
    }
}
#[derive(Default)]
pub struct UserStats {
    pub name: String,
    pub jobs: usize,
    pub ids: BTreeSet<String>,
    pub vram: Metric,
    pub cpu: Metric,
    pub rss: Metric,
}
#[derive(Clone, Copy, Default)]
pub struct Point {
    pub time_ms: u64,
    pub util: Metric,
    pub vram: Metric,
    pub power: Metric,
    pub temp: Metric,
}
#[derive(Clone, Copy, Default)]
pub struct Summary {
    pub point: Point,
    pub used: Metric,
    pub total: Metric,
    pub active_readings: usize,
}
impl Summary {
    fn from_devices(devices: &[Device], time_ms: u64) -> Self {
        if devices.is_empty() {
            return Self::default();
        }
        // A sum over only the readable cards would understate node usage.
        let used = devices.iter().map(|d| d.vram_used_mib).sum::<Metric>();
        let total = devices.iter().map(|d| d.vram_total_mib).sum::<Metric>();
        let power = devices.iter().map(|d| d.power_w).sum::<Metric>();
        let temp = devices.iter().filter_map(|d| d.temp_c).reduce(f64::max);
        let active_readings = devices.iter().filter(|d| d.util_pct.is_some()).count();
        let util = (active_readings > 0).then(|| {
            devices.iter().filter_map(|d| d.util_pct).sum::<f64>() / active_readings as f64
        });
        let vram = ratio(used, total).or_else(|| {
            if devices.len() == 1 {
                devices[0].vram_pct
            } else {
                None
            }
        });
        Self {
            point: Point {
                time_ms,
                util,
                vram,
                power,
                temp,
            },
            used,
            total,
            active_readings,
        }
    }
}

pub type Trace = VecDeque<Point>;
pub const HISTORY: usize = 300;
fn push_point(trace: &mut Trace, point: Point) {
    if trace.len() == HISTORY {
        trace.pop_front();
    }
    trace.push_back(point)
}
pub struct App {
    pub frame: Frame,
    pub view: View,
    pub overlay: Overlay,
    pub layout: Layout,
    pub zh: bool,
    pub ascii: bool,
    pub mono: bool,
    pub interval: Duration,
    pub paused: bool,
    pub finished: bool,
    pub stale: Option<String>,
    pub sorting: bool,
    pub sort: Sort,
    pub reverse: bool,
    pub searching: Option<String>,
    pub query: String,
    pub isolate: Option<String>,
    pub user: Option<String>,
    pub marks: BTreeSet<(u32, u64)>,
    pub marked_only: bool,
    pub rows: Vec<Row>,
    pub jobs: usize,
    pub users: Vec<UserStats>,
    pub selected_user: usize,
    pub card_focus: bool,
    pub selected_card: usize,
    pub selected: usize,
    pub cmd_offset: usize,
    pub scroll: usize,
    pub page: usize,
    pub max_scroll: usize,
    pub card_page: usize,
    pub hits: Vec<(usize, usize, usize, Hit)>,
    pub history: HashMap<String, Trace>,
    pub summary: Summary,
    pub overall: Trace,
}
impl App {
    pub fn new(o: &Options) -> Self {
        Self {
            frame: Frame::default(),
            view: View::Overview,
            overlay: Overlay::None,
            layout: o.layout,
            zh: o.zh(),
            ascii: o.ascii,
            mono: o.no_color || std::env::var_os("NO_COLOR").is_some_and(|s| !s.is_empty()),
            interval: o.interval,
            paused: false,
            finished: false,
            stale: None,
            sorting: false,
            sort: o.sort,
            reverse: o.reverse,
            searching: None,
            query: String::new(),
            isolate: None,
            user: None,
            marks: BTreeSet::new(),
            marked_only: false,
            rows: Vec::new(),
            jobs: 0,
            users: Vec::new(),
            selected_user: 0,
            card_focus: o.no_processes,
            selected_card: 0,
            selected: 0,
            cmd_offset: 0,
            scroll: 0,
            page: 8,
            max_scroll: 0,
            card_page: 8,
            hits: Vec::new(),
            history: HashMap::new(),
            summary: Summary::default(),
            overall: Trace::default(),
        }
    }
    pub fn tr<'a>(&self, zh: &'a str, en: &'a str) -> &'a str {
        if self.zh { zh } else { en }
    }
    pub fn row(&self) -> Option<Row> {
        self.rows.get(self.selected).copied()
    }
    pub fn card_index(&self) -> usize {
        if self.card_focus || self.view == View::History {
            self.selected_card
        } else {
            self.row()
                .and_then(|r| r.device)
                .unwrap_or(self.selected_card)
        }
    }
    pub fn card(&self) -> Option<&Device> {
        if self.view != View::History
            && !self.card_focus
            && let Some(row) = self.row()
        {
            return row.card(&self.frame);
        }
        self.frame.devices.get(self.selected_card)
    }
    pub fn marked(&self, p: &Process) -> bool {
        self.marks.contains(&p.key())
    }
    pub fn load_demo_history(&mut self, opts: &Options) {
        let now = now_ms();
        for (index, mut f) in crate::demo::past(HISTORY - 1, opts.demo_node()).enumerate() {
            f.devices.retain(|d| {
                opts.allowed(d.vendor)
                    && (opts.devices.is_empty() || opts.devices.iter().any(|s| s.matches(d)))
            });
            let elapsed = (HISTORY - 1 - index) as u64 * opts.interval.as_millis() as u64;
            self.record(&f.devices, now.saturating_sub(elapsed));
        }
    }
    fn record(&mut self, devices: &[Device], time_ms: u64) {
        // A change in visible devices changes the denominator of the node's
        // curves. Keep individual card traces for the cards that remain.
        let current: BTreeSet<_> = devices.iter().map(Device::identity).collect();
        if self.history.len() != current.len()
            || self.history.keys().any(|key| !current.contains(key))
        {
            self.overall.clear();
            self.history.retain(|key, _| current.contains(key));
        }
        self.summary = Summary::from_devices(devices, time_ms);
        push_point(&mut self.overall, self.summary.point);
        for d in devices {
            let trace = self.history.entry(d.identity()).or_default();
            push_point(
                trace,
                Point {
                    time_ms,
                    util: d.util_pct,
                    vram: d
                        .vram_pct
                        .or_else(|| ratio(d.vram_used_mib, d.vram_total_mib)),
                    power: d.power_w,
                    temp: d.temp_c,
                },
            );
        }
    }
    pub fn accept(&mut self, f: Frame) {
        let selected = self.row().map(|r| r.key(&self.frame));
        let device = self
            .frame
            .devices
            .get(self.selected_card)
            .map(Device::identity);
        let fresh: BTreeSet<_> = f.processes.iter().map(Process::key).collect();
        self.marks.retain(|k| fresh.contains(k));
        if self.marks.is_empty() {
            self.marked_only = false
        }
        self.record(&f.devices, f.time_unix_ms);
        self.stale = None;
        self.selected_card = device
            .and_then(|id| f.devices.iter().position(|d| d.identity() == id))
            .unwrap_or(0);
        if self
            .isolate
            .as_ref()
            .is_some_and(|id| !f.devices.iter().any(|d| &d.id == id))
        {
            self.isolate = None
        }
        self.frame = f;
        self.rebuild();
        if let Some(key) = selected {
            if let Some(i) = self.rows.iter().position(|r| r.key(&self.frame) == key) {
                self.selected = i;
            } else if self.overlay == Overlay::Job {
                self.overlay = Overlay::None;
                self.scroll = 0;
            }
        }
    }
    pub fn switch(&mut self, view: View) {
        self.view = view;
        self.overlay = Overlay::None;
        self.sorting = false;
        self.scroll = 0;
        self.selected = 0;
        self.selected_user = 0;
        self.card_focus = view == View::History;
        self.rebuild();
    }
    pub fn rebuild(&mut self) {
        let f = &self.frame;
        let query = self
            .searching
            .as_ref()
            .unwrap_or(&self.query)
            .to_lowercase();
        let ids: HashMap<_, _> = f
            .devices
            .iter()
            .enumerate()
            .map(|(i, d)| (d.id.as_str(), i))
            .collect();
        let mut users = BTreeMap::<&str, UserStats>::new();
        self.rows.clear();
        self.jobs = 0;
        for (pi, p) in f.processes.iter().enumerate() {
            if self.marked_only && !self.marked(p)
                || self.user.as_ref().is_some_and(|u| u != &p.user)
            {
                continue;
            }
            let all = matches_search(p, &query);
            let from = self.rows.len();
            for (ai, a) in p.allocations.iter().enumerate() {
                if self.isolate.as_ref().is_some_and(|id| id != &a.device) {
                    continue;
                }
                let di = ids.get(a.device.as_str()).copied();
                if !all && !di.is_some_and(|i| f.devices[i].name.to_lowercase().contains(&query)) {
                    continue;
                }
                self.rows.push(Row {
                    pid: pi,
                    allocation: ai,
                    device: di,
                    ..Default::default()
                })
            }
            if self.rows.len() == from {
                continue;
            }
            self.jobs += 1;
            let u = users.entry(&p.user).or_insert_with(|| UserStats {
                name: p.user.clone(),
                vram: Some(0.),
                rss: Some(0.),
                cpu: Some(0.),
                ..Default::default()
            });
            u.jobs += 1;
            for r in &self.rows[from..] {
                u.ids.insert(r.id(f).to_owned());
            }
            let mem = if self.rows.len() - from == p.allocations.len() {
                p.vram_mib
            } else {
                self.rows[from..].iter().map(|r| r.memory(f)).sum()
            };
            let add = |a: Metric, b: Metric| a.zip(b).map(|(x, y)| x + y);
            u.vram = add(u.vram, mem);
            u.rss = add(u.rss, p.rss_mib);
            u.cpu = add(u.cpu, p.cpu_pct);
        }
        let (sort, reverse) = (self.sort, self.reverse);
        self.rows.sort_by(|a, b| {
            let metric = |a: Metric, b: Metric| match (a, b) {
                (Some(x), Some(y)) => {
                    if reverse {
                        x.total_cmp(&y)
                    } else {
                        y.total_cmp(&x)
                    }
                }
                _ => b.is_some().cmp(&a.is_some()),
            };
            let left = a.process(f);
            let right = b.process(f);
            match sort {
                Sort::Device => {
                    metric(a.device.map(|i| -(i as f64)), b.device.map(|i| -(i as f64)))
                }
                Sort::Vram => metric(a.memory(f), b.memory(f)),
                Sort::Util => metric(
                    a.card(f).and_then(|d| d.util_pct),
                    b.card(f).and_then(|d| d.util_pct),
                ),
                _ => sort.cmp(left, right, reverse),
            }
            .then(left.pid.cmp(&right.pid))
            .then(a.device.cmp(&b.device))
        });
        if self.view == View::Tree {
            self.rows = tree(f, &self.rows)
        }
        self.selected = self.selected.min(self.rows.len().saturating_sub(1));
        self.users = users.into_values().collect();
        self.users
            .sort_by(|a, b| b.vram.unwrap_or(-1.).total_cmp(&a.vram.unwrap_or(-1.)));
        self.selected_user = self.selected_user.min(self.users.len().saturating_sub(1));
    }
}
/// Emit each ancestor once even in the presence of orphaned or cyclic replay data.
fn tree(f: &Frame, rows: &[Row]) -> Vec<Row> {
    let parents: HashMap<_, _> = f
        .parents
        .iter()
        .enumerate()
        .map(|(i, p)| {
            (
                p.pid,
                Row {
                    pid: i,
                    parent: true,
                    ..Default::default()
                },
            )
        })
        .collect();
    let mut groups = BTreeMap::<u32, Vec<Row>>::new();
    let mut order = Vec::new();
    for &row in rows {
        let id = row.process(f).pid;
        let group = groups.entry(id).or_default();
        if group.is_empty() {
            order.push(id)
        }
        group.push(row);
    }
    let mut pending = order.clone();
    while let Some(id) = pending.pop() {
        let ppid = groups[&id][0].process(f).ppid;
        if ppid > 0
            && !groups.contains_key(&ppid)
            && let Some(&parent) = parents.get(&ppid)
        {
            groups.insert(ppid, vec![parent]);
            pending.push(ppid);
            order.push(ppid);
        }
    }
    let mut kids = BTreeMap::<u32, Vec<u32>>::new();
    let mut roots = Vec::new();
    for &id in &order {
        let parent = groups[&id][0].process(f).ppid;
        if groups.contains_key(&parent) {
            kids.entry(parent).or_default().push(id)
        } else {
            roots.push(id)
        }
    }
    let mut out = Vec::new();
    for root in roots.into_iter().chain(order) {
        let mut stack = vec![(root, 0)];
        while let Some((id, depth)) = stack.pop() {
            if let Some(mut group) = groups.remove(&id) {
                for row in &mut group {
                    row.depth = depth
                }
                out.extend(group);
                if let Some(children) = kids.remove(&id) {
                    stack.extend(children.into_iter().rev().map(|id| (id, depth + 1)))
                }
            }
        }
    }
    out
}
