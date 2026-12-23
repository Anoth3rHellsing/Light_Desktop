//! Lo que trae esta versión: la primera sección de `NOVEDADES.md`, que va dentro del ejecutable.

use std::sync::OnceLock;

const TEXT: &str = include_str!("../NOVEDADES.md");

#[derive(Debug, PartialEq)]
pub struct News {
    pub title: String,
    /// Párrafos y puntos de la lista.
    pub items: Vec<Item>,
}

#[derive(Debug, PartialEq)]
pub struct Item {
    pub bullet: bool,
    /// Trozos de texto, y si van en negrita.
    pub parts: Vec<(String, bool)>,
}

impl News {
    /// Con qué se apunta que ya se han visto. El número de versión no sirve: cambia en cada
    /// compilación, y las novedades no.
    pub fn id(&self) -> &str {
        &self.title
    }
}

pub fn latest() -> &'static News {
    static NEWS: OnceLock<News> = OnceLock::new();
    NEWS.get_or_init(|| parse(TEXT))
}

fn parse(text: &str) -> News {
    let mut lines = text.lines().skip_while(|l| !l.starts_with("## "));
    let title = lines.next().map(|l| l[3..].trim().to_string()).unwrap_or_default();
    let items = lines
        .take_while(|l| !l.starts_with("## "))
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| {
            let (bullet, l) = l.strip_prefix("- ").map_or((false, l), |rest| (true, rest));
            let l = l.replace('`', "");
            // Entre pares de asteriscos, negrita.
            let parts = l.split("**").enumerate().filter(|(_, t)| !t.is_empty()).map(|(i, t)| (t.to_string(), i % 2 == 1)).collect();
            Item { bullet, parts }
        })
        .collect();
    News { title, items }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_first_section_and_its_bold() {
        let news = parse("# Novedades\n\nIntro.\n\n## Una · enero\n\n**Ojo:** esto.\n\n- **Barra:** se abre con `Win`.\n- Otra\n\n## Dos\n\n- vieja\n");
        assert_eq!(news.title, "Una · enero");
        assert_eq!(news.items.len(), 3);
        assert_eq!(news.items[0].parts, [("Ojo:".to_string(), true), (" esto.".to_string(), false)]);
        assert!(!news.items[0].bullet && news.items[1].bullet);
        assert_eq!(news.items[1].parts[1].0, " se abre con Win.");
        assert_eq!(parse("").items, []);
    }

    #[test]
    fn the_real_file_has_something_to_show() {
        assert!(!latest().title.is_empty() && !latest().items.is_empty());
    }
}
