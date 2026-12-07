//! Rhythm patterns (change `sound-patterns`, design D2-D4): hits from the raw sound peak,
//! phrases of hits, patterns created only by recording, matching, and the JSON store.
//!
//! Pure logic driven by explicit timestamps (milliseconds since the agent started), so it is
//! unit-tested with synthetic peak sequences; `main.rs` feeds it telemetry and a 100 ms tick.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// A hit starts when the raw peak reaches this (tuned on the hardware, task 4.1)...
pub const HIT_THRESHOLD: f32 = 0.35;
/// ...and the detector re-arms once it falls below this.
pub const HIT_REARM: f32 = HIT_THRESHOLD / 2.0;
/// No new hit within this time of the previous one.
pub const REFRACTORY_MS: u64 = 120;
/// Phrase gap: at least this, or 1.5x the longest gap of any enabled pattern, at most the cap.
pub const PHRASE_GAP_MIN_MS: u64 = 1000;
pub const PHRASE_GAP_MAX_MS: u64 = 3000;
/// Fixed matching tolerance (recording-only patterns, no manual editing) and its floor.
pub const TOLERANCE: f32 = 0.25;
pub const TOLERANCE_MIN_MS: f32 = 60.0;
/// A recording is cancelled if no phrase closes within this time.
pub const RECORD_TIMEOUT_MS: u64 = 15_000;
pub const MIN_HITS: usize = 2;
pub const MAX_HITS: usize = 8;
pub const GAP_RANGE_MS: std::ops::RangeInclusive<u32> = 80..=3000;
pub const NAME_MAX: usize = 40;

// ---- hits ------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    pub t_ms: u64,
    /// Raw peak when the hit was detected.
    pub strength: f32,
}

#[derive(Default)]
pub struct HitDetector {
    in_hit: bool,
    last_hit_ms: Option<u64>,
}

impl HitDetector {
    pub fn feed(&mut self, t_ms: u64, raw: f32) -> Option<Hit> {
        if self.in_hit {
            if raw < HIT_REARM {
                self.in_hit = false;
            }
            return None;
        }
        if raw < HIT_THRESHOLD {
            return None;
        }
        if self.last_hit_ms.is_some_and(|last| t_ms.saturating_sub(last) < REFRACTORY_MS) {
            return None;
        }
        self.in_hit = true;
        self.last_hit_ms = Some(t_ms);
        Some(Hit { t_ms, strength: raw })
    }
}

// ---- phrases ---------------------------------------------------------------------------------

#[derive(Default)]
pub struct PhraseBuilder {
    hits: Vec<u64>,
}

impl PhraseBuilder {
    /// Closes the open phrase if it has been quiet for longer than `gap_ms`; returns its gaps.
    pub fn tick(&mut self, now_ms: u64, gap_ms: u64) -> Option<Vec<u32>> {
        let last = *self.hits.last()?;
        if now_ms.saturating_sub(last) <= gap_ms {
            return None;
        }
        let gaps = self.hits.windows(2).map(|w| (w[1] - w[0]) as u32).collect();
        self.hits.clear();
        Some(gaps)
    }

    /// Adds a hit; if it came after the phrase gap, the previous phrase is closed first.
    pub fn hit(&mut self, t_ms: u64, gap_ms: u64) -> Option<Vec<u32>> {
        let closed = self.tick(t_ms, gap_ms);
        self.hits.push(t_ms);
        closed
    }
}

// ---- patterns and store ------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pattern {
    pub id: u32,
    pub name: String,
    pub enabled: bool,
    pub gaps_ms: Vec<u32>,
    pub tolerance: f32,
    /// The tool action this pattern runs when it fires (change `agent-tools-roku`, design D2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<crate::tools::Connection>,
}

impl Pattern {
    pub fn matches(&self, gaps: &[u32]) -> bool {
        self.gaps_ms.len() == gaps.len()
            && self.gaps_ms.iter().zip(gaps).all(|(&p, &g)| {
                let tol = (self.tolerance * p as f32).max(TOLERANCE_MIN_MS);
                (g as f32 - p as f32).abs() <= tol
            })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Store {
    pub next_id: u32,
    pub patterns: Vec<Pattern>,
}

/// Checks a recorded phrase (its gaps) before it becomes a pattern.
pub fn validate_gaps(gaps: &[u32]) -> Result<(), String> {
    let hits = gaps.len() + 1;
    if hits < MIN_HITS {
        return Err("solo se oyó 1 golpe: toca al menos 2".into());
    }
    if hits > MAX_HITS {
        return Err(format!("se oyeron {hits} golpes: el máximo es {MAX_HITS}"));
    }
    if let Some(g) = gaps.iter().find(|g| !GAP_RANGE_MS.contains(g)) {
        return Err(format!("pausa de {g} ms fuera de rango (80–3000 ms)"));
    }
    Ok(())
}

fn clean_name(name: &str) -> Result<String, String> {
    let n = name.trim();
    if n.is_empty() || n.chars().count() > NAME_MAX {
        return Err(format!("el nombre debe tener de 1 a {NAME_MAX} caracteres"));
    }
    Ok(n.to_string())
}

/// Loads the store; a missing file is an empty list, a broken one is moved to `<file>.bad`.
pub fn load(path: &Path) -> (Store, Option<String>) {
    match std::fs::read_to_string(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Store::default(), None),
        Err(e) => (Store::default(), Some(format!("can't read {}: {e}", path.display()))),
        Ok(text) => match serde_json::from_str::<Store>(&text) {
            Ok(store) => (store, None),
            Err(e) => {
                let bad = bad_path(path);
                let _ = std::fs::rename(path, &bad);
                (Store::default(), Some(format!("{} is not valid ({e}); moved to {}", path.display(), bad.display())))
            }
        },
    }
}

fn bad_path(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(".bad");
    PathBuf::from(s)
}

/// Writes the store atomically (temp file + rename).
pub fn save(path: &Path, store: &Store) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, serde_json::to_string_pretty(store).expect("store serializes"))?;
    std::fs::rename(&tmp, path)
}

// ---- engine --------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum RecState {
    Listening { id: Option<u32> },
    Saved { id: u32, gaps: Vec<u32> },
    Cancelled,
    Rejected { msg: String },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Hit(Hit),
    Phrase(Vec<u32>),
    Fire { id: u32, count: u32 },
    Rec(RecState),
    /// The pattern list changed (send it again).
    Patterns,
}

pub struct Engine {
    detector: HitDetector,
    phrase: PhraseBuilder,
    pub store: Store,
    path: Option<PathBuf>,
    /// Fire count and last fire time (ms since start) per pattern id, since the agent started.
    pub stats: HashMap<u32, (u32, u64)>,
    /// Recording: (pattern to re-record or None for a new one, start time).
    recording: Option<(Option<u32>, u64)>,
}

impl Engine {
    pub fn new(store: Store, path: Option<PathBuf>) -> Self {
        Self { detector: HitDetector::default(), phrase: PhraseBuilder::default(), store, path, stats: HashMap::new(), recording: None }
    }

    /// Phrase gap for the current enabled patterns (design D3).
    pub fn phrase_gap_ms(&self) -> u64 {
        let longest = self.store.patterns.iter().filter(|p| p.enabled).flat_map(|p| p.gaps_ms.iter()).max().copied();
        let want = longest.map_or(0, |g| u64::from(g) * 3 / 2);
        want.clamp(PHRASE_GAP_MIN_MS, PHRASE_GAP_MAX_MS)
    }

    /// One telemetry sample (raw peak 0..1) received at `now_ms`.
    pub fn feed(&mut self, now_ms: u64, raw: f32) -> Vec<Event> {
        let mut events = Vec::new();
        if let Some(hit) = self.detector.feed(now_ms, raw) {
            let gap = self.phrase_gap_ms();
            if let Some(gaps) = self.phrase.hit(now_ms, gap) {
                self.on_phrase(gaps, now_ms, &mut events);
            }
            events.push(Event::Hit(hit));
        }
        events.extend(self.tick(now_ms));
        events
    }

    /// Closes quiet phrases and expires recordings; call it every ~100 ms.
    pub fn tick(&mut self, now_ms: u64) -> Vec<Event> {
        let mut events = Vec::new();
        if let Some(gaps) = self.phrase.tick(now_ms, self.phrase_gap_ms()) {
            self.on_phrase(gaps, now_ms, &mut events);
        }
        if let Some((_, started)) = self.recording
            && now_ms.saturating_sub(started) > RECORD_TIMEOUT_MS
        {
            self.recording = None;
            events.push(Event::Rec(RecState::Cancelled));
        }
        events
    }

    fn on_phrase(&mut self, gaps: Vec<u32>, now_ms: u64, events: &mut Vec<Event>) {
        events.push(Event::Phrase(gaps.clone()));
        if let Some((target, _)) = self.recording.take() {
            events.push(Event::Rec(self.finish_recording(target, gaps)));
            events.push(Event::Patterns);
            return; // no fires while recording
        }
        for p in self.store.patterns.iter().filter(|p| p.enabled && p.matches(&gaps)) {
            let s = self.stats.entry(p.id).or_insert((0, 0));
            s.0 += 1;
            s.1 = now_ms;
            events.push(Event::Fire { id: p.id, count: s.0 });
        }
    }

    fn finish_recording(&mut self, target: Option<u32>, gaps: Vec<u32>) -> RecState {
        if let Err(msg) = validate_gaps(&gaps) {
            return RecState::Rejected { msg };
        }
        let id = match target.and_then(|id| self.store.patterns.iter_mut().find(|p| p.id == id)) {
            Some(p) => {
                p.gaps_ms = gaps.clone();
                p.id
            }
            None => {
                self.store.next_id += 1;
                let id = self.store.next_id;
                self.store.patterns.push(Pattern {
                    id,
                    name: format!("Patrón {id}"),
                    enabled: true,
                    gaps_ms: gaps.clone(),
                    tolerance: TOLERANCE,
                    connection: None,
                });
                id
            }
        };
        self.persist();
        RecState::Saved { id, gaps }
    }

    pub fn is_recording(&self) -> bool {
        self.recording.is_some()
    }

    /// Starts recording a new pattern (`None`) or re-recording `Some(id)`.
    pub fn start_recording(&mut self, id: Option<u32>, now_ms: u64) -> Result<Event, String> {
        if let Some(id) = id {
            self.find(id)?;
        }
        self.recording = Some((id, now_ms));
        Ok(Event::Rec(RecState::Listening { id }))
    }

    pub fn cancel_recording(&mut self) -> Option<Event> {
        self.recording.take().map(|_| Event::Rec(RecState::Cancelled))
    }

    fn find(&mut self, id: u32) -> Result<&mut Pattern, String> {
        self.store.patterns.iter_mut().find(|p| p.id == id).ok_or_else(|| format!("no existe el patrón {id}"))
    }

    pub fn rename(&mut self, id: u32, name: &str) -> Result<(), String> {
        let name = clean_name(name)?;
        self.find(id)?.name = name;
        self.persist();
        Ok(())
    }

    pub fn set_enabled(&mut self, id: u32, enabled: bool) -> Result<(), String> {
        self.find(id)?.enabled = enabled;
        self.persist();
        Ok(())
    }

    /// Sets or clears a pattern's connection (already validated against the tool registry).
    pub fn set_connection(&mut self, id: u32, connection: Option<crate::tools::Connection>) -> Result<(), String> {
        self.find(id)?.connection = connection;
        self.persist();
        Ok(())
    }

    pub fn connection(&self, id: u32) -> Option<crate::tools::Connection> {
        self.store.patterns.iter().find(|p| p.id == id).and_then(|p| p.connection.clone())
    }

    pub fn delete(&mut self, id: u32) -> Result<(), String> {
        self.find(id)?;
        self.store.patterns.retain(|p| p.id != id);
        self.stats.remove(&id);
        if self.recording.is_some_and(|(target, _)| target == Some(id)) {
            self.recording = None;
        }
        self.persist();
        Ok(())
    }

    fn persist(&self) {
        if let Some(path) = &self.path
            && let Err(e) = save(path, &self.store)
        {
            eprintln!("[patterns] can't save {}: {e}", path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Feeds raw-peak samples every 31 ms (one telemetry line per frame) and collects events.
    struct Sim {
        engine: Engine,
        t: u64,
        events: Vec<Event>,
    }

    impl Sim {
        fn new() -> Self {
            Self { engine: Engine::new(Store::default(), None), t: 0, events: Vec::new() }
        }
        fn quiet(&mut self, ms: u64) {
            let end = self.t + ms;
            while self.t < end {
                self.t += 31;
                let e = self.engine.feed(self.t, 0.0);
                self.events.extend(e);
            }
        }
        /// A clap: ~3 frames of high raw peak.
        fn clap(&mut self) {
            for raw in [0.9, 0.7, 0.4] {
                self.t += 31;
                let e = self.engine.feed(self.t, raw);
                self.events.extend(e);
            }
        }
        /// Claps with the given gaps (ms between clap starts), then 3 s of silence.
        fn play(&mut self, gaps: &[u64]) {
            self.clap();
            for &g in gaps {
                self.quiet(g.saturating_sub(93));
                self.clap();
            }
            self.quiet(3000);
        }
        fn hits(&self) -> Vec<u64> {
            self.events.iter().filter_map(|e| if let Event::Hit(h) = e { Some(h.t_ms) } else { None }).collect()
        }
        fn phrases(&self) -> Vec<Vec<u32>> {
            self.events.iter().filter_map(|e| if let Event::Phrase(g) = e { Some(g.clone()) } else { None }).collect()
        }
        fn fires(&self) -> Vec<u32> {
            self.events.iter().filter_map(|e| if let Event::Fire { id, .. } = e { Some(*id) } else { None }).collect()
        }
        fn record(&mut self, id: Option<u32>, gaps: &[u64]) -> RecState {
            self.engine.start_recording(id, self.t).unwrap();
            self.events.clear();
            self.play(gaps);
            self.events
                .iter()
                .find_map(|e| match e {
                    Event::Rec(r @ (RecState::Saved { .. } | RecState::Rejected { .. } | RecState::Cancelled)) => Some(r.clone()),
                    _ => None,
                })
                .expect("recording finished")
        }
    }

    fn near(a: u32, b: u32, tol: u32) -> bool {
        a.abs_diff(b) <= tol
    }

    // ---- 2.1 hits and phrases ----

    #[test]
    fn one_clap_one_hit() {
        let mut s = Sim::new();
        s.play(&[]);
        assert_eq!(s.hits().len(), 1);
    }

    #[test]
    fn fast_claps_are_two_hits() {
        let mut s = Sim::new();
        s.play(&[250]);
        let h = s.hits();
        assert_eq!(h.len(), 2);
        assert!(near((h[1] - h[0]) as u32, 250, 60), "{h:?}");
    }

    #[test]
    fn below_threshold_no_hits() {
        let mut s = Sim::new();
        for raw in [0.2, 0.3, 0.34, 0.1, 0.3] {
            s.t += 31;
            let e = s.engine.feed(s.t, raw);
            s.events.extend(e);
        }
        assert!(s.hits().is_empty());
    }

    #[test]
    fn refractory_and_rearm() {
        let mut d = HitDetector::default();
        assert!(d.feed(0, 0.9).is_some());
        assert!(d.feed(31, 0.9).is_none(), "still in the same hit");
        assert!(d.feed(62, 0.1).is_none(), "re-armed");
        assert!(d.feed(93, 0.9).is_none(), "inside the refractory time");
        assert!(d.feed(124, 0.05).is_none());
        assert!(d.feed(155, 0.8).is_some());
    }

    #[test]
    fn three_claps_one_phrase() {
        let mut s = Sim::new();
        s.play(&[300, 300]);
        let p = s.phrases();
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].len(), 2);
        assert!(p[0].iter().all(|&g| near(g, 300, 40)), "{p:?}");
    }

    #[test]
    fn two_groups_two_phrases() {
        let mut s = Sim::new();
        s.play(&[300]);
        s.play(&[300]);
        assert_eq!(s.phrases().len(), 2);
    }

    #[test]
    fn phrase_gap_follows_patterns() {
        let mut e = Engine::new(Store::default(), None);
        assert_eq!(e.phrase_gap_ms(), 1000);
        e.store.patterns.push(Pattern { id: 1, name: "x".into(), enabled: true, gaps_ms: vec![900], tolerance: TOLERANCE, connection: None });
        assert_eq!(e.phrase_gap_ms(), 1350);
        e.store.patterns[0].gaps_ms = vec![2900];
        assert_eq!(e.phrase_gap_ms(), 3000);
        e.store.patterns[0].enabled = false;
        assert_eq!(e.phrase_gap_ms(), 1000);
    }

    // ---- 2.2 recording, matching, store ----

    #[test]
    fn record_new_pattern_then_it_fires() {
        let mut s = Sim::new();
        let RecState::Saved { id, gaps } = s.record(None, &[300]) else { panic!() };
        assert_eq!(gaps.len(), 1);
        let p = &s.engine.store.patterns[0];
        assert_eq!((p.id, p.enabled, p.name.as_str()), (id, true, "Patrón 1"));
        assert!(s.fires().is_empty(), "no fires while recording");
        s.events.clear();
        s.play(&[340]);
        assert_eq!(s.fires(), [id]);
        assert_eq!(s.engine.stats[&id].0, 1);
    }

    #[test]
    fn rerecord_keeps_name_and_enabled() {
        let mut s = Sim::new();
        let RecState::Saved { id, .. } = s.record(None, &[300]) else { panic!() };
        s.engine.rename(id, "doble").unwrap();
        s.engine.set_enabled(id, false).unwrap();
        let RecState::Saved { id: id2, gaps } = s.record(Some(id), &[200, 600]) else { panic!() };
        assert_eq!(id2, id);
        let p = &s.engine.store.patterns[0];
        assert_eq!((p.name.as_str(), p.enabled, p.gaps_ms.len()), ("doble", false, 2));
        assert_eq!(p.gaps_ms, gaps);
        assert_eq!(s.engine.store.patterns.len(), 1);
    }

    #[test]
    fn single_hit_recording_rejected() {
        let mut s = Sim::new();
        assert!(matches!(s.record(None, &[]), RecState::Rejected { .. }));
        assert!(s.engine.store.patterns.is_empty());
    }

    #[test]
    fn recording_times_out() {
        let mut s = Sim::new();
        s.engine.start_recording(None, s.t).unwrap();
        s.quiet(RECORD_TIMEOUT_MS + 200);
        assert!(s.events.contains(&Event::Rec(RecState::Cancelled)));
        assert!(!s.engine.is_recording());
    }

    fn engine_with(gaps: Vec<u32>, enabled: bool) -> Sim {
        let mut s = Sim::new();
        s.engine.store.patterns.push(Pattern { id: 7, name: "doble".into(), enabled, gaps_ms: gaps, tolerance: TOLERANCE, connection: None });
        s
    }

    #[test]
    fn wrong_count_does_not_match() {
        let mut s = engine_with(vec![300], true);
        s.play(&[300, 300]);
        assert!(s.fires().is_empty());
    }

    #[test]
    fn out_of_tolerance_does_not_match() {
        let mut s = engine_with(vec![300], true);
        s.play(&[600]);
        assert!(s.fires().is_empty());
    }

    #[test]
    fn disabled_never_fires() {
        let mut s = engine_with(vec![300], false);
        s.play(&[300]);
        assert!(s.fires().is_empty());
    }

    #[test]
    fn tolerance_floor() {
        let p = Pattern { id: 1, name: "x".into(), enabled: true, gaps_ms: vec![150], tolerance: TOLERANCE, connection: None };
        assert!(p.matches(&[205]), "within the 60 ms floor");
        assert!(!p.matches(&[215]));
    }

    #[test]
    fn all_matching_patterns_fire() {
        let mut s = engine_with(vec![300], true);
        s.engine.store.patterns.push(Pattern { id: 8, name: "otro".into(), enabled: true, gaps_ms: vec![320], tolerance: TOLERANCE, connection: None });
        s.play(&[310]);
        assert_eq!(s.fires(), [7, 8]);
    }

    #[test]
    fn rename_validation_and_delete() {
        let mut s = engine_with(vec![300], true);
        assert!(s.engine.rename(7, "   ").is_err());
        assert!(s.engine.rename(7, &"x".repeat(41)).is_err());
        assert!(s.engine.rename(99, "y").is_err());
        s.engine.delete(7).unwrap();
        assert!(s.engine.store.patterns.is_empty());
        assert!(s.engine.delete(7).is_err());
    }

    #[test]
    fn gap_validation() {
        assert!(validate_gaps(&[]).is_err());
        assert!(validate_gaps(&[300]).is_ok());
        assert!(validate_gaps(&[300; 7]).is_ok());
        assert!(validate_gaps(&[300; 8]).is_err());
        assert!(validate_gaps(&[50]).is_err());
        assert!(validate_gaps(&[5000]).is_err());
    }

    fn temp_file(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("jarvis-patterns-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("patterns.json")
    }

    #[test]
    fn save_load_round_trip() {
        let path = temp_file("rt");
        let mut e = Engine::new(Store::default(), Some(path.clone()));
        e.start_recording(None, 0).unwrap();
        for (t, raw) in [(31, 0.9), (62, 0.1), (400, 0.9), (431, 0.1), (3000, 0.0)] {
            e.feed(t, raw);
        }
        assert_eq!(e.store.patterns.len(), 1);
        e.rename(1, "doble").unwrap();
        let (loaded, warn) = load(&path);
        assert!(warn.is_none());
        assert_eq!(loaded, e.store);
    }

    #[test]
    fn missing_file_is_empty() {
        let (store, warn) = load(&temp_file("missing"));
        assert_eq!(store, Store::default());
        assert!(warn.is_none());
    }

    #[test]
    fn broken_file_moved_to_bad() {
        let path = temp_file("bad");
        std::fs::write(&path, "{not json").unwrap();
        let (store, warn) = load(&path);
        assert_eq!(store, Store::default());
        assert!(warn.is_some());
        assert!(!path.exists());
        assert!(bad_path(&path).exists());
    }

    // ---- agent-tools-roku 3.1: connections ----

    fn roku(ip: &str, action: &str) -> crate::tools::Connection {
        crate::tools::Connection {
            tool: "roku-tv-connection".into(),
            action: action.into(),
            params: [("ip".to_string(), ip.to_string())].into(),
        }
    }

    #[test]
    fn old_file_without_connection_loads() {
        let path = temp_file("old");
        std::fs::write(&path, r#"{"next_id":3,"patterns":[{"id":3,"name":"doble","enabled":true,"gaps_ms":[610],"tolerance":0.25}]}"#).unwrap();
        let (store, warn) = load(&path);
        assert!(warn.is_none());
        assert_eq!(store.patterns[0].name, "doble");
        assert_eq!(store.patterns[0].connection, None);
        // ...and an unconnected pattern saves without the field.
        save(&path, &store).unwrap();
        assert!(!std::fs::read_to_string(&path).unwrap().contains("connection"));
    }

    #[test]
    fn connection_round_trip_and_clear() {
        let path = temp_file("conn");
        let mut e = Engine::new(Store::default(), Some(path.clone()));
        e.store.patterns.push(Pattern { id: 1, name: "doble".into(), enabled: true, gaps_ms: vec![300], tolerance: TOLERANCE, connection: None });
        e.set_connection(1, Some(roku("192.168.0.50", "toggle"))).unwrap();
        let (loaded, _) = load(&path);
        assert_eq!(loaded.patterns[0].connection, Some(roku("192.168.0.50", "toggle")));
        assert_eq!(e.connection(1), Some(roku("192.168.0.50", "toggle")));
        e.set_connection(1, None).unwrap();
        assert_eq!(load(&path).0.patterns[0].connection, None);
        assert!(e.set_connection(99, None).is_err());
    }
}
