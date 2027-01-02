//! Interfaz: barra, capa de escritorio y Director (lanzador a pantalla completa).

pub mod access;
pub mod astra;
pub mod audio_light;
pub mod vitral;
mod island;
pub mod bar;
pub mod bar_menu;
pub mod cards;
pub mod clipboard;
pub mod components;
pub mod desktop;
pub mod icons;
pub mod glass;
pub mod jump;
pub mod keys;
pub mod launcher;
pub mod media;
pub mod optimize;
pub mod quick_panel;
pub mod shortcuts;
pub mod settings;
pub mod shell_settings;
pub mod solid;
pub mod switcher;
pub mod thumb;
pub mod toasts;
pub mod wallpaper;
pub mod windows_bar;
pub mod worlds;

use eframe::egui;
use std::time::Duration;

const WEEKDAYS: [&str; 7] = ["lunes", "martes", "miércoles", "jueves", "viernes", "sábado", "domingo"];
const MONTHS: [&str; 12] = [
    "enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre",
    "noviembre", "diciembre",
];

/// Cuánto ha pasado del día, de 0 a 1.
pub fn day_fraction(now: &chrono::DateTime<chrono::Local>) -> f32 {
    use chrono::Timelike;
    now.num_seconds_from_midnight() as f32 / 86_400.0
}

/// "martes, 16 de diciembre"
pub fn long_date(now: &chrono::DateTime<chrono::Local>) -> String {
    use chrono::Datelike;
    format!(
        "{}, {} de {}",
        WEEKDAYS[now.weekday().num_days_from_monday() as usize],
        now.day(),
        MONTHS[now.month0() as usize]
    )
}

/// "mar 16 dic"
pub fn short_date(now: &chrono::DateTime<chrono::Local>) -> String {
    use chrono::Datelike;
    let day: String = WEEKDAYS[now.weekday().num_days_from_monday() as usize].chars().take(3).collect();
    let month: String = MONTHS[now.month0() as usize].chars().take(3).collect();
    format!("{day} {} {month}", now.day())
}

/// Cuánto puede dormir una ventana que solo enseña la hora y lo que le avisen los demás hilos.
/// Nunca más allá del cambio de minuto; con LowEnd cuenta `check` en vez de `normal`.
pub fn rest(normal: Duration, check: Duration) -> Duration {
    use chrono::Timelike;
    let now = chrono::Local::now();
    to_next_minute(now.second(), now.timestamp_subsec_millis()).min(if crate::theme::low_end() { check } else { normal })
}

fn to_next_minute(second: u32, millis: u32) -> Duration {
    // Un pelo después, para no dibujar otra vez la hora vieja.
    Duration::from_millis(60_050u64.saturating_sub(second as u64 * 1000 + millis as u64).max(50))
}

/// Las teclas pulsadas desde el dibujo anterior, en su orden y con sus repeticiones. En un equipo
/// lento caben varias entre dos dibujos: mirar solo si «se ha pulsado» cada una perdería el resto.
pub fn typed(input: &egui::InputState) -> Vec<egui::Key> {
    input.events.iter().filter_map(|event| if let egui::Event::Key { key, pressed: true, .. } = event { Some(*key) } else { None }).collect()
}

/// "hace 12 s", "hace 4 min", "hace 2 h"
pub fn ago(elapsed: std::time::Duration) -> String {
    let s = elapsed.as_secs();
    if s < 5 {
        "ahora".to_string()
    } else if s < 60 {
        format!("hace {s} s")
    } else if s < 3600 {
        format!("hace {} min", s / 60)
    } else {
        format!("hace {} h", s / 3600)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn spanish_dates() {
        let d = chrono::Local.with_ymd_and_hms(2026, 12, 16, 9, 5, 0).unwrap();
        assert_eq!(long_date(&d), "miércoles, 16 de diciembre");
        assert_eq!(short_date(&d), "mié 16 dic");
    }

    #[test]
    fn waits_for_the_next_minute() {
        assert_eq!(to_next_minute(0, 0), Duration::from_millis(60_050));
        assert_eq!(to_next_minute(59, 900), Duration::from_millis(150));
        assert_eq!(to_next_minute(60, 500), Duration::from_millis(50)); // segundo intercalar
    }

    #[test]
    fn relative_times() {
        assert_eq!(ago(std::time::Duration::from_secs(2)), "ahora");
        assert_eq!(ago(std::time::Duration::from_secs(42)), "hace 42 s");
        assert_eq!(ago(std::time::Duration::from_secs(600)), "hace 10 min");
        assert_eq!(ago(std::time::Duration::from_secs(7300)), "hace 2 h");
    }
}
