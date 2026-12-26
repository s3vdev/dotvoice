use super::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::{
    Mutex as Lock,
    atomic::{AtomicBool, Ordering},
};
#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Options {
    pub enabled: bool,
    pub sensitivity: u8,
    pub aliases: Vec<(String, String)>,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            enabled: true,
            sensitivity: 5,
            aliases: vec![],
        }
    }
}
#[derive(Default)]
struct Log {
    total: u32,
    hits: u32,
    rows: std::collections::VecDeque<Value>,
}
pub(crate) struct Panel {
    pub options: Lock<Options>,
    stats: Lock<Log>,
    pub listening: AtomicBool,
}
impl Panel {
    pub fn load(state: &crate::state::StateDir) -> Self {
        Self {
            options: Lock::new(state.load("vosk.json")),
            stats: Lock::default(),
            listening: AtomicBool::new(false),
        }
    }
    pub fn record(&self, label: &str, ok: bool, local: bool) {
        let mut stats = self.stats.lock().unwrap();
        stats.total += 1;
        if local {
            stats.hits += 1
        }
        stats.rows.push_front(
            json!({"at":jiff::Timestamp::now().as_second(),"label":label,"ok":ok,"local":local}),
        );
        stats.rows.truncate(10);
    }
    pub fn status(&self, rt: &Runtime) -> Value {
        let options = self.options.lock().unwrap().clone();
        let stats = self.stats.lock().unwrap();
        let (status, rss) = match WORKER.try_lock() {
            Ok(mut guard) => {
                let pid = guard.as_mut().and_then(|c| c.id());
                let kb = pid
                    .and_then(|pid| std::fs::read_to_string(format!("/proc/{pid}/status")).ok())
                    .and_then(|s| {
                        s.lines()
                            .find(|l| l.starts_with("VmRSS:"))?
                            .split_whitespace()
                            .nth(1)?
                            .parse::<u64>()
                            .ok()
                    });
                (if kb.is_some() { "ready" } else { "inactive" }, kb)
            }
            Err(_) => (
                if self.listening.load(Ordering::Relaxed) {
                    "listening"
                } else {
                    "loading"
                },
                None,
            ),
        };
        json!({"options":options,"status":status,"rss_kb":rss,"total":stats.total,"hits":stats.hits,"rows":stats.rows,
           "installed":Path::new(EXE).is_file(),"allowed":rt.cfg.assistant.local_commands && rt.lang2()=="de",
           "stations":rt.media.stations().iter().map(|s|&s.name).collect::<Vec<_>>()})
    }
}
pub async fn update(rt: &Runtime, mut opts: Options) -> Result<(), &'static str> {
    if !(1..=10).contains(&opts.sensitivity) || opts.aliases.len() > 32 {
        return Err("1–10 · max. 32");
    }
    let stations = rt.media.stations();
    let mut keys = std::collections::HashSet::new();
    for (name, target) in &mut opts.aliases {
        *name = commands::clean(name);
        if name.len() < 3
            || name.len() > 60
            || target.len() > 90
            || !keys.insert(name.clone())
            || commands::action(target, &stations, Some("")).is_none()
        {
            return Err("Ungültiges Kommando oder doppelter Alias");
        }
    }
    let on = opts.enabled;
    {
        let mut options = rt.vosk.options.lock().unwrap();
        *options = opts;
        rt.state.save("vosk.json", &*options);
    }
    if on {
        warm(rt)
    } else {
        let mut slot = WORKER.lock().await;
        if !rt.vosk.options.lock().unwrap().enabled {
            slot.take();
        }
    }
    Ok(())
}
