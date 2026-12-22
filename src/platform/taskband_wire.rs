//! Progreso e insignias de los botones de la barra: qué significan los mensajes.
//!
//! `ITaskbarList3` vive dentro de cada programa: busca la ventana `Shell_TrayWnd`, lee su
//! propiedad `TaskbandHWND` y manda sus peticiones, como mensajes normales, a la ventana que
//! diga (y la recuerda mientras exista). El protocolo no está documentado; lo descubrió el proyecto ManagedShell y aquí se ha
//! comprobado con la prueba `progreso` de la CI. Este módulo no toca el sistema.

use crate::state::{Progress, ProgressKind};
use std::collections::HashMap;

const WM_USER: u32 = 0x0400;
pub const SET_VALUE: u32 = WM_USER + 64;
pub const SET_STATE: u32 = WM_USER + 65;
pub const SET_OVERLAY: u32 = WM_USER + 79;
pub const SET_OVERLAY_TEXT: u32 = WM_USER + 85;

/// El valor llega ya repartido entre 0 y esto, sean cuales sean los números del programa.
const FULL: f32 = 65534.0;

const TBPF_INDETERMINATE: u32 = 1;
const TBPF_NORMAL: u32 = 2;
const TBPF_ERROR: u32 = 4;
const TBPF_PAUSED: u32 = 8;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Request {
    Value(f32),
    /// `None`: ya no hay progreso.
    Kind(Option<ProgressKind>),
    /// Un HICON, o 0 para quitar la insignia.
    Overlay(isize),
}

/// Los identificadores de ventanas e iconos son de 32 bits, con signo al ampliarlos: así son
/// iguales vengan de un programa de 32 o de 64 bits.
fn handle(value: usize) -> isize {
    value as u32 as i32 as isize
}

/// Descifra un mensaje: de qué ventana habla y qué pide. `None` si no es de los que interesan.
pub fn parse(message: u32, wparam: usize, lparam: isize) -> Option<(isize, Request)> {
    let request = match message {
        SET_VALUE => Request::Value((lparam as u32 as f32 / FULL).clamp(0.0, 1.0)),
        SET_STATE => Request::Kind(match lparam as u32 {
            flags if flags & TBPF_ERROR != 0 => Some(ProgressKind::Error),
            flags if flags & TBPF_PAUSED != 0 => Some(ProgressKind::Paused),
            flags if flags & TBPF_NORMAL != 0 => Some(ProgressKind::Normal),
            flags if flags & TBPF_INDETERMINATE != 0 => Some(ProgressKind::Busy),
            _ => None,
        }),
        SET_OVERLAY => Request::Overlay(handle(lparam as usize)),
        _ => return None,
    };
    let window = handle(wparam);
    (window != 0).then_some((window, request))
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Entry {
    kind: Option<ProgressKind>,
    value: Option<f32>,
}

/// El progreso de cada ventana, con las reglas de la barra de Windows.
#[derive(Default)]
pub struct Model {
    windows: HashMap<isize, Entry>,
}

impl Model {
    /// Devuelve si ha cambiado algo.
    pub fn set_value(&mut self, window: isize, value: f32) -> bool {
        let entry = self.windows.entry(window).or_default();
        let before = *entry;
        // En centésimas: un programa que afine más no hace repintar la barra por nada.
        entry.value = Some((value * 100.0).round() / 100.0);
        // Dar un valor sin haber dicho el estado, o estando «trabajando», es progreso normal.
        if matches!(entry.kind, None | Some(ProgressKind::Busy)) {
            entry.kind = Some(ProgressKind::Normal);
        }
        *entry != before
    }

    pub fn set_kind(&mut self, window: isize, kind: Option<ProgressKind>) {
        match kind {
            None => {
                self.windows.remove(&window);
            }
            Some(ProgressKind::Busy) => {
                self.windows.insert(window, Entry { kind, value: None });
            }
            Some(_) => self.windows.entry(window).or_default().kind = kind,
        }
    }

    pub fn get(&self, window: isize) -> Option<Progress> {
        let entry = self.windows.get(&window)?;
        let kind = entry.kind?;
        // Un error o una pausa sin valor llenan el botón: si no, no se vería nada.
        let empty = if matches!(kind, ProgressKind::Error | ProgressKind::Paused) { 1.0 } else { 0.0 };
        Some(Progress { kind, value: entry.value.unwrap_or(empty) })
    }

    pub fn retain(&mut self, alive: impl Fn(isize) -> bool) {
        self.windows.retain(|window, _| alive(*window));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn progress(kind: ProgressKind, value: f32) -> Option<Progress> {
        Some(Progress { kind, value })
    }

    #[test]
    fn messages() {
        assert_eq!(parse(SET_VALUE, 0x1234, 0), Some((0x1234, Request::Value(0.0))));
        assert_eq!(parse(SET_VALUE, 0x1234, 65534), Some((0x1234, Request::Value(1.0))));
        // Más del total no se sale del botón.
        assert_eq!(parse(SET_VALUE, 0x1234, 90000), Some((0x1234, Request::Value(1.0))));
        assert_eq!(parse(SET_STATE, 7, 0), Some((7, Request::Kind(None))));
        assert_eq!(parse(SET_STATE, 7, 1), Some((7, Request::Kind(Some(ProgressKind::Busy)))));
        assert_eq!(parse(SET_STATE, 7, 2), Some((7, Request::Kind(Some(ProgressKind::Normal)))));
        assert_eq!(parse(SET_STATE, 7, 4), Some((7, Request::Kind(Some(ProgressKind::Error)))));
        assert_eq!(parse(SET_STATE, 7, 8), Some((7, Request::Kind(Some(ProgressKind::Paused)))));
        assert_eq!(parse(SET_OVERLAY, 7, 0), Some((7, Request::Overlay(0))));
        assert_eq!(parse(SET_OVERLAY_TEXT, 7, 1), None);
        assert_eq!(parse(SET_VALUE, 0, 100), None);
    }

    #[test]
    fn handles_are_the_same_from_32_and_64_bits() {
        let wide = parse(SET_STATE, 0xFFFF_FFFF_8001_0203, 2).unwrap().0;
        assert_eq!(parse(SET_STATE, 0x8001_0203, 2).unwrap().0, wide);
        assert_eq!(parse(SET_OVERLAY, 1, 0x8001_0203).unwrap().1, Request::Overlay(wide));
    }

    #[test]
    fn state_and_value_follow_the_taskbar_rules() {
        let mut model = Model::default();
        assert_eq!(model.get(1), None);
        assert!(model.set_value(1, 0.424));
        assert!(!model.set_value(1, 0.4212));
        assert_eq!(model.get(1), progress(ProgressKind::Normal, 0.42));
        // Pausar o fallar conserva por dónde iba; y el valor siguiente, la pausa.
        model.set_kind(1, Some(ProgressKind::Paused));
        model.set_value(1, 0.5);
        assert_eq!(model.get(1), progress(ProgressKind::Paused, 0.5));
        model.set_kind(1, Some(ProgressKind::Error));
        assert_eq!(model.get(1), progress(ProgressKind::Error, 0.5));
        model.set_kind(1, Some(ProgressKind::Busy));
        assert_eq!(model.get(1), progress(ProgressKind::Busy, 0.0));
        model.set_value(1, 0.1);
        assert_eq!(model.get(1), progress(ProgressKind::Normal, 0.1));
        model.set_kind(1, None);
        assert_eq!(model.get(1), None);
        // Un error a secas se ve entero; al quitarlo no queda memoria del valor anterior.
        model.set_kind(1, Some(ProgressKind::Error));
        assert_eq!(model.get(1), progress(ProgressKind::Error, 1.0));
        model.set_kind(2, Some(ProgressKind::Normal));
        assert_eq!(model.get(2), progress(ProgressKind::Normal, 0.0));
        model.retain(|window| window == 2);
        assert_eq!(model.get(1), None);
        assert!(model.get(2).is_some());
    }
}
