//! Interfaz: barra, capa de escritorio y Director (lanzador a pantalla completa).

pub mod bar;
pub mod cards;
pub mod components;
pub mod desktop;
pub mod launcher;
pub mod optimize;
pub mod quick_panel;
pub mod settings;
pub mod solid;
pub mod switcher;
pub mod wallpaper;

const WEEKDAYS: [&str; 7] = ["lunes", "martes", "miércoles", "jueves", "viernes", "sábado", "domingo"];
const MONTHS: [&str; 12] = [
    "enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre",
    "noviembre", "diciembre",
];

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
    fn relative_times() {
        assert_eq!(ago(std::time::Duration::from_secs(2)), "ahora");
        assert_eq!(ago(std::time::Duration::from_secs(42)), "hace 42 s");
        assert_eq!(ago(std::time::Duration::from_secs(600)), "hace 10 min");
        assert_eq!(ago(std::time::Duration::from_secs(7300)), "hace 2 h");
    }
}
