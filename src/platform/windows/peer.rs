//! De quién es cada conexión local (ver `mcp::peer`).

use super::admin::process_user;
use crate::mcp::peer::{client, welcome, Client, Process, Row};
use std::ffi::c_void;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use windows::Win32::Foundation::{CloseHandle, ERROR_INSUFFICIENT_BUFFER, NO_ERROR};
use windows::Win32::NetworkManagement::IpHelper::{GetExtendedTcpTable, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_ALL};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

fn connections() -> Option<Vec<Row>> {
    const AF_INET: u32 = 2;
    let mut size = 32 * 1024u32;
    // Entre que dice cuánto ocupa y se vuelve a pedir puede haber crecido.
    for _ in 0..5 {
        let mut table = vec![0u32; size as usize / 4 + 1];
        let result = unsafe { GetExtendedTcpTable(Some(table.as_mut_ptr() as *mut c_void), &mut size, false, AF_INET, TCP_TABLE_OWNER_PID_ALL, 0) };
        if result == ERROR_INSUFFICIENT_BUFFER.0 {
            size += 4096;
            continue;
        }
        if result != NO_ERROR.0 {
            return None;
        }
        // Primero cuántas hay y luego las filas, todas de números de 4 bytes.
        let per_row = std::mem::size_of::<MIB_TCPROW_OWNER_PID>() / 4;
        let end = |addr: u32, port: u32| SocketAddrV4::new(Ipv4Addr::from(addr.to_ne_bytes()), u16::from_be(port as u16));
        let rows = table[1..].chunks_exact(per_row).take(table[0] as usize);
        return Some(rows.map(|row| Row { local: end(row[1], row[2]), remote: end(row[3], row[4]), pid: row[5] }).collect());
    }
    None
}

fn session(pid: u32) -> Option<u32> {
    let mut session = 0;
    unsafe { ProcessIdToSessionId(pid, &mut session) }.ok().map(|_| session)
}

/// ¿La abrió alguien de esta sesión? Si Windows no sabe decirlo, se atiende.
pub fn own_client(from: SocketAddr, here: SocketAddr) -> bool {
    let (SocketAddr::V4(from), SocketAddr::V4(here)) = (from, here) else { return true };
    let Some(rows) = connections() else { return true };
    let pid = match client(&rows, from, here) {
        Client::Process(pid) => pid,
        Client::Gone => return false,
        Client::Unknown => return true,
    };
    unsafe {
        let user = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok().and_then(|process| {
            let user = process_user(process);
            let _ = CloseHandle(process);
            user
        });
        let own = process_user(GetCurrentProcess());
        welcome(Process { user: user.as_deref(), session: session(pid) }, Process { user: own.as_deref(), session: session(GetCurrentProcessId()) })
    }
}
