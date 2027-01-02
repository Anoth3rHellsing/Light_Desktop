//! Uso del dispositivo: tiempo activo y por aplicación, por día. Todo se queda en local.

use crate::config::{data_dir, write_atomic};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const KEEP_DAYS: usize = 30;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct DayUsage {
    pub active_secs: f64,
    pub apps: BTreeMap<String, f64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct UsageStore {
    pub days: BTreeMap<String, DayUsage>,
    #[serde(skip)]
    dirty: bool,
    #[serde(skip)]
    summary: Option<(String, f64, std::sync::Arc<Vec<(String, f64)>>)>,
}

pub fn today_key() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// "chrome.exe" -> "Chrome"; "Code.exe" -> "Code".
pub fn pretty_exe(exe: &str) -> String {
    let base = exe.rsplit(['\\', '/']).next().unwrap_or(exe);
    let stem = base.strip_suffix(".exe").or_else(|| base.strip_suffix(".EXE")).unwrap_or(base);
    let mut chars = stem.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// Sin tocar nada durante este tiempo, se entiende que no hay nadie delante.
pub const AWAY_SECS: f64 = 120.0;

/// De los últimos `dt` segundos, cuántos ha habido alguien delante, si lleva `idle` sin tocar nada.
pub fn attended(dt: f64, idle: f64) -> f64 {
    (dt - (idle - AWAY_SECS).max(0.0)).max(0.0)
}

impl UsageStore {
    fn path() -> std::path::PathBuf {
        data_dir().join("usage.json")
    }

    pub fn load() -> Self {
        std::fs::read(Self::path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save_if_dirty(&mut self) {
        if !self.dirty {
            return;
        }
        if let Ok(bytes) = serde_json::to_vec(self) {
            if write_atomic(&Self::path(), &bytes).is_ok() {
                self.dirty = false;
            }
        }
    }

    /// Suma `dt` segundos a la app en primer plano del día indicado.
    pub fn record(&mut self, day: &str, exe: &str, dt: f64) {
        if dt <= 0.0 || dt > 30.0 {
            return; // saltos de reloj o el equipo estuvo suspendido
        }
        let entry = self.days.entry(day.to_string()).or_default();
        entry.active_secs += dt;
        let name = pretty_exe(exe);
        if !name.is_empty() {
            *entry.apps.entry(name).or_insert(0.0) += dt;
        }
        self.summary = None;
        self.dirty = true;
        while self.days.len() > KEEP_DAYS {
            let Some(first) = self.days.keys().next().cloned() else { break };
            self.days.remove(&first);
        }
    }

    /// Compartido por el Director y el escritorio hasta el siguiente registro o cambio de día.
    pub fn summary(&mut self, day: &str) -> (f64, std::sync::Arc<Vec<(String, f64)>>) {
        if let Some((key, active, top)) = &self.summary {
            if key == day {
                return (*active, top.clone());
            }
        }
        let active = self.days.get(day).map_or(0.0, |d| d.active_secs);
        let mut top = self.top_apps(day, 4);
        top.retain(|(_, seconds)| *seconds >= 60.0);
        let top = std::sync::Arc::new(top);
        self.summary = Some((day.to_owned(), active, top.clone()));
        (active, top)
    }

    pub fn day(&self, day: &str) -> DayUsage {
        self.days.get(day).cloned().unwrap_or_default()
    }

    /// Apps más usadas del día, de mayor a menor.
    pub fn top_apps(&self, day: &str, n: usize) -> Vec<(String, f64)> {
        let mut list: Vec<(String, f64)> = self.day(day).apps.into_iter().collect();
        list.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        list.truncate(n);
        list
    }

    /// Últimos `n` días registrados: (día/mes, segundos activos).
    pub fn last_days(&self, n: usize) -> Vec<(String, f64)> {
        let mut list: Vec<(String, f64)> = self
            .days
            .iter()
            .rev()
            .take(n)
            .map(|(k, v)| (k.get(5..).and_then(|rest| rest.split_once('-')).map_or_else(|| k.clone(), |(month, day)| format!("{day}/{month}")), v.active_secs))
            .collect();
        list.reverse();
        list
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_tracks_records_and_midnight() {
        let mut usage = UsageStore::default();
        let day = "2026-01-01";
        usage.record(day, "demo.exe", 30.0);
        let (_, first) = usage.summary(day);
        assert!(first.is_empty());
        assert!(std::sync::Arc::ptr_eq(&first, &usage.summary(day).1));
        usage.record(day, "demo.exe", 30.0);
        let (active, top) = usage.summary(day);
        assert_eq!(active, 60.0);
        assert_eq!(top.len(), 1);
        assert!(usage.summary("2026-01-02").1.is_empty());
    }

    #[test]
    fn time_away_is_not_counted() {
        assert_eq!(attended(4.0, 0.0), 4.0);
        assert_eq!(attended(4.0, 119.0), 4.0);
        // Se fue a mitad del tramo: cuenta hasta los dos minutos justos.
        assert_eq!(attended(4.0, 121.0), 3.0);
        assert_eq!(attended(4.0, 500.0), 0.0);
    }

    #[test]
    fn records_and_ranks() {
        let mut u = UsageStore::default();
        u.record("2026-01-01", "C:\\Program Files\\Google\\Chrome\\chrome.exe", 10.0);
        u.record("2026-01-01", "Code.exe", 25.0);
        u.record("2026-01-01", "chrome.exe", 5.0);
        let day = u.day("2026-01-01");
        assert_eq!(day.active_secs, 40.0);
        assert_eq!(u.top_apps("2026-01-01", 5), vec![("Code".to_string(), 25.0), ("Chrome".to_string(), 15.0)]);
    }

    #[test]
    fn ignores_clock_jumps() {
        let mut u = UsageStore::default();
        u.record("2026-01-01", "a.exe", 3600.0);
        u.record("2026-01-01", "a.exe", -1.0);
        assert!(u.days.is_empty());
    }

    #[test]
    fn keeps_only_recent_days() {
        let mut u = UsageStore::default();
        for d in 1..=45 {
            u.record(&format!("2026-01-{d:02}"), "a.exe", 1.0);
        }
        assert_eq!(u.days.len(), KEEP_DAYS);
        assert!(u.days.contains_key("2026-01-45"));
        assert!(!u.days.contains_key("2026-01-01"));
        assert_eq!(u.last_days(3).last().unwrap().0, "45/01");
    }

    #[test]
    fn pretty_names() {
        assert_eq!(pretty_exe("C:\\x\\notepad.exe"), "Notepad");
        assert_eq!(pretty_exe("firefox"), "Firefox");
        assert_eq!(pretty_exe(""), "");
    }
}
