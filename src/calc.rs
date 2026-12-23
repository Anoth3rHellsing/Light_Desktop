//! Cuentas y conversiones escritas en el buscador: «12*7», «15% de 80», «10 km a millas».
//! Todo se calcula aquí, sin red: por eso no hay monedas.

#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    /// Lo que se enseña y se copia: «92», «6,2137 mi».
    pub value: String,
    pub copy: String,
    /// Cómo se ha entendido lo escrito.
    pub note: String,
}

pub fn answer(text: &str) -> Option<Answer> {
    let text = text.trim().trim_start_matches('=').trim_end_matches('=').trim().to_lowercase();
    // Sin una cifra no hay cuenta, y nadie escribe una de doscientas letras.
    if text.len() > 120 || !text.contains(|c: char| c.is_ascii_digit()) {
        return None;
    }
    convert(&text).or_else(|| sum(&text))
}

fn sum(text: &str) -> Option<Answer> {
    if is_date(text) {
        return None;
    }
    let tokens = tokens(text)?;
    // Un número suelto, o con signo, no es una cuenta.
    let operations = tokens.iter().skip(1).filter(|t| matches!(t, Token::Op(_) | Token::Of)).count();
    if operations == 0 {
        return None;
    }
    let value = evaluate(&tokens)?;
    let value = number(value, text)?;
    let note = tokens.iter().map(|t| t.show(text)).collect::<Vec<_>>().join(" ").replace("( ", "(").replace(" )", ")").replace(" %", "%");
    Some(Answer { copy: value.replace('\u{202f}', ""), value, note })
}

/// «12/05/2026» y «3-4-2026» son fechas, no divisiones.
fn is_date(text: &str) -> bool {
    ['/', '-'].iter().any(|sep| {
        let parts: Vec<&str> = text.split(*sep).collect();
        parts.len() == 3 && parts.iter().all(|p| !p.is_empty() && p.len() <= 4 && p.chars().all(|c| c.is_ascii_digit())) && (parts[0].len() == 4 || parts[2].len() == 4)
    })
}

// ---------------------------------------------------------------------------
// Cuentas
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Token {
    Number(f64),
    Op(char),
    Percent,
    /// «15% de 80»
    Of,
    Open,
    Close,
}

impl Token {
    fn show(&self, text: &str) -> String {
        match self {
            Token::Number(n) => number(*n, text).unwrap_or_default(),
            Token::Op('*') => "×".into(),
            Token::Op('/') => "÷".into(),
            Token::Op('-') => "−".into(),
            Token::Op(c) => c.to_string(),
            Token::Percent => "%".into(),
            Token::Of => "de".into(),
            Token::Open => "(".into(),
            Token::Close => ")".into(),
        }
    }
}

fn tokens(text: &str) -> Option<Vec<Token>> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit() || (matches!(c, '.' | ',') && chars.get(i + 1).is_some_and(|n| n.is_ascii_digit())) {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || matches!(chars[i], '.' | ',')) {
                i += 1;
            }
            out.push(Token::Number(parse_number(&chars[start..i].iter().collect::<String>())?));
        } else if c.is_alphabetic() {
            let start = i;
            while i < chars.len() && chars[i].is_alphabetic() {
                i += 1;
            }
            out.push(match chars[start..i].iter().collect::<String>().as_str() {
                "x" | "por" => Token::Op('*'),
                "entre" => Token::Op('/'),
                "más" | "mas" => Token::Op('+'),
                "menos" => Token::Op('-'),
                "de" | "of" => Token::Of,
                "pi" | "π" => Token::Number(std::f64::consts::PI),
                _ => return None,
            });
        } else {
            out.push(match c {
                '+' | '/' | '^' => Token::Op(c),
                '*' | '×' | '·' => {
                    // «2**8», como en muchos lenguajes.
                    if c == '*' && chars.get(i + 1) == Some(&'*') {
                        i += 1;
                        Token::Op('^')
                    } else {
                        Token::Op('*')
                    }
                }
                '÷' => Token::Op('/'),
                '-' | '−' | '–' => Token::Op('-'),
                '%' => Token::Percent,
                '(' => Token::Open,
                ')' => Token::Close,
                _ => return None,
            });
            i += 1;
        }
    }
    (out.len() <= 64).then_some(out)
}

/// «1.234,5» y «1,234.5» valen. Un punto solo, con tres cifras detrás, separa miles («1.500»); una
/// coma sola es siempre la de los decimales.
fn parse_number(text: &str) -> Option<f64> {
    let last = text.rfind(['.', ',']);
    let kinds = (text.contains('.'), text.contains(','));
    let plain = match (last, kinds) {
        (None, _) => text.to_string(),
        (Some(at), (true, true)) => {
            let (whole, decimals) = text.split_at(at);
            let decimal = decimals.chars().next()?;
            if whole.contains(decimal) {
                return None;
            }
            format!("{}.{}", whole.replace(['.', ','], ""), &decimals[1..])
        }
        (Some(at), _) => {
            let groups: Vec<&str> = text.split(['.', ',']).collect();
            let thousands = (kinds.0 || groups.len() > 2) && groups[1..].iter().all(|g| g.len() == 3) && (1..=3).contains(&groups[0].len()) && !groups[0].starts_with('0');
            if thousands {
                groups.concat()
            } else if groups.len() == 2 {
                format!("{}.{}", &text[..at], &text[at + 1..])
            } else {
                return None;
            }
        }
    };
    plain.parse().ok()
}

/// Un valor, y si acaba en % (su efecto depende de con qué se junte: «80 + 15%» es 92).
#[derive(Clone, Copy)]
struct Part {
    value: f64,
    percent: bool,
}

impl Part {
    fn plain(self) -> f64 {
        if self.percent { self.value / 100.0 } else { self.value }
    }
}

struct Parser<'a> {
    tokens: &'a [Token],
    at: usize,
    depth: u32,
}

fn evaluate(tokens: &[Token]) -> Option<f64> {
    let mut parser = Parser { tokens, at: 0, depth: 0 };
    let value = parser.sum()?.plain();
    (parser.at == tokens.len() && value.is_finite()).then_some(value)
}

impl Parser<'_> {
    fn peek(&self) -> Option<Token> {
        self.tokens.get(self.at).copied()
    }

    fn sum(&mut self) -> Option<Part> {
        let mut left = self.product()?;
        while let Some(Token::Op(op @ ('+' | '-'))) = self.peek() {
            self.at += 1;
            let right = self.product()?;
            let amount = if right.percent && !left.percent { left.value * right.value / 100.0 } else { right.plain() };
            let value = left.plain();
            left = Part { value: if op == '+' { value + amount } else { value - amount }, percent: false };
        }
        Some(left)
    }

    fn product(&mut self) -> Option<Part> {
        let mut left = self.signed()?;
        while let Some(op) = self.peek() {
            let op = match op {
                Token::Op(op @ ('*' | '/')) => op,
                // «15% de 80»: solo tiene sentido detrás de un tanto por ciento.
                Token::Of if left.percent => '*',
                _ => break,
            };
            self.at += 1;
            let right = self.signed()?.plain();
            left = Part { value: if op == '*' { left.plain() * right } else { left.plain() / right }, percent: false };
        }
        Some(left)
    }

    fn signed(&mut self) -> Option<Part> {
        match self.peek()? {
            Token::Op(op @ ('+' | '-')) => {
                self.at += 1;
                self.depth += 1;
                let part = if self.depth > 32 { None } else { self.signed() }?;
                self.depth -= 1;
                Some(Part { value: if op == '-' { -part.value } else { part.value }, ..part })
            }
            _ => self.power(),
        }
    }

    fn power(&mut self) -> Option<Part> {
        let base = self.atom()?;
        if self.peek() == Some(Token::Op('^')) {
            self.at += 1;
            // Por la derecha: 2^3^2 es 2^9.
            let exponent = self.signed()?.plain();
            return Some(Part { value: base.plain().powf(exponent), percent: false });
        }
        Some(base)
    }

    fn atom(&mut self) -> Option<Part> {
        let value = match self.peek()? {
            Token::Number(n) => {
                self.at += 1;
                n
            }
            Token::Open => {
                self.at += 1;
                self.depth += 1;
                let inside = if self.depth > 32 { None } else { self.sum() }?.plain();
                self.depth -= 1;
                if self.peek()? != Token::Close {
                    return None;
                }
                self.at += 1;
                inside
            }
            _ => return None,
        };
        let percent = self.peek() == Some(Token::Percent);
        self.at += percent as usize;
        Some(Part { value, percent })
    }
}

/// ¿Ha escrito los decimales con punto?
fn uses_point(typed: &str) -> bool {
    !typed.contains(',') && typed.split(|c: char| !c.is_ascii_digit() && c != '.').any(|n| n.contains('.') && parse_number(n).map(|v| v.to_string()) != Some(n.replace('.', "")))
}

/// Con el signo decimal que haya usado quien escribe (coma si no ha usado ninguno) y los miles
/// separados por un espacio fino.
fn number(value: f64, typed: &str) -> Option<String> {
    if !value.is_finite() {
        return None;
    }
    if value != 0.0 && !(1e-9..1e15).contains(&value.abs()) {
        return Some(format!("{value:e}"));
    }
    // Diez cifras significativas: lo bastante para no enseñar «0,30000000000000004».
    let decimals = (9 - value.abs().max(1e-9).log10().floor() as i32).clamp(0, 12) as usize;
    let text = format!("{value:.decimals$}");
    let (whole, decimal) = text.split_once('.').unwrap_or((&text, ""));
    let (sign, digits) = whole.strip_prefix('-').map_or(("", whole), |d| ("-", d));
    let decimal = decimal.trim_end_matches('0');
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        // Cuatro cifras se leen bien juntas, y así un año no sale partido.
        if i > 0 && digits.len() > 4 && (digits.len() - i) % 3 == 0 {
            out.push('\u{202f}');
        }
        out.push(c);
    }
    if !decimal.is_empty() {
        out.push(if uses_point(typed) { '.' } else { ',' });
        out.push_str(decimal);
    }
    let zero = out == "0";
    Some(if zero { out } else { format!("{sign}{out}") })
}

// ---------------------------------------------------------------------------
// Conversiones
// ---------------------------------------------------------------------------

/// Lo que mide, cuánto vale en la unidad base de lo que mide, cómo se escribe y otras formas.
const UNITS: &[(&str, f64, &str, &[&str])] = &[
    ("largo", 0.001, "mm", &["mm", "milímetro", "milímetros", "milimetro", "milimetros"]),
    ("largo", 0.01, "cm", &["cm", "centímetro", "centímetros", "centimetro", "centimetros"]),
    ("largo", 1.0, "m", &["m", "metro", "metros"]),
    ("largo", 1000.0, "km", &["km", "kilómetro", "kilómetros", "kilometro", "kilometros"]),
    ("largo", 0.0254, "pulgadas", &["in", "\"", "″", "pulgada", "pulgadas"]),
    ("largo", 0.3048, "pies", &["ft", "pie", "pies"]),
    ("largo", 0.9144, "yardas", &["yd", "yarda", "yardas"]),
    ("largo", 1609.344, "millas", &["mi", "milla", "millas"]),
    ("peso", 0.001, "g", &["g", "gr", "gramo", "gramos"]),
    ("peso", 1.0, "kg", &["kg", "kilo", "kilos", "kilogramo", "kilogramos"]),
    ("peso", 1000.0, "toneladas", &["t", "tonelada", "toneladas"]),
    ("peso", 0.028349523125, "onzas", &["oz", "onza", "onzas"]),
    ("peso", 0.45359237, "libras", &["lb", "lbs", "libra", "libras"]),
    ("volumen", 0.001, "ml", &["ml", "mililitro", "mililitros"]),
    ("volumen", 0.01, "cl", &["cl", "centilitro", "centilitros"]),
    ("volumen", 1.0, "litros", &["l", "litro", "litros"]),
    ("volumen", 3.785411784, "galones", &["gal", "galón", "galon", "galones"]),
    ("velocidad", 1.0, "km/h", &["km/h", "kmh", "kph"]),
    ("velocidad", 3.6, "m/s", &["m/s"]),
    ("velocidad", 1.609344, "mph", &["mph", "mi/h"]),
    ("velocidad", 1.852, "nudos", &["nudo", "nudos", "kn"]),
    ("tiempo", 1.0, "s", &["s", "seg", "segundo", "segundos"]),
    ("tiempo", 60.0, "min", &["min", "minuto", "minutos"]),
    ("tiempo", 3600.0, "h", &["h", "hora", "horas"]),
    ("tiempo", 86400.0, "días", &["d", "día", "dia", "días", "dias"]),
    ("tiempo", 604800.0, "semanas", &["semana", "semanas"]),
    // Como los cuenta Windows: de 1024 en 1024.
    ("datos", 1.0, "KB", &["kb"]),
    ("datos", 1024.0, "MB", &["mb"]),
    ("datos", 1048576.0, "GB", &["gb"]),
    ("datos", 1073741824.0, "TB", &["tb"]),
    // Lo que anuncia el operador frente a lo que enseña una descarga.
    ("ritmo", 1.0, "Mbps", &["mbps", "megas"]),
    ("ritmo", 1000.0, "Gbps", &["gbps"]),
    ("ritmo", 8.0, "MB/s", &["mb/s"]),
];

fn unit(name: &str) -> Option<&'static (&'static str, f64, &'static str, &'static [&'static str])> {
    UNITS.iter().find(|u| u.3.contains(&name))
}

fn degrees(name: &str) -> Option<char> {
    match name.trim_start_matches('°').trim_start_matches("grados").trim() {
        "c" | "celsius" | "centígrados" | "centigrados" => Some('C'),
        "f" | "fahrenheit" => Some('F'),
        "k" | "kelvin" => Some('K'),
        _ => None,
    }
}

fn convert(text: &str) -> Option<Answer> {
    let (left, to) = [" a ", " en ", " to ", " in "].iter().find_map(|word| text.rsplit_once(word))?;
    let to = to.trim();
    // La unidad es lo que sigue a la última cifra o paréntesis.
    let at = left.rfind(|c: char| c.is_ascii_digit() || c == ')')? + 1;
    let (amount, from) = (left[..at].trim(), left[at..].trim());
    let value = evaluate(&tokens(amount)?)?;
    let (result, from, to) = match (unit(from), unit(to)) {
        (Some(a), Some(b)) if a.0 == b.0 => (value * a.1 / b.1, a.2.to_string(), b.2.to_string()),
        _ => {
            let (a, b) = (degrees(from)?, degrees(to)?);
            let celsius = match a {
                'F' => (value - 32.0) / 1.8,
                'K' => value - 273.15,
                _ => value,
            };
            let result = match b {
                'F' => celsius * 1.8 + 32.0,
                'K' => celsius + 273.15,
                _ => celsius,
            };
            (result, if a == 'K' { "K".into() } else { format!("°{a}") }, if b == 'K' { "K".into() } else { format!("°{b}") })
        }
    };
    // Cuatro decimales bastan para lo que se convierte a mano; lo muy pequeño conserva los suyos.
    let result = if result.abs() >= 0.01 { (result * 1e4).round() / 1e4 } else { result };
    let shown = number(result, amount)?;
    Some(Answer { copy: shown.replace('\u{202f}', ""), value: format!("{shown} {to}"), note: format!("{} {from}", number(value, amount)?) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(text: &str) -> Option<String> {
        answer(text).map(|a| a.copy)
    }

    #[test]
    fn sums() {
        for (text, wanted) in [
            ("12*7", "84"),
            ("12 x 7", "84"),
            ("12 por 7 =", "84"),
            ("2+3*4", "14"),
            ("(2+3)*4", "20"),
            ("10/4", "2,5"),
            ("10 / 4.0", "2.5"),
            ("0,1+0,2", "0,3"),
            ("-5+2", "-3"),
            ("2^3^2", "512"),
            ("2**8", "256"),
            ("1.500*2", "3000"),
            ("1.500/7", "214,2857143"),
            ("1,125*2", "2,25"),
            ("1.234,5+0,5", "1235"),
            ("1/3", "0,3333333333"),
            ("100000*3", "300000"),
        ] {
            assert_eq!(value(text).as_deref(), Some(wanted), "{text}");
        }
        assert_eq!(answer("100000*3").unwrap().value, "300\u{202f}000");
        assert_eq!(answer("12*7").unwrap().note, "12 × 7");
    }

    #[test]
    fn percentages() {
        for (text, wanted) in [("15% de 80", "12"), ("15 % de 80", "12"), ("80+15%", "92"), ("80 - 15 %", "68"), ("200*10%", "20"), ("21% de 1.250", "262,5"), ("10%+5%", "0,15")] {
            assert_eq!(value(text).as_deref(), Some(wanted), "{text}");
        }
    }

    #[test]
    fn conversions() {
        for (text, wanted) in [
            ("10 km a millas", "6,2137 millas"),
            ("10km en mi", "6,2137 millas"),
            ("6 pies a cm", "182,88 cm"),
            ("5.5 lb a kg", "2.4948 kg"),
            ("27\" a cm", "68,58 cm"),
            ("30 c a f", "86 °F"),
            ("-40 °f a °c", "-40 °C"),
            ("2*50 mbps a mb/s", "12,5 MB/s"),
            ("1 tb en gb", "1024 GB"),
            ("90 min a h", "1,5 h"),
        ] {
            assert_eq!(answer(text).map(|a| a.value).as_deref(), Some(wanted), "{text}");
        }
        assert_eq!(answer("10 km a millas").unwrap().copy, "6,2137");
        assert_eq!(value("10 km a kg"), None);
        assert_eq!(value("10 km a "), None);
    }

    #[test]
    fn what_is_not_a_sum_is_left_alone() {
        for text in ["", "7-zip", "2026", "+34", "50%", "12*", "(2+3", "12/05/2026", "2026-12-23", "5 de 80", "1/0", "visual studio 2022", "10 a", "c++", "3,4,5+1", "((((((((((((((((((((((((((((((((((((1+1"] {
            assert_eq!(answer(text), None, "{text}");
        }
        assert_eq!(answer(&"-".repeat(110)), None);
        assert_eq!(answer(&format!("{}1", "-".repeat(63))), None);
    }
}
