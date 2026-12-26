//! Optional, on-device first-turn commands. Audio stays in RAM and is replayed
//! to the normal engine on a miss, including a failed or unavailable recognizer.
mod commands;
mod panel;
use super::{CallParams, EngineIo};
use crate::{
    intents::{Intent, MusicAction},
    proto::ServerMsg,
    runtime::Runtime,
};
use commands::Action;
pub(crate) use panel::{Options, Panel, update};
use std::{io, path::Path, process::Stdio, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::{Child, Command},
    sync::{Mutex, mpsc},
    time::timeout,
};

const DIR: &str = "/data/local/dotvoice-de-v1";
const EXE: &str = "/data/local/dotvoice-de-v1/worker2";
static WORKER: Mutex<Option<Child>> = Mutex::const_new(None);

fn enabled(rt: &Runtime) -> bool {
    rt.vosk.options.lock().unwrap().enabled
        && rt.cfg.assistant.local_commands
        && rt.lang2() == "de"
        && Path::new(EXE).is_file()
}

pub fn warm(rt: &Runtime) {
    if !enabled(rt) {
        return;
    }
    tokio::spawn(async {
        let mut slot = WORKER.lock().await;
        if slot.is_some() {
            return;
        }
        let start = async {
            let mut child = Command::new(EXE)
                .current_dir(DIR)
                .env_clear()
                .env("LD_LIBRARY_PATH", DIR)
                .kill_on_drop(true)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()?;
            if child.stdout.as_mut().unwrap().read_u32_le().await? != 2 {
                return Err(io::Error::other("unexpected recognizer header"));
            }
            Ok(child)
        };
        match timeout(Duration::from_secs(20), start).await {
            Ok(Ok(child)) => {
                *slot = Some(child);
                tracing::info!("offline-de: ready");
            }
            _ => tracing::warn!("offline-de: unavailable"),
        }
    });
}

fn transcript(bytes: &[u8], playing: bool) -> Option<String> {
    let v: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let text = v["text"].as_str()?;
    let words = v["result"].as_array()?;
    if words.is_empty() || words.len() > 14 {
        return None;
    }
    // Wake-word trimming can remove "Radio" in a continuous "Jarvis Radio aus".
    // Only accept the isolated tail during playback with a strong hypothesis.
    if text == "aus" && playing && words.len()==1 && words[0]["conf"].as_f64().unwrap_or(0.0)>=0.95 {
        return Some("radio aus".into());
    }
    let short = playing
        && matches!(
            text,
            "radio aus"
                | "musik aus"
                | "radio stopp"
                | "radio ausschalten"
                | "mach das radio aus"
                | "schalte das radio aus"
                | "stoppe das radio"
                | "radio stoppen"
        );
    if text.contains('[')
        || words
            .iter()
            .filter(|w| w["word"] != "[unk]")
            .any(|w| w["conf"].as_f64().unwrap_or(0.0) < if short { 0.45 } else { 0.72 })
    {
        return None;
    }
    Some(text.to_owned())
}

async fn send(child: &mut Child, bytes: &[u8]) -> io::Result<()> {
    let input = child.stdin.as_mut().unwrap();
    input.write_u32_le(bytes.len() as u32).await?;
    input.write_all(bytes).await
}

async fn stream(
    child: &mut Child,
    io: &mut EngineIo,
    pcm: &mut Vec<i16>,
    silence: usize,
    threshold: f32,
    grammar: &[u8],
    playing: bool,
) -> io::Result<Option<String>> {
    if grammar.len() > 65536 {
        return Err(io::Error::other("grammar too large"));
    }
    send(child, grammar).await?;
    let mut speech = 0;
    let mut quiet = 0;
    let mut complete = false;
    while let Some(frame) = io.mic_rx.recv().await {
        pcm.extend_from_slice(&frame);
        for part in frame.chunks(320) {
            if crate::dsp::rms(part) >= threshold {
                speech += part.len();
                quiet = 0;
            } else {
                quiet += part.len();
            }
        }
        for part in frame.chunks(4096) {
            send(child, &crate::proto::pcm_to_le(part)).await?;
        }
        if speech >= 960 && quiet >= silence {
            complete = true;
            break;
        }
        if pcm.len() >= 16000 * 6 {
            break;
        }
    }
    send(child, &[]).await?;
    let output = child.stdout.as_mut().unwrap();
    let n = output.read_u32_le().await?;
    if n > 16384 {
        return Err(io::Error::other("oversize recognizer reply"));
    }
    let mut bytes = vec![0; n as usize];
    output.read_exact(&mut bytes).await?;
    if !complete {
        // Only permit an explicit stop when radio bleed hid the final pause.
        return Ok(transcript(&bytes, playing).filter(|s| {
            playing
                && matches!(
                    s.as_str(),
                    "radio aus" | "musik aus" | "radio stopp" | "radio ausschalten"
                )
        }));
    }
    Ok(transcript(&bytes, playing))
}

fn replay(io: &mut EngineIo, pcm: Vec<i16>) {
    if pcm.is_empty() {
        return;
    }
    let (tx, rx) = mpsc::channel(320);
    let mut live = std::mem::replace(&mut io.mic_rx, rx);
    tokio::spawn(async move {
        for frame in pcm.chunks(1600) {
            if tx.send(frame.to_vec()).await.is_err() {
                return;
            }
        }
        while let Some(frame) = live.recv().await {
            if tx.send(frame).await.is_err() {
                break;
            }
        }
    });
}

async fn execute(params: &CallParams, action: Action, stations: &[crate::config::Station]) -> bool {
    let rt = &params.rt;
    let id = &params.device_id;
    match action {
        Action::Station(i) if rt.cfg.media.enabled => {
            let Some(station) = stations.get(i) else {
                return false;
            };
            matches!(
                timeout(
                    Duration::from_secs(6),
                    rt.media.play_station(station, id, None)
                )
                .await,
                Ok(Ok(_))
            )
        }
        Action::Night(on) => {
            rt.manual_night(on);
            true
        }
        Action::Local(Intent::Music(MusicAction::Stop)) => rt.media.stop(id),
        Action::Local(Intent::PlaySound { kind, minutes }) if rt.cfg.media.enabled => {
            rt.media.play_sound(kind, minutes, id, true).is_ok()
        }
        Action::Local(
            cmd @ (Intent::Volume(_) | Intent::SetTimer { .. } | Intent::SetAlarm { .. }),
        ) => {
            crate::tools::Toolbox::new(Arc::clone(rt), id, false)
                .run(cmd, "en")
                .await;
            true
        }
        _ => false,
    }
}
struct Listening<'a>(&'a std::sync::atomic::AtomicBool);
impl Drop for Listening<'_> {
    fn drop(&mut self) {
        self.0.store(false, std::sync::atomic::Ordering::Relaxed);
    }
}
pub async fn handle(params: &CallParams, io: &mut EngineIo) -> bool {
    let rt = &params.rt;
    if !enabled(rt) || !matches!(params.trigger.as_str(), "wake" | "button") {
        return false;
    }
    let Ok(mut slot) = WORKER.try_lock() else {
        return false;
    };
    let Some(mut child) = slot.take() else {
        drop(slot);
        warm(rt);
        return false;
    };
    let mut stop = io.stop_rx.clone();
    if *stop.borrow() {
        *slot = Some(child);
        return true;
    }
    let opts = rt.vosk.options.lock().unwrap().clone();
    let stations = rt.media.stations();
    let now = rt.media.now();
    let grammar = commands::grammar(&stations, &opts.aliases);
    let threshold = 0.005 * 1.18_f32.powi(5 - opts.sensitivity as i32);
    let silence = rt.cfg.pipeline.silence_ms.clamp(250, 1500) as usize * 16;
    let mut audio = Vec::new();
    let listening = Listening(&rt.vosk.listening);
    listening
        .0
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let decoded = tokio::select! {
        _=stop.changed()=>{drop(slot);warm(rt);return true;}
        r=timeout(Duration::from_secs(8),stream(&mut child,io,&mut audio,silence,threshold,&grammar,now.is_some()))=>r,
    };
    drop(listening);
    let text = match decoded {
        Ok(Ok(text)) => {
            *slot = Some(child);
            text
        }
        _ => {
            tracing::warn!("offline-de: recognizer failed");
            None
        }
    };
    let failed = slot.is_none();
    drop(slot);
    if failed {
        warm(rt);
    }
    if *stop.borrow() {
        return true;
    }
    let action = text.as_ref().and_then(|s| {
        let name = commands::clean(s);
        let target = opts
            .aliases
            .iter()
            .find(|(k, _)| k == &name)
            .map(|(_, v)| v)
            .unwrap_or(&name);
        commands::action(target, &stations, now.as_ref().map(|n| n.title.as_str()))
    });
    if let Some(cmd) = action.filter(|_| enabled(rt)) {
        let label = cmd.label();
        let ok = tokio::select! {
            _=stop.changed()=>return true,
            res=execute(params,cmd,&stations)=>res,
        };
        rt.vosk.record(label, ok, true);
        tracing::info!(ok, label, "offline-de: command");
        let tone = crate::dsp::tone(if ok { 740.0 } else { 280.0 }, 100, 48000, 0.045);
        let _ = io.spk_tx.send(tone).await;
        let _ = io
            .evt_tx
            .send(ServerMsg::End {
                reason: "local_command".into(),
            })
            .await;
        return true;
    }
    rt.vosk.record(
        if failed {
            "error"
        } else if text.is_some() {
            "unknown"
        } else {
            "uncertain"
        },
        false,
        false,
    );
    tracing::info!("offline-de: fallback");
    replay(io, audio);
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offline_de_rejects_uncertain_and_unrelated_speech() {
        let stations = [crate::config::Station { name:"Radio Berg".into(), url:String::new(), aliases:vec![], tags:vec![] }];
        for (text, conf, accepted) in [
            ("radio aus", 0.62, true),
            ("aus", 0.96, true),
            ("aus", 0.80, false),
            ("mach das radio aus", 0.99, true),
            ("radio nicht ausschalten", 0.99, false),
            ("spiel radio berg", 0.98, true),
            ("radio aus", 0.4, false),
            ("[unk] radio aus", 1.0, false),
            ("wdr das wdr", 1.0, false),
        ] {
            let v = serde_json::json!({"text": text, "result":[{"conf":conf}]});
            assert_eq!(
                transcript(v.to_string().as_bytes(), true)
                    .and_then(|t| commands::action(&t, &stations, Some("Radio Berg")))
                    .is_some(),
                accepted
            );
        }
    }

    #[tokio::test]
    async fn offline_de_replays_before_live_audio() {
        let (mut io, ch) = super::super::channels();
        ch.mic_tx.send(vec![321; 320]).await.unwrap();
        ch.mic_tx.send(vec![0; 640]).await.unwrap();
        let mut pcm = vec![];
        ch.mic_tx.send(vec![1200; 1920]).await.unwrap();
        ch.mic_tx.send(vec![0; 4000]).await.unwrap();
        for _ in 0..4 {
            pcm.extend(io.mic_rx.recv().await.unwrap());
        }
        let mut expected = pcm.clone();
        replay(&mut io, pcm);
        ch.mic_tx.send(vec![7]).await.unwrap();
        expected.push(7);
        drop(ch);
        let mut got = vec![];
        while let Some(frame) = io.mic_rx.recv().await {
            got.extend(frame);
        }
        assert_eq!(got, expected);
    }
}
