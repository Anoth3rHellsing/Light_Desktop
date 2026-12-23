//! Quién está al otro lado de una conexión local. En un equipo con varias cuentas abiertas,
//! 127.0.0.1 es el mismo para todas: aquí solo se atiende a la de esta sesión.

use std::net::SocketAddrV4;

/// Una conexión, vista desde uno de sus dos extremos.
#[derive(Clone, Copy, Debug)]
pub struct Row {
    pub local: SocketAddrV4,
    pub remote: SocketAddrV4,
    /// 0: el programa que la abrió ya la ha soltado.
    pub pid: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Client {
    Process(u32),
    /// Ya no espera respuesta.
    Gone,
    /// La conexión sigue viva, pero Windows no dice de quién es (una máquina virtual, por ejemplo).
    Unknown,
}

pub fn client(rows: &[Row], client: SocketAddrV4, server: SocketAddrV4) -> Client {
    let find = |local, remote| rows.iter().find(|row| row.local == local && row.remote == remote).map(|row| row.pid);
    match (find(client, server), find(server, client)) {
        (Some(0), _) => Client::Gone,
        (Some(pid), _) => Client::Process(pid),
        (None, Some(pid)) if pid != 0 => Client::Unknown,
        (None, _) => Client::Gone,
    }
}

/// Lo que se sabe del proceso: de quién es (si se deja mirar) y en qué sesión está.
#[derive(Clone, Copy, Debug)]
pub struct Process<'a> {
    pub user: Option<&'a str>,
    pub session: Option<u32>,
}

pub fn welcome(process: Process, own: Process) -> bool {
    match (process.user, own.user) {
        // El propio Windows: puede lo que quiera de todas formas.
        (Some("S-1-5-18" | "S-1-5-19" | "S-1-5-20"), _) => true,
        (Some(user), Some(own)) => user == own,
        // No se deja mirar: vale si está en esta misma sesión (abierto como administrador) o es un
        // servicio.
        _ => process.session.is_none_or(|session| session == 0 || Some(session) == own.session),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(port: u16) -> SocketAddrV4 {
        SocketAddrV4::new(std::net::Ipv4Addr::LOCALHOST, port)
    }

    #[test]
    fn finds_who_is_on_the_other_side() {
        let row = |local, remote, pid| Row { local: at(local), remote: at(remote), pid };
        let rows = [row(1000, 50, 7), row(50, 1000, 1), row(1001, 50, 0), row(50, 1001, 1), row(50, 1002, 1), row(1003, 51, 9)];
        assert_eq!(client(&rows, at(1000), at(50)), Client::Process(7));
        assert_eq!(client(&rows, at(1001), at(50)), Client::Gone);
        assert_eq!(client(&rows, at(1002), at(50)), Client::Unknown);
        // El mismo puerto hablando con otro programa no cuenta.
        assert_eq!(client(&rows, at(1003), at(50)), Client::Gone);
    }

    #[test]
    fn only_this_session_is_welcome() {
        let who = |user, session| Process { user, session: Some(session) };
        let own = who(Some("S-1-5-21-1-1001"), 2);
        for (process, expected) in [
            (who(Some("S-1-5-21-1-1001"), 2), true),
            (who(Some("S-1-5-21-1-1001"), 3), true),
            (who(Some("S-1-5-21-1-1002"), 2), false),
            (who(Some("S-1-5-21-1-1002"), 3), false),
            (who(Some("S-1-5-18"), 0), true),
            (who(None, 2), true),
            (who(None, 0), true),
            (who(None, 3), false),
            (Process { user: None, session: None }, true),
        ] {
            assert_eq!(welcome(process, own), expected, "{process:?}");
        }
    }
}
