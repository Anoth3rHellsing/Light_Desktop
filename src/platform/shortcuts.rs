//! La tabla de atajos globales: cuáles hay, qué hace cada uno y cuáles quiere el usuario.
//! Registrarlos de verdad es cosa de `windows/shellmode.rs`.

use super::Hotkey;
use crate::config::Config;
use std::collections::BTreeSet;

/// Cuándo tiene sentido un atajo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    Always,
    /// Con Explorer es cosa suya.
    Shell,
    /// Además, si no se ha apagado la tecla Windows entera.
    ShellWin,
}

pub struct Shortcut {
    /// Con el que se guarda en la configuración: no se cambia.
    pub id: &'static str,
    pub keys: &'static str,
    pub what: &'static str,
    pub when: When,
}

const fn row(id: &'static str, keys: &'static str, what: &'static str, when: When) -> Shortcut {
    Shortcut { id, keys, what, when }
}

/// En el orden en que se enseñan.
pub const SHORTCUTS: &[Shortcut] = &[
    row("director", "Ctrl+Alt+Espacio", "Abrir o cerrar el Director", When::Always),
    row(EMERGENCY, "Ctrl+Alt+Mayús+E", "Volver a Explorer si algo va mal", When::Shell),
    row("switch", "Alt+Tab", "Cambiar de ventana", When::Shell),
    row(WIN, "Win", "Abrir o cerrar el Director; también Ctrl+Esc", When::ShellWin),
    row("numbers", "Win+1…9", "Abrir o traer lo que hay en ese puesto de la barra", When::ShellWin),
    row("windows", "Win+Tab", "Ver las ventanas abiertas", When::ShellWin),
    row("snap", "Win+flechas", "Acoplar la ventana a un lado o a una esquina", When::ShellWin),
    row("desktop", "Win+D", "Enseñar el escritorio", When::ShellWin),
    row("minimize", "Win+M", "Minimizar todo", When::ShellWin),
    row("clipboard", "Win+V", "Historial del portapapeles", When::ShellWin),
    row("capture", "Win+Mayús+S", "Capturar una zona de la pantalla", When::ShellWin),
    row("language", "Win+Espacio", "Cambiar el idioma del teclado", When::ShellWin),
    row("run", "Win+R", "Ejecutar", When::ShellWin),
    row("files", "Win+E", "Explorador de archivos", When::ShellWin),
    row("settings", "Win+I", "Panel de control", When::ShellWin),
    row("system", "Win+Pausa", "Estado del equipo", When::ShellWin),
    row(LOCK, "Win+L", "Bloquear", When::ShellWin),
];

pub const WIN: &str = "win";
/// No se puede apagar: es la forma de salir cuando lo demás falla.
pub const EMERGENCY: &str = "emergency";
/// Lo atiende el propio Windows, haya o no Explorer: se enseña, pero no se toca.
pub const LOCK: &str = "lock";

/// Lo que se intentó registrar y cómo fue.
#[derive(Clone, Debug, PartialEq)]
pub struct Registered {
    pub id: &'static str,
    pub keys: &'static str,
    pub hotkey: Hotkey,
    pub ok: bool,
}

/// Qué atajos hay que tener puestos.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Keys {
    pub shell: bool,
    pub win: bool,
    /// Con Explorer debajo: la tecla Windows sola abre el Director.
    pub win_director: bool,
    pub off: BTreeSet<String>,
}

impl Keys {
    pub fn of(cfg: &Config, shell: bool) -> Keys {
        Keys { shell, win: cfg.shell.win_keys, win_director: cfg.keyboard.win_opens_director, off: cfg.keyboard.off.clone() }
    }

    pub fn wants(&self, id: &str) -> bool {
        // Con Explorer la tecla Windows tiene su propio interruptor, apagado de serie.
        if id == WIN && !self.shell {
            return self.win_director;
        }
        let Some(row) = SHORTCUTS.iter().find(|row| row.id == id) else { return false };
        let place = match row.when {
            When::Always => true,
            When::Shell => self.shell,
            When::ShellWin => self.shell && self.win,
        };
        place && (id == EMERGENCY || !self.off.contains(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_shortcut_can_be_turned_off() {
        let mut keys = Keys { shell: true, win: true, ..Default::default() };
        assert!(SHORTCUTS.iter().all(|row| keys.wants(row.id)));
        keys.off = SHORTCUTS.iter().map(|row| row.id.to_string()).collect();
        let left: Vec<&str> = SHORTCUTS.iter().map(|row| row.id).filter(|id| keys.wants(id)).collect();
        assert_eq!(left, [EMERGENCY], "la salida de emergencia no se apaga");
    }

    #[test]
    fn with_explorer_the_windows_key_is_opt_in() {
        let mut keys = Keys { win: true, ..Default::default() };
        let on = |keys: &Keys| SHORTCUTS.iter().map(|row| row.id).filter(|id| keys.wants(id)).collect::<Vec<_>>();
        assert_eq!(on(&keys), ["director"]);
        keys.win_director = true;
        assert_eq!(on(&keys), ["director", WIN]);
        // El interruptor general del modo shell no toca nada de esto.
        keys.win = false;
        assert_eq!(on(&keys), ["director", WIN]);
    }

    #[test]
    fn the_old_switch_still_turns_the_windows_key_off() {
        let cfg: Config = serde_json::from_str(r#"{"shell":{"win_keys":false}}"#).unwrap();
        let keys = Keys::of(&cfg, true);
        assert!(keys.wants("director") && keys.wants("switch") && keys.wants(EMERGENCY));
        assert!(!keys.wants(WIN) && !keys.wants("run"));
    }

    #[test]
    fn ids_are_unique() {
        let ids: BTreeSet<&str> = SHORTCUTS.iter().map(|row| row.id).collect();
        assert_eq!(ids.len(), SHORTCUTS.len());
    }
}
