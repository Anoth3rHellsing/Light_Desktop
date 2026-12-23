//! Servidor HTTP mínimo para los programas de este equipo: una petición por conexión, cada
//! conexión en su hilo y todo con tope (tamaños, tiempo y conexiones a la vez). Aquí un fallo
//! cerraría el escritorio entero, así que nada de lo que llega se da por bueno.

use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const MAX_HEAD: usize = 16 * 1024;
const MAX_HEADERS: usize = 100;
pub const MAX_BODY: usize = 1024 * 1024;

#[derive(Clone, Copy)]
pub struct Limits {
    /// Para recibir la petición entera, por muchos trozos que traiga; y otro tanto para contestar.
    pub time: Duration,
    /// Conexiones abiertas a la vez; las que pasen de ahí se rechazan.
    pub connections: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self { time: Duration::from_secs(10), connections: 32 }
    }
}

pub struct Request {
    pub method: String,
    /// Sin parámetros ni barra final.
    pub path: String,
    headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// Los dos extremos de la conexión: el suyo y el nuestro.
    pub ends: Option<(SocketAddr, SocketAddr)>,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
    }

    /// Las que deciden cómo se lee la petición no pueden venir dos veces.
    fn single(&self, name: &str) -> Result<Option<&str>, Reply> {
        match self.headers.iter().filter(|(key, _)| key.eq_ignore_ascii_case(name)).count() {
            0 | 1 => Ok(self.header(name)),
            _ => Err(Reply::error(400, "cabecera repetida")),
        }
    }
}

pub struct Reply {
    status: u16,
    body: String,
    /// Métodos admitidos, en las respuestas 405.
    allow: Option<&'static str>,
}

impl Reply {
    pub fn json(status: u16, body: impl Into<String>) -> Self {
        Self { status, body: body.into(), allow: None }
    }

    pub fn error(status: u16, message: &str) -> Self {
        Self::json(status, serde_json::json!({ "error": message }).to_string())
    }

    pub fn empty(status: u16) -> Self {
        Self::json(status, "")
    }

    pub fn not_allowed(allow: &'static str) -> Self {
        Self { allow: Some(allow), ..Self::empty(405) }
    }

    fn bytes(&self) -> Vec<u8> {
        let reason = match self.status {
            200 => "OK",
            202 => "Accepted",
            204 => "No Content",
            400 => "Bad Request",
            401 => "Unauthorized",
            403 => "Forbidden",
            404 => "Not Found",
            405 => "Method Not Allowed",
            408 => "Request Timeout",
            413 => "Content Too Large",
            415 => "Unsupported Media Type",
            431 => "Request Header Fields Too Large",
            501 => "Not Implemented",
            503 => "Service Unavailable",
            _ => "Status",
        };
        let mut head = format!("HTTP/1.1 {} {reason}\r\nConnection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n", self.status);
        if let Some(allow) = self.allow {
            head += &format!("Allow: {allow}\r\n");
        }
        // Una respuesta 204 no lleva longitud.
        if self.status != 204 {
            head += &format!("Content-Length: {}\r\n", self.body.len());
        }
        if !self.body.is_empty() {
            head += "Content-Type: application/json; charset=utf-8\r\n";
        }
        format!("{head}\r\n{}", self.body).into_bytes()
    }
}

/// Lo que se va recibiendo de una conexión, con su hora límite.
struct Wire {
    stream: TcpStream,
    buffer: Vec<u8>,
    until: Instant,
}

impl Wire {
    /// Espera a que llegue algo más.
    fn more(&mut self) -> Result<(), Reply> {
        let late = || Reply::error(408, "la petición ha tardado demasiado");
        let mut chunk = [0u8; 8192];
        loop {
            let left = self.until.checked_duration_since(Instant::now()).filter(|left| !left.is_zero()).ok_or_else(late)?;
            let _ = self.stream.set_read_timeout(Some(left));
            match self.stream.read(&mut chunk) {
                Ok(0) => return Err(Reply::error(400, "petición a medias")),
                Ok(read) => {
                    self.buffer.extend_from_slice(&chunk[..read]);
                    return Ok(());
                }
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => return Err(late()),
                Err(_) => return Err(Reply::error(400, "petición a medias")),
            }
        }
    }

    /// Saca lo que haya hasta `mark` (sin incluirla), si aparece antes de `max` bytes.
    fn until(&mut self, mark: &[u8], max: usize) -> Result<Vec<u8>, Reply> {
        let mut seen = 0;
        loop {
            if let Some(at) = self.buffer[seen..].windows(mark.len()).position(|part| part == mark).map(|at| at + seen).filter(|at| *at <= max) {
                let found = self.take(at)?;
                self.take(mark.len())?;
                return Ok(found);
            }
            if self.buffer.len() > max {
                return Err(Reply::error(431, "cabeceras demasiado largas"));
            }
            // La marca puede llegar partida entre dos lecturas.
            seen = self.buffer.len().saturating_sub(mark.len() - 1);
            self.more()?;
        }
    }

    /// Saca exactamente `count` bytes. Quien llama ya ha comprobado que no son demasiados.
    fn take(&mut self, count: usize) -> Result<Vec<u8>, Reply> {
        while self.buffer.len() < count {
            self.more()?;
        }
        let rest = self.buffer.split_off(count);
        Ok(std::mem::replace(&mut self.buffer, rest))
    }

    fn body(&mut self, request: &Request) -> Result<Vec<u8>, Reply> {
        let too_big = || Reply::error(413, "cuerpo demasiado grande");
        let length = request.single("Content-Length")?;
        let encoding = request.single("Transfer-Encoding")?;
        let length = match (length, encoding) {
            (Some(_), Some(_)) => return Err(Reply::error(400, "longitud ambigua")),
            (None, None) => return Ok(Vec::new()),
            (None, Some(encoding)) if encoding.eq_ignore_ascii_case("chunked") => None,
            (None, Some(_)) => return Err(Reply::error(501, "codificación no admitida")),
            (Some(length), None) if !length.is_empty() && length.bytes().all(|digit| digit.is_ascii_digit()) => Some(length.parse::<usize>().unwrap_or(usize::MAX)),
            (Some(_), None) => return Err(Reply::error(400, "longitud no válida")),
        };
        if length.is_some_and(|length| length > MAX_BODY) {
            return Err(too_big());
        }
        // curl y PowerShell esperan este permiso antes de mandar el cuerpo.
        if request.header("Expect").is_some_and(|value| value.eq_ignore_ascii_case("100-continue")) && self.buffer.is_empty() {
            let _ = self.stream.set_write_timeout(Some(Duration::from_secs(1)));
            let _ = self.stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n");
        }
        if let Some(length) = length {
            return self.take(length);
        }
        let mut body = Vec::new();
        loop {
            let line = self.until(b"\r\n", 256)?;
            let size = std::str::from_utf8(&line).ok().and_then(|line| line.split(';').next()).map(str::trim).filter(|size| !size.is_empty() && size.bytes().all(|digit| digit.is_ascii_hexdigit()));
            let size = usize::from_str_radix(size.ok_or_else(|| Reply::error(400, "trozo no válido"))?, 16).unwrap_or(usize::MAX);
            if size > MAX_BODY - body.len() {
                return Err(too_big());
            }
            if size == 0 {
                return Ok(body);
            }
            body.extend(self.take(size)?);
            if self.take(2)? != b"\r\n" {
                return Err(Reply::error(400, "trozo no válido"));
            }
        }
    }

    fn answer(mut self, reply: &Reply, time: Duration) {
        let until = Instant::now() + time;
        let bytes = reply.bytes();
        let mut sent = 0;
        while sent < bytes.len() {
            let Some(left) = until.checked_duration_since(Instant::now()).filter(|left| !left.is_zero()) else { return };
            let _ = self.stream.set_write_timeout(Some(left));
            match self.stream.write(&bytes[sent..]) {
                Ok(0) => return,
                Ok(written) => sent += written,
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(_) => return,
            }
        }
        // Cerrar con datos sin leer haría que el otro lado perdiera la respuesta: se le deja un
        // momento para acabar, y lo que mande se tira.
        let _ = self.stream.shutdown(Shutdown::Write);
        self.until = Instant::now() + Duration::from_millis(300);
        while self.more().is_ok() {
            self.buffer.clear();
        }
    }
}

fn parse_head(head: &[u8]) -> Result<Request, Reply> {
    let bad = || Reply::error(400, "petición mal formada");
    let text = String::from_utf8_lossy(head);
    let mut lines = text.split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    let (method, target, version) = (first.next().unwrap_or(""), first.next().unwrap_or(""), first.next().unwrap_or(""));
    if method.is_empty() || !target.starts_with('/') || !matches!(version, "HTTP/1.1" | "HTTP/1.0") || first.next().is_some() {
        return Err(bad());
    }
    let mut headers = Vec::new();
    for line in lines {
        let (name, value) = line.split_once(':').ok_or_else(bad)?;
        if name.is_empty() || name.contains(|c: char| c.is_whitespace() || c.is_control()) {
            return Err(bad());
        }
        if headers.len() >= MAX_HEADERS {
            return Err(Reply::error(431, "demasiadas cabeceras"));
        }
        headers.push((name.to_string(), value.trim().to_string()));
    }
    let path = target.split('?').next().unwrap_or("").trim_end_matches('/').to_string();
    Ok(Request { method: method.to_string(), path, headers, body: Vec::new(), ends: None })
}

/// `gate` ve la petición sin el cuerpo, y puede rechazarla antes de leerlo.
fn receive(wire: &mut Wire, gate: &impl Fn(&Request) -> Option<Reply>) -> Result<Request, Reply> {
    let mut request = parse_head(&wire.until(b"\r\n\r\n", MAX_HEAD)?)?;
    request.single("Host")?;
    request.ends = wire.stream.peer_addr().ok().zip(wire.stream.local_addr().ok());
    if let Some(reply) = gate(&request) {
        return Err(reply);
    }
    request.body = wire.body(&request)?;
    Ok(request)
}

/// Descuenta la conexión al terminar, acabe como acabe.
struct Slot(Arc<AtomicUsize>);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Atiende conexiones para siempre: el hilo se va con el programa.
pub fn run<G, H>(listener: TcpListener, limits: Limits, gate: G, handle: H)
where
    G: Fn(&Request) -> Option<Reply> + Send + Sync + 'static,
    H: Fn(&Request) -> Reply + Send + Sync + 'static,
{
    let shared = Arc::new((gate, handle));
    let open = Arc::new(AtomicUsize::new(0));
    loop {
        let Ok((stream, _)) = listener.accept() else {
            // Un cliente que se arrepiente antes de tiempo, o el sistema sin recursos: se sigue.
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        let slot = Slot(open.clone());
        let full = open.fetch_add(1, Ordering::AcqRel) >= limits.connections;
        if full {
            // Sin hilo ni espera: cabe de sobra en lo que Windows guarda por conexión.
            let _ = stream.set_nonblocking(true);
            let _ = (&stream).write(&Reply::error(503, "demasiadas conexiones a la vez").bytes());
            continue;
        }
        let shared = shared.clone();
        let _ = std::thread::Builder::new().name("ld-http".into()).spawn(move || {
            let _slot = slot;
            let mut wire = Wire { stream, buffer: Vec::new(), until: Instant::now() + limits.time };
            let reply = match receive(&mut wire, &shared.0) {
                Ok(request) => (shared.1)(&request),
                Err(reply) => reply,
            };
            wire.answer(&reply, limits.time);
        });
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Manda esos bytes por una conexión nueva y devuelve todo lo que contesta.
    pub fn send(port: u16, bytes: &[u8]) -> String {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let _ = stream.write_all(bytes);
        let mut answer = Vec::new();
        let _ = stream.read_to_end(&mut answer);
        String::from_utf8_lossy(&answer).to_string()
    }

    pub fn status(answer: &str) -> u16 {
        answer.split(' ').nth(1).and_then(|code| code.parse().ok()).unwrap_or(0)
    }

    /// Un servidor que contesta lo que le mandan. No deja pasar a `/no`.
    fn echo(limits: Limits) -> u16 {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            run(
                listener,
                limits,
                |request| (request.path == "/no").then(|| Reply::error(403, "no")),
                |request| Reply::json(200, format!("[{} {} {}]", request.method, request.path, String::from_utf8_lossy(&request.body))),
            )
        });
        port
    }

    #[test]
    fn requests_are_read_whole() {
        let port = echo(Limits::default());
        assert!(send(port, b"GET /a/?b=1 HTTP/1.1\r\nHost: localhost\r\n\r\n").ends_with("[GET /a ]"));
        assert!(send(port, "POST /a HTTP/1.1\r\ncontent-length: 5\r\n\r\ncaña".as_bytes()).ends_with("[POST /a caña]"));
        assert!(send(port, b"POST /a HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n2;x=1\r\nde\r\n0\r\n\r\n").ends_with("[POST /a abcde]"));
        let answer = send(port, b"POST /a HTTP/1.1\r\nExpect: 100-continue\r\nContent-Length: 2\r\n\r\n");
        assert!(answer.starts_with("HTTP/1.1 100 Continue\r\n\r\n"), "{answer}");
        // En trozos sueltos, con la marca de fin partida.
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        for part in ["PO", "ST /a HTTP/1.1\r\nContent-Le", "ngth: 3\r\n\r", "\nx", "yz"] {
            stream.write_all(part.as_bytes()).unwrap();
            std::thread::sleep(Duration::from_millis(20));
        }
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        assert!(answer.ends_with("[POST /a xyz]"), "{answer}");
    }

    #[test]
    fn a_full_body_fits_and_a_byte_more_does_not() {
        let port = echo(Limits::default());
        let post = |size: usize| [format!("POST /a HTTP/1.1\r\nContent-Length: {size}\r\n\r\n").into_bytes(), vec![b'x'; size]].concat();
        assert_eq!(status(&send(port, &post(MAX_BODY))), 200);
        assert_eq!(status(&send(port, &post(MAX_BODY + 1))), 413);
    }

    #[test]
    fn sizes_are_checked_before_reading() {
        let port = echo(Limits::default());
        for length in ["1048577", "70368744177664", "18446744073709551615", "99999999999999999999999999"] {
            for path in ["/a", "/no"] {
                let answer = send(port, format!("POST {path} HTTP/1.1\r\nContent-Length: {length}\r\n\r\nxx").as_bytes());
                assert_eq!(status(&answer), if path == "/no" { 403 } else { 413 }, "{length} {path}");
            }
            let answer = send(port, format!("POST /a HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n", length.parse::<u128>().unwrap()).as_bytes());
            assert_eq!(status(&answer), 413, "{length}");
        }
        assert_eq!(status(&send(port, format!("GET /a HTTP/1.1\r\nX: {}\r\n\r\n", "x".repeat(MAX_HEAD)).as_bytes())), 431);
        assert_eq!(status(&send(port, format!("GET /a HTTP/1.1\r\n{}\r\n", "X: 1\r\n".repeat(MAX_HEADERS + 1)).as_bytes())), 431);
        // Y sigue en pie.
        assert_eq!(status(&send(port, b"GET /a HTTP/1.1\r\n\r\n")), 200);
    }

    #[test]
    fn odd_requests_are_refused() {
        let port = echo(Limits::default());
        for (request, expected) in [
            ("GET /a HTTP/1.1\r\nHost: a\r\nHost: b\r\n\r\n", 400),
            ("GET http://otro/ HTTP/1.1\r\n\r\n", 400),
            ("GET /a HTTP/3\r\n\r\n", 400),
            ("GET /a HTTP/1.1\r\nsin dos puntos\r\n\r\n", 400),
            ("GET /a HTTP/1.1\r\nX : 1\r\n\r\n", 400),
            ("\r\n\r\n", 400),
            ("POST /a HTTP/1.1\r\nContent-Length: -1\r\n\r\n", 400),
            ("POST /a HTTP/1.1\r\nContent-Length: +1\r\n\r\nx", 400),
            ("POST /a HTTP/1.1\r\nContent-Length: 1\r\nContent-Length: 2\r\n\r\nxx", 400),
            ("POST /a HTTP/1.1\r\nContent-Length: 1\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n", 400),
            ("POST /a HTTP/1.1\r\nTransfer-Encoding: gzip\r\n\r\n", 501),
            ("POST /a HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\n", 400),
            ("POST /a HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n1\r\nabc\r\n", 400),
        ] {
            assert_eq!(status(&send(port, request.as_bytes())), expected, "{request:?}");
        }
        // Bytes que no son texto.
        assert_eq!(status(&send(port, b"GET /a HTTP/1.1\r\nX: \xff\xfe\r\n\r\n")), 200);
    }

    #[test]
    fn a_slow_client_neither_blocks_the_rest_nor_stays_forever() {
        let port = echo(Limits { time: Duration::from_millis(1200), connections: 3 });
        let begun = Instant::now();
        let mut slow = TcpStream::connect(("127.0.0.1", port)).unwrap();
        slow.write_all(b"POST /a HTTP/1.1\r\nContent-Length: 5000\r\n\r\n").unwrap();
        assert_eq!(status(&send(port, b"GET /a HTTP/1.1\r\n\r\n")), 200);
        assert!(begun.elapsed() < Duration::from_millis(1000));
        // Un byte de vez en cuando no alarga el plazo.
        let mut reader = slow.try_clone().unwrap();
        let ended = std::thread::spawn(move || {
            let mut answer = String::new();
            let _ = reader.read_to_string(&mut answer);
            (answer, begun.elapsed())
        });
        while !ended.is_finished() && begun.elapsed() < Duration::from_secs(10) {
            let _ = slow.write_all(b"x");
            std::thread::sleep(Duration::from_millis(50));
        }
        let (answer, after) = ended.join().unwrap();
        assert_eq!(status(&answer), 408);
        assert!(after < Duration::from_secs(5), "{after:?}");
    }

    #[test]
    fn too_many_connections_are_refused_until_one_ends() {
        let port = echo(Limits { time: Duration::from_secs(30), connections: 2 });
        let waiting: Vec<_> = (0..2).map(|_| TcpStream::connect(("127.0.0.1", port)).unwrap()).collect();
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(status(&send(port, b"")), 503);
        drop(waiting);
        std::thread::sleep(Duration::from_millis(600));
        assert_eq!(status(&send(port, b"GET /a HTTP/1.1\r\n\r\n")), 200);
    }

    #[test]
    fn clients_that_vanish_do_no_harm() {
        let port = echo(Limits::default());
        for _ in 0..50 {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
            let _ = stream.write_all(b"POST /a HTTP/1.1\r\nContent-Length: 9\r\n\r\nxx");
        }
        std::thread::sleep(Duration::from_millis(600));
        assert_eq!(status(&send(port, b"GET /a HTTP/1.1\r\n\r\n")), 200);
    }
}
