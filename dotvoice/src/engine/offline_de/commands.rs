use crate::{
    config::Station as RadioStation,
    intents::{Intent, MusicAction},
    media::SoundKind,
};

#[derive(Debug, Clone)]
pub(super) enum Action {
    Station(usize),
    Night(bool),
    Local(Intent),
}
impl Action {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Station(_) => "radio",
            Self::Night(_) => "night",
            Self::Local(Intent::Music(_)) => "stop",
            Self::Local(Intent::Volume(_)) => "volume",
            Self::Local(Intent::SetTimer { .. }) => "timer",
            Self::Local(Intent::SetAlarm { .. }) => "alarm",
            _ => "sleep",
        }
    }
}

fn number(n: usize) -> String {
    let names = [
        "null",
        "eins",
        "zwei",
        "drei",
        "vier",
        "fünf",
        "sechs",
        "sieben",
        "acht",
        "neun",
        "zehn",
        "elf",
        "zwölf",
        "dreizehn",
        "vierzehn",
        "fünfzehn",
        "sechzehn",
        "siebzehn",
        "achtzehn",
        "neunzehn",
    ];
    if n < 20 {
        return names[n].into();
    }
    if n >= 100 {
        return n.to_string();
    }
    let tens = [
        "", "", "zwanzig", "dreißig", "vierzig", "fünfzig", "sechzig", "siebzig", "achtzig",
        "neunzig",
    ][n / 10];
    match n % 10 {
        0 => tens.into(),
        1 => format!("einund{tens}"),
        u => format!("{}und{tens}", names[u]),
    }
}
fn numeric(t: &str) -> Option<usize> {
    t.parse()
        .ok()
        .or_else(|| (0..100).find(|n| number(*n) == t))
}
pub(super) fn clean(t: &str) -> String {
    crate::media::norm(t)
        .replace("1live", "eins live")
        .split_whitespace()
        .map(|w| w.parse::<usize>().map(number).unwrap_or_else(|_| w.into()))
        .collect::<Vec<_>>()
        .join(" ")
}
const BASE: &str = "[unk]|bitte|spiel radio|spiele radio berg|mach das radio an|schalte radio ein|radio einschalten|schalte auf wdr zwei|wechsel zu wdr vier|wechsle auf wdr fünf|eins live|radio aus|radio aus|radio ausschalten|radio abstellen|mach das radio aus|schalte das radio aus|mach radio aus|mach die musik aus|musik aus|musik stoppen|radio stoppen|radio stopp|stopp|stop|stoppe das radio|beende die wiedergabe|wiedergabe stoppen|ausschalten|nächster sender|vorheriger sender|sender weiter|sender zurück|spiel sender nummer eins|mach etwas leiser|mach etwas lauter|lautstärke auf fünf|stell einen timer auf zehn minuten|stelle einen timer auf eine minute|timer für drei minuten|timer auf fünf sekunden|eine stunde|zwei stunden|wecker auf sieben uhr|wecke mich um acht uhr dreißig|stell einen wecker auf sechs uhr|nachtmodus an|nachtmodus aus|nachtmodus einschalten|nachtmodus ausschalten|spiel regen|meeresrauschen|weißes rauschen|rosa rauschen|braunes rauschen|einschlafmusik|einschlafgeräusche|wie ist das wetter|wer ist|was ist|warum|nicht|kein|keine";
pub(super) fn grammar(stations: &[RadioStation], aliases: &[(String, String)]) -> Vec<u8> {
    let mut list: Vec<String> = BASE.split('|').map(str::to_string).collect();
    list.extend(aliases.iter().map(|(phrase, _)| phrase.clone()));
    for i in 0..60 {
        list.push(number(i));
    }
    for st in stations.iter().take(100) {
        for name in std::iter::once(&st.name).chain(st.aliases.iter().take(3)) {
            let name = clean(name);
            if !name.is_empty() && name.len() <= 65 {
                list.push(format!("spiel {name}"));
            }
        }
    }
    serde_json::to_vec(&list).unwrap()
}

fn station_index(q: &str, stations: &[RadioStation]) -> Option<usize> {
    let plain = q.strip_prefix("radio ").unwrap_or(q);
    stations.iter().position(|s| {
        std::iter::once(&s.name).chain(&s.aliases).any(|n| {
            let name = clean(n);
            name == q || name == plain || name.strip_prefix("radio ") == Some(plain)
        })
    })
}

pub(super) fn action(text: &str, stations: &[RadioStation], now: Option<&str>) -> Option<Action> {
    use Action::*;
    let text = clean(text);
    let t = text.strip_prefix("bitte ").unwrap_or(&text);
    let t = t.strip_suffix(" bitte").unwrap_or(t);
    let stop = || Some(Local(Intent::Music(MusicAction::Stop)));
    match t {
        "radio aus"
        | "das radio aus"
        | "radio ausschalten"
        | "radio abstellen"
        | "radio stoppen"
        | "radio stopp"
        | "stop radio"
        | "stopp radio"
        | "stoppe das radio"
        | "mach das radio aus"
        | "schalte das radio aus"
        | "schalte radio aus"
        | "mach radio aus"
        | "mach die musik aus"
        | "musik aus"
        | "musik stoppen"
        | "beende die wiedergabe"
        | "wiedergabe stoppen" => return stop(),
        "stop" | "stopp" | "ausschalten" | "mach aus" if now.is_some() => return stop(),
        "nächster sender" | "sender weiter" | "vorheriger sender" | "sender zurück" => {
            let current = stations
                .iter()
                .position(|s| Some(s.name.as_str()) == now)
                .unwrap_or(0);
            let n = stations.len();
            if n == 0 {
                return None;
            }
            return Some(Station(
                (current
                    + if matches!(t, "sender zurück" | "vorheriger sender") {
                        n - 1
                    } else {
                        1
                    })
                    % n,
            ));
        }
        "nachtmodus an" | "nachtmodus einschalten" => return Some(Night(true)),
        "nachtmodus aus" | "nachtmodus ausschalten" => return Some(Night(false)),
        "radio an" | "radio einschalten" | "spiel radio" | "spiele radio" | "mach das radio an"
        | "schalte radio ein" => return (!stations.is_empty()).then_some(Station(0)),
        _ => {}
    }
    if let Some(time) = [
        "wecker auf ",
        "wecke mich um ",
        "stell einen wecker auf ",
        "stelle einen wecker auf ",
    ]
    .iter()
    .find_map(|p| t.strip_prefix(*p))
    {
        let (h, m) = time.split_once(" uhr").unwrap_or((time, ""));
        let hour = numeric(h)?;
        let minute = if m.is_empty() { 0 } else { numeric(m.trim())? };
        return (hour < 24 && minute < 60).then_some(Local(Intent::SetAlarm {
            hour: hour as u8,
            minute: minute as u8,
            daily: false,
        }));
    }
    let q = [
        "spiel ",
        "spiele ",
        "schalte auf ",
        "wechsle auf ",
        "wechsel zu ",
    ]
    .iter()
    .find_map(|p| t.strip_prefix(*p))
    .or_else(|| t.strip_prefix("mach ")?.strip_suffix(" an"))
    .or_else(|| t.strip_prefix("schalte ")?.strip_suffix(" ein"))
    .unwrap_or(t);
    if let Some(n) = q
        .strip_prefix("sender nummer ")
        .or_else(|| q.strip_prefix("sender "))
    {
        let index = numeric(n)?.checked_sub(1)?;
        return (index < stations.len()).then_some(Station(index));
    }
    let sound = match q {
        "regen" | "einschlafmusik" | "einschlafgeräusche" => Some(SoundKind::Rain),
        "meeresrauschen" => Some(SoundKind::Ocean),
        "weißes rauschen" => Some(SoundKind::White),
        "rosa rauschen" => Some(SoundKind::Pink),
        "braunes rauschen" => Some(SoundKind::Brown),
        _ => None,
    };
    if let Some(kind) = sound {
        return Some(Local(Intent::PlaySound {
            kind,
            minutes: None,
        }));
    }
    if let Some(i) = station_index(q, stations) {
        return Some(Station(i));
    }
    let numeric_text = t
        .split_whitespace()
        .map(|w| {
            numeric(w)
                .map(|x| x.to_string())
                .unwrap_or_else(|| w.to_string())
        })
        .collect::<Vec<_>>()
        .join(" ");
    match crate::intents::german_command(&numeric_text)? {
        cmd @ (Intent::SetTimer { .. } | Intent::Volume(_)) => Some(Local(cmd)),
        _ => None,
    }
}

#[test]
fn offline_de_commands() {
    let list:Vec<_>=(1..=35).map(|i|RadioStation{name:format!("Kanal {i}"),url:String::new(),aliases:vec![],tags:vec![]}).collect();
    let parse=|s: &str| action(s,&list,Some("Kanal 35"));
    for i in 1..=35 {
        assert!(matches!(parse(&format!("Sender Nummer {}",number(i))),Some(Action::Station(j)) if j==i-1));
    }
    assert!(matches!(parse("Nächster Sender"),Some(Action::Station(0))));
    assert!(matches!(parse("vorheriger Sender"),Some(Action::Station(33))));
    assert!(matches!(parse("Wecke mich um sieben Uhr dreißig"),Some(Action::Local(Intent::SetAlarm{hour:7,minute:30,..}))));
    assert!(matches!(parse("Wecker auf sieben Uhr"),Some(Action::Local(Intent::SetAlarm{hour:7,minute:0,..}))));
    assert!(matches!(parse("Nachtmodus aus"),Some(Action::Night(false))));
    assert!(matches!(parse("Spiel Regen"),Some(Action::Local(Intent::PlaySound{..}))));
    assert!(matches!(parse("Timer auf fünf Minuten"),Some(Action::Local(Intent::SetTimer{secs:300,..}))));
    for phrase in ["wie spät ist es","wecker auf fünfundzwanzig uhr","radio nicht aus","sender null"] {
        assert!(parse(phrase).is_none());
    }
}
