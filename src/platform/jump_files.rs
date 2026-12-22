//! Las listas de salto de Windows: qué lleva cada una y cómo se leen sus ficheros.
//!
//! Los recientes los da una interfaz documentada. Lo anclado y las tareas no los da ninguna: están en
//! dos ficheros por aplicación, y aquí solo se separan sus piezas. Los accesos directos de dentro se
//! entregan enteros, para que los entienda el propio Windows. Son datos escritos por otros programas:
//! todo lo que se lee va con límites y lo que no cuadra se deja.

#![cfg_attr(not(windows), allow(dead_code))]

use std::sync::Arc;

/// La lista de una aplicación, lista para enseñar.
#[derive(Clone, Default)]
pub struct JumpList {
    pub app: JumpApp,
    /// «Nueva ventana de incógnito» y similares.
    pub tasks: Vec<JumpItem>,
    /// «Anclados», «Recientes» o las categorías que ponga la propia aplicación.
    pub sections: Vec<JumpSection>,
}

/// De quién es la lista: hace falta para abrir un archivo con ella y no con la predeterminada.
#[derive(Clone, Default)]
pub struct JumpApp {
    pub id: String,
    pub exe: String,
}

#[derive(Clone)]
pub struct JumpSection {
    pub title: String,
    pub items: Vec<JumpItem>,
}

#[derive(Clone)]
pub struct JumpItem {
    pub title: String,
    /// La ruta, o la descripción que dé la aplicación. Sale al pasar el ratón.
    pub detail: String,
    pub open: JumpOpen,
}

#[derive(Clone, PartialEq)]
pub enum JumpOpen {
    /// Un archivo o una carpeta.
    File(String),
    /// Un acceso directo entero: programa, argumentos, carpeta de trabajo…
    Link(Arc<[u8]>),
}

const MAX_ITEMS: usize = 10;
const MAX_TASKS: usize = 6;
/// Muchos: el Explorador trae ya ancladas las carpetas del usuario y las suyas van detrás.
const MAX_PINNED: usize = 8;

impl JumpList {
    pub fn count(&self) -> usize {
        self.tasks.len() + self.sections.iter().map(|s| s.items.len()).sum::<usize>()
    }

    /// Junta las partes sin pasarse de largo: primero caben las tareas, luego lo anclado y después
    /// lo demás, sin repetir nada de lo ya puesto.
    pub fn build(app: JumpApp, mut tasks: Vec<JumpItem>, pinned: Vec<JumpItem>, rest: Vec<JumpSection>) -> Self {
        tasks.truncate(MAX_TASKS);
        let mut left = MAX_ITEMS - tasks.len();
        let mut seen: Vec<JumpItem> = Vec::new();
        let mut sections = Vec::new();
        let pinned = JumpSection { title: "Anclados".into(), items: pinned };
        for (most, JumpSection { title, items }) in std::iter::once((MAX_PINNED, pinned)).chain(rest.into_iter().map(|s| (MAX_ITEMS, s))) {
            let mut kept = Vec::new();
            for item in items {
                if kept.len() == most.min(left) {
                    break;
                }
                if !seen.iter().any(|s| s.same_as(&item)) {
                    seen.push(item.clone());
                    kept.push(item);
                }
            }
            left -= kept.len();
            if !kept.is_empty() {
                sections.push(JumpSection { title, items: kept });
            }
        }
        Self { app, tasks, sections }
    }
}

impl JumpItem {
    fn same_as(&self, other: &JumpItem) -> bool {
        match (&self.open, &other.open) {
            (JumpOpen::File(a), JumpOpen::File(b)) => a.to_lowercase() == b.to_lowercase(),
            (a, b) => a == b,
        }
    }
}

/// Nombre de los ficheros de una aplicación: un CRC-64 de su identificador en mayúsculas y UTF-16.
pub fn list_name(app_id: &str) -> String {
    let mut crc = u64::MAX;
    for byte in app_id.to_uppercase().encode_utf16().flat_map(u16::to_le_bytes) {
        crc ^= byte as u64;
        for _ in 0..8 {
            crc = if crc & 1 == 1 { (crc >> 1) ^ 0x92C6_4265_D321_39A4 } else { crc >> 1 };
        }
    }
    format!("{crc:x}")
}

/// Lectura con límites: lo que no está, es `None`.
struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        let piece = self.data.get(self.at..self.at.checked_add(len)?)?;
        self.at += len;
        Some(piece)
    }
    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
}

// ---------------------------------------------------------------------------
// automaticDestinations-ms: aquí solo interesa lo que está anclado
// ---------------------------------------------------------------------------

const MAX_ENTRIES: usize = 2000;

/// Del índice `DestList`, los nombres de los accesos directos anclados, en su orden.
pub fn pinned_streams(dest_list: &[u8]) -> Vec<String> {
    let mut pinned: Vec<(i32, u32)> = Vec::new();
    let mut read = Reader { data: dest_list, at: 0 };
    let Some(version) = read.u32() else { return Vec::new() };
    read.at = 32;
    // Lo que va delante de la ruta de cada entrada creció con Windows 10.
    let fixed = if version == 1 { 112 } else { 128 };
    for _ in 0..MAX_ENTRIES {
        let Some(entry) = read.take(fixed) else { break };
        let number = |at: usize| u32::from_le_bytes([entry[at], entry[at + 1], entry[at + 2], entry[at + 3]]);
        let Some(chars) = read.u16() else { break };
        if read.take(chars as usize * 2).is_none() {
            break;
        }
        let (stream, pin) = (number(88), number(108) as i32);
        if pin >= 0 {
            pinned.push((pin, stream));
        }
        if version != 1 {
            // Detrás pueden ir propiedades sueltas, con su tamaño delante.
            let Some(extra) = read.u32() else { break };
            if read.take(extra as usize).is_none() {
                break;
            }
        }
    }
    pinned.sort_unstable();
    pinned.into_iter().map(|(_, stream)| format!("{stream:x}")).collect()
}

// ---------------------------------------------------------------------------
// customDestinations-ms: lo que pone la propia aplicación
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum Category<'a> {
    /// Una categoría con nombre propio («Carpetas recientes»).
    Named(String, Vec<&'a [u8]>),
    /// La lista de recientes de Windows, puesta por la aplicación en este sitio.
    Recent,
    Frequent,
    Tasks(Vec<&'a [u8]>),
}

const MAX_CATEGORIES: u32 = 32;
const MAX_LINKS: u32 = 256;
const FOOTER: [u8; 4] = [0xAB, 0xFB, 0xBF, 0xBA];
/// CLSID_ShellLink, como va escrito en los ficheros.
const SHELL_LINK: [u8; 16] = [0x01, 0x14, 0x02, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];

/// Las categorías, con sus accesos directos sin abrir. Si algo no cuadra, vale lo leído hasta ahí.
pub fn categories(data: &[u8]) -> Vec<Category<'_>> {
    let mut out = Vec::new();
    let mut read = Reader { data, at: 4 };
    let count = read.u32().unwrap_or(0).min(MAX_CATEGORIES);
    read.at = 12;
    for _ in 0..count {
        let (category, whole) = match read.u32() {
            Some(0) => {
                let Some(name) = read.u16().and_then(|chars| read.take(chars as usize * 2)) else { break };
                let name: Vec<u16> = name.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
                let (links, whole) = links(&mut read);
                (Category::Named(String::from_utf16_lossy(&name), links), whole)
            }
            Some(1) => match read.u32() {
                Some(1) => (Category::Frequent, true),
                Some(2) => (Category::Recent, true),
                _ => break,
            },
            Some(2) => {
                let (links, whole) = links(&mut read);
                (Category::Tasks(links), whole)
            }
            _ => break,
        };
        out.push(category);
        if !whole {
            break;
        }
        if read.data.get(read.at..).is_some_and(|rest| rest.starts_with(&FOOTER)) {
            read.at += FOOTER.len();
        }
    }
    out
}

/// Los accesos directos de una categoría, y si se pudieron leer todos.
fn links<'a>(read: &mut Reader<'a>) -> (Vec<&'a [u8]>, bool) {
    let mut out = Vec::new();
    let Some(count) = read.u32().filter(|count| *count <= MAX_LINKS) else { return (out, false) };
    for _ in 0..count {
        // De otra clase de objeto no se sabría dónde acaba.
        if read.take(16) != Some(&SHELL_LINK[..]) {
            return (out, false);
        }
        let Some(link) = link_len(&read.data[read.at..]).and_then(|len| read.take(len)) else { return (out, false) };
        out.push(link);
    }
    (out, true)
}

/// Cuánto ocupa el acceso directo que empieza aquí (formato MS-SHLLINK).
fn link_len(data: &[u8]) -> Option<usize> {
    let mut read = Reader { data, at: 0 };
    let header = read.take(0x4C)?;
    if header[..4] != [0x4C, 0, 0, 0] || header[4..20] != SHELL_LINK {
        return None;
    }
    let flags = u32::from_le_bytes([header[20], header[21], header[22], header[23]]);
    if flags & 0x01 != 0 {
        let len = read.u16()?;
        read.take(len as usize)?;
    }
    if flags & 0x02 != 0 {
        let len = read.u32()? as usize;
        read.take(len.checked_sub(4)?)?;
    }
    let width = if flags & 0x80 != 0 { 2 } else { 1 };
    // Nombre, ruta relativa, carpeta de trabajo, argumentos e icono.
    for bit in [0x04, 0x08, 0x10, 0x20, 0x40] {
        if flags & bit != 0 {
            let chars = read.u16()?;
            read.take(chars as usize * width)?;
        }
    }
    // Bloques añadidos; el último es un número menor que cuatro.
    loop {
        let len = read.u32()? as usize;
        if len < 4 {
            return Some(read.at);
        }
        read.take(len - 4)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(value: &str) -> Vec<u8> {
        let units: Vec<u16> = value.encode_utf16().collect();
        (units.len() as u16).to_le_bytes().into_iter().chain(units.into_iter().flat_map(u16::to_le_bytes)).collect()
    }

    fn link(args: &str) -> Vec<u8> {
        let mut out = vec![0x4C, 0, 0, 0];
        out.extend(SHELL_LINK);
        out.extend((0x01u32 | 0x02 | 0x20 | 0x80).to_le_bytes());
        out.resize(0x4C, 0);
        out.extend([4, 0, 2, 0, 0, 0]); // Lista de identificadores.
        out.extend([8, 0, 0, 0, 1, 2, 3, 4]); // Dónde está el destino.
        out.extend(text(args));
        out.extend([12, 0, 0, 0, 9, 0, 0, 0xA0, 5, 5, 5, 5]); // Un bloque añadido.
        out.extend([0; 4]);
        out
    }

    fn links_of(list: &[Vec<u8>]) -> Vec<u8> {
        let mut out = (list.len() as u32).to_le_bytes().to_vec();
        for link in list {
            out.extend(SHELL_LINK);
            out.extend(link);
        }
        out
    }

    fn custom() -> Vec<u8> {
        let mut out = vec![2, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0];
        out.extend([0; 4]);
        out.extend(text("Carpetas recientes"));
        out.extend(links_of(&[link("uno"), link("dos")]));
        out.extend(FOOTER);
        out.extend([1, 0, 0, 0, 2, 0, 0, 0]);
        out.extend(FOOTER);
        out.extend([2, 0, 0, 0]);
        out.extend(links_of(&[link("--incógnito")]));
        out.extend(FOOTER);
        out
    }

    fn dest_list(version: u32, entries: &[(u32, i32, &str)]) -> Vec<u8> {
        let mut out = version.to_le_bytes().to_vec();
        out.resize(32, 0);
        for (stream, pin, path) in entries {
            let mut entry = vec![0u8; if version == 1 { 112 } else { 128 }];
            entry[88..92].copy_from_slice(&stream.to_le_bytes());
            entry[108..112].copy_from_slice(&pin.to_le_bytes());
            out.extend(entry);
            out.extend(text(path));
            if version != 1 {
                out.extend([3, 0, 0, 0, 7, 7, 7]);
            }
        }
        out
    }

    #[test]
    fn file_names_match_the_ones_windows_uses() {
        // Nombres conocidos de sobra por los forenses.
        assert_eq!(list_name("Microsoft.Windows.Explorer"), "f01b4d95cf55d32a");
        assert_eq!(list_name("chrome"), "5d696d521de238c3");
        assert_eq!(list_name("{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\notepad.exe"), "9b9cdc69c1c24e2b");
    }

    #[test]
    fn reads_what_the_app_puts() {
        let data = custom();
        let found = categories(&data);
        assert_eq!(found.len(), 3);
        assert_eq!(found[0], Category::Named("Carpetas recientes".into(), vec![&link("uno"), &link("dos")]));
        assert_eq!(found[1], Category::Recent);
        assert_eq!(found[2], Category::Tasks(vec![&link("--incógnito")]));
    }

    #[test]
    fn reads_the_pinned_ones_in_their_order() {
        for version in [1, 3, 4, 6] {
            let data = dest_list(version, &[(1, -1, "C:\\a.txt"), (0x1f, 1, "C:\\b.txt"), (2, 0, "C:\\carpeta larga\\c.txt")]);
            assert_eq!(pinned_streams(&data), ["2", "1f"], "versión {version}");
        }
        assert!(pinned_streams(&[]).is_empty());
    }

    /// Cortados por cualquier sitio o con cualquier byte cambiado: sale menos, pero no se rompe.
    #[test]
    fn broken_files_never_panic() {
        let (custom, list) = (custom(), dest_list(4, &[(1, 0, "C:\\a.txt"), (2, 1, "C:\\b.txt")]));
        for len in 0..custom.len() {
            assert!(categories(&custom[..len]).len() <= 3);
        }
        for len in 0..list.len() {
            assert!(pinned_streams(&list[..len]).len() <= 2);
        }
        for (data, custom_file) in [(&custom, true), (&list, false)] {
            for at in 0..data.len() {
                for value in [0x00, 0x01, 0x7F, 0xFF] {
                    let mut broken = data.clone();
                    broken[at] = value;
                    if custom_file { categories(&broken).len() } else { pinned_streams(&broken).len() };
                }
            }
        }
        assert!(categories(&[0xFF; 4096]).is_empty());
        pinned_streams(&[0xFF; 4096]);
    }

    #[test]
    fn the_menu_stays_short_and_without_repeats() {
        let file = |name: &str| JumpItem { title: name.into(), detail: String::new(), open: JumpOpen::File(format!("C:\\{name}")) };
        let many = |prefix: &str, n: usize| (0..n).map(|i| file(&format!("{prefix}{i}"))).collect::<Vec<_>>();
        let recent = |items| vec![JumpSection { title: "Recientes".into(), items }];

        let list = JumpList::build(JumpApp::default(), many("t", 9), many("p", 9), recent(many("r", 30)));
        assert_eq!((list.tasks.len(), list.count()), (6, 10));

        let mut items = many("r", 2);
        items.push(file("P0"));
        let list = JumpList::build(JumpApp::default(), vec![], many("p", 1), recent(items));
        assert_eq!(list.sections[1].items.len(), 2, "lo anclado no se repite en recientes");

        let list = JumpList::build(JumpApp::default(), vec![], vec![], recent(vec![]));
        assert!(list.sections.is_empty(), "sin nada no queda ni el título");
    }
}
