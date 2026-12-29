//! HTTPS GET through WinHTTP (the system proxy and Windows' TLS), so the updater needs no
//! HTTP crate. Blocking: call from a worker thread.

use crate::wide::to_wide;
use core::ffi::c_void;
use std::time::{Duration, Instant};
use windows_core::PCWSTR;

// WinHTTP is loaded on first use rather than statically imported: a static import maps and
// validates winhttp.dll on every launch even though only a background update check or the
// feedback form ever calls it. Nothing on the startup path waits for it.
windows_core::link!("kernel32.dll" "system" fn LoadLibraryW(lpfilename : *const u16) -> *mut c_void);
windows_core::link!("kernel32.dll" "system" fn GetProcAddress(hmodule : *mut c_void, lpprocname : *const u8) -> *const c_void);

struct WinHttp {
    _module: *mut c_void,
    open: unsafe extern "system" fn(PCWSTR, u32, PCWSTR, PCWSTR, u32) -> *mut c_void,
    connect: unsafe extern "system" fn(*mut c_void, PCWSTR, u16, u32) -> *mut c_void,
    open_request: unsafe extern "system" fn(
        *mut c_void,
        PCWSTR,
        PCWSTR,
        PCWSTR,
        PCWSTR,
        *const PCWSTR,
        u32,
    ) -> *mut c_void,
    set_timeouts: unsafe extern "system" fn(*mut c_void, i32, i32, i32, i32) -> i32,
    send_request:
        unsafe extern "system" fn(*mut c_void, PCWSTR, u32, *const c_void, u32, u32, usize) -> i32,
    receive_response: unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32,
    query_headers:
        unsafe extern "system" fn(*mut c_void, u32, PCWSTR, *mut c_void, *mut u32, *mut u32) -> i32,
    read_data: unsafe extern "system" fn(*mut c_void, *mut c_void, u32, *mut u32) -> i32,
    close_handle: unsafe extern "system" fn(*mut c_void) -> i32,
}
// SAFETY: the module handle and entry-point pointers never change after initialisation.
unsafe impl Send for WinHttp {}
unsafe impl Sync for WinHttp {}

fn winhttp() -> Option<&'static WinHttp> {
    use std::sync::OnceLock;
    static LOADER: OnceLock<Option<WinHttp>> = OnceLock::new();
    LOADER
        .get_or_init(|| unsafe {
            const DLL_NAME: &[u16] = &[119, 105, 110, 104, 116, 116, 112, 46, 100, 108, 108, 0];
            let module = LoadLibraryW(DLL_NAME.as_ptr());
            if module.is_null() {
                return None;
            }
            macro_rules! sym {
                ($name:literal, $ty:ty) => {{
                    let raw = GetProcAddress(module, concat!($name, "\0").as_ptr());
                    if raw.is_null() {
                        return None;
                    }
                    std::mem::transmute::<*const c_void, $ty>(raw)
                }};
            }
            Some(WinHttp {
                _module: module,
                open: sym!(
                    "WinHttpOpen",
                    unsafe extern "system" fn(PCWSTR, u32, PCWSTR, PCWSTR, u32) -> *mut c_void
                ),
                connect: sym!(
                    "WinHttpConnect",
                    unsafe extern "system" fn(*mut c_void, PCWSTR, u16, u32) -> *mut c_void
                ),
                open_request: sym!(
                    "WinHttpOpenRequest",
                    unsafe extern "system" fn(
                        *mut c_void,
                        PCWSTR,
                        PCWSTR,
                        PCWSTR,
                        PCWSTR,
                        *const PCWSTR,
                        u32,
                    ) -> *mut c_void
                ),
                set_timeouts: sym!(
                    "WinHttpSetTimeouts",
                    unsafe extern "system" fn(*mut c_void, i32, i32, i32, i32) -> i32
                ),
                send_request: sym!(
                    "WinHttpSendRequest",
                    unsafe extern "system" fn(
                        *mut c_void,
                        PCWSTR,
                        u32,
                        *const c_void,
                        u32,
                        u32,
                        usize,
                    ) -> i32
                ),
                receive_response: sym!(
                    "WinHttpReceiveResponse",
                    unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32
                ),
                query_headers: sym!(
                    "WinHttpQueryHeaders",
                    unsafe extern "system" fn(
                        *mut c_void,
                        u32,
                        PCWSTR,
                        *mut c_void,
                        *mut u32,
                        *mut u32,
                    ) -> i32
                ),
                read_data: sym!(
                    "WinHttpReadData",
                    unsafe extern "system" fn(*mut c_void, *mut c_void, u32, *mut u32) -> i32
                ),
                close_handle: sym!(
                    "WinHttpCloseHandle",
                    unsafe extern "system" fn(*mut c_void) -> i32
                ),
            })
        })
        .as_ref()
}

#[allow(non_snake_case)]
unsafe fn WinHttpOpen(
    agent: PCWSTR,
    access: u32,
    proxy: PCWSTR,
    bypass: PCWSTR,
    flags: u32,
) -> *mut c_void {
    // SAFETY: the caller passes the same arguments the static import took; the loader is
    // resolved from the real winhttp.dll exports.
    match winhttp() {
        Some(loader) => unsafe { (loader.open)(agent, access, proxy, bypass, flags) },
        None => core::ptr::null_mut(),
    }
}

#[allow(non_snake_case)]
unsafe fn WinHttpConnect(
    session: *mut c_void,
    server: PCWSTR,
    port: u16,
    reserved: u32,
) -> *mut c_void {
    // SAFETY: as WinHttpOpen.
    match winhttp() {
        Some(loader) => unsafe { (loader.connect)(session, server, port, reserved) },
        None => core::ptr::null_mut(),
    }
}

#[allow(non_snake_case)]
unsafe fn WinHttpOpenRequest(
    connect: *mut c_void,
    verb: PCWSTR,
    object: PCWSTR,
    version: PCWSTR,
    referrer: PCWSTR,
    accept: *const PCWSTR,
    flags: u32,
) -> *mut c_void {
    // SAFETY: as WinHttpOpen.
    match winhttp() {
        Some(loader) => unsafe {
            (loader.open_request)(connect, verb, object, version, referrer, accept, flags)
        },
        None => core::ptr::null_mut(),
    }
}

#[allow(non_snake_case)]
unsafe fn WinHttpSetTimeouts(
    handle: *mut c_void,
    resolve: i32,
    connect: i32,
    send: i32,
    receive: i32,
) -> i32 {
    // SAFETY: as WinHttpOpen.
    match winhttp() {
        Some(loader) => unsafe { (loader.set_timeouts)(handle, resolve, connect, send, receive) },
        None => 0,
    }
}

#[allow(non_snake_case)]
unsafe fn WinHttpSendRequest(
    request: *mut c_void,
    headers: PCWSTR,
    headers_len: u32,
    optional: *const c_void,
    optional_len: u32,
    total_len: u32,
    context: usize,
) -> i32 {
    // SAFETY: as WinHttpOpen.
    match winhttp() {
        Some(loader) => unsafe {
            (loader.send_request)(
                request,
                headers,
                headers_len,
                optional,
                optional_len,
                total_len,
                context,
            )
        },
        None => 0,
    }
}

#[allow(non_snake_case)]
unsafe fn WinHttpReceiveResponse(request: *mut c_void, reserved: *mut c_void) -> i32 {
    // SAFETY: as WinHttpOpen.
    match winhttp() {
        Some(loader) => unsafe { (loader.receive_response)(request, reserved) },
        None => 0,
    }
}

#[allow(non_snake_case)]
unsafe fn WinHttpQueryHeaders(
    request: *mut c_void,
    info: u32,
    name: PCWSTR,
    buffer: *mut c_void,
    len: *mut u32,
    index: *mut u32,
) -> i32 {
    // SAFETY: as WinHttpOpen.
    match winhttp() {
        Some(loader) => unsafe { (loader.query_headers)(request, info, name, buffer, len, index) },
        None => 0,
    }
}

#[allow(non_snake_case)]
unsafe fn WinHttpReadData(
    request: *mut c_void,
    buffer: *mut c_void,
    to_read: u32,
    read: *mut u32,
) -> i32 {
    // SAFETY: as WinHttpOpen.
    match winhttp() {
        Some(loader) => unsafe { (loader.read_data)(request, buffer, to_read, read) },
        None => 0,
    }
}

#[allow(non_snake_case)]
unsafe fn WinHttpCloseHandle(handle: *mut c_void) -> i32 {
    // SAFETY: as WinHttpOpen.
    match winhttp() {
        Some(loader) => unsafe { (loader.close_handle)(handle) },
        None => 0,
    }
}

const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;
/// WinHTTP's timeouts apply per operation; a server trickling bytes still has to finish.
const TOTAL_TIME: Duration = Duration::from_secs(600);

/// The calling thread's last error; WinHTTP's own codes (12xxx) have no system text, so
/// `Display` shows the code.
fn last_error(what: &str) -> String {
    format!("{what}: {}", windows_core::Error::from_thread())
}

struct Handle(*mut c_void);

impl Handle {
    fn new(raw: *mut c_void, what: &str) -> Result<Self, String> {
        if raw.is_null() {
            Err(last_error(what))
        } else {
            Ok(Self(raw))
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: a handle WinHTTP returned and nobody else closes.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn check(ok: i32, what: &str) -> Result<(), String> {
    if ok != 0 {
        Ok(())
    } else {
        Err(last_error(what))
    }
}

/// `https://host[:port]/path`; plain `http://` only for local test servers.
fn split_url(url: &str) -> Result<(bool, &str, u16, &str), String> {
    let (secure, rest) = match url.split_once("://") {
        Some(("https", rest)) => (true, rest),
        Some(("http", rest)) if rest.starts_with("127.0.0.1:") => (false, rest),
        _ => return Err(format!("unsupported address {url}")),
    };
    let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (
            host,
            port.parse().map_err(|_| format!("bad port in {url}"))?,
        ),
        None => (authority, if secure { 443 } else { 80 }),
    };
    if host.is_empty() {
        return Err(format!("no host in {url}"));
    }
    Ok((secure, host, port, if path.is_empty() { "/" } else { path }))
}

/// GETs `url` (following redirects) and returns the body of a 200 response, at most `limit`
/// bytes. `headers` are extra request lines such as `Accept: …`, separated by `\r\n`.
pub fn get(url: &str, user_agent: &str, headers: &str, limit: usize) -> Result<Vec<u8>, String> {
    let started = Instant::now();
    let (secure, host, port, path) = split_url(url)?;
    let (agent, host, path) = (to_wide(user_agent), to_wide(host), to_wide(path));
    let verb = to_wide("GET");
    // SAFETY: the wide strings outlive the calls; handles close in reverse order on drop.
    unsafe {
        let session = Handle::new(
            WinHttpOpen(
                PCWSTR(agent.as_ptr()),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            ),
            "WinHttpOpen",
        )?;
        check(
            WinHttpSetTimeouts(session.0, 15_000, 15_000, 30_000, 30_000),
            "WinHttpSetTimeouts",
        )?;
        let connection = Handle::new(
            WinHttpConnect(session.0, PCWSTR(host.as_ptr()), port, 0),
            "WinHttpConnect",
        )?;
        let request = Handle::new(
            WinHttpOpenRequest(
                connection.0,
                PCWSTR(verb.as_ptr()),
                PCWSTR(path.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                core::ptr::null(),
                if secure { WINHTTP_FLAG_SECURE } else { 0 },
            ),
            "WinHttpOpenRequest",
        )?;
        let extra = to_wide(headers);
        let (extra_ptr, extra_len) = if headers.is_empty() {
            (PCWSTR::null(), 0)
        } else {
            (PCWSTR(extra.as_ptr()), u32::MAX)
        };
        check(
            WinHttpSendRequest(request.0, extra_ptr, extra_len, core::ptr::null(), 0, 0, 0),
            "WinHttpSendRequest",
        )?;
        check(
            WinHttpReceiveResponse(request.0, core::ptr::null_mut()),
            "WinHttpReceiveResponse",
        )?;
        let mut status = 0u32;
        let mut size = size_of::<u32>() as u32;
        check(
            WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                (&mut status as *mut u32).cast(),
                &mut size,
                core::ptr::null_mut(),
            ),
            "WinHttpQueryHeaders",
        )?;
        if status != 200 {
            return Err(format!("HTTP {status} from {url}"));
        }
        let mut body = Vec::new();
        let mut chunk = vec![0u8; 64 * 1024];
        loop {
            let mut read = 0u32;
            check(
                WinHttpReadData(
                    request.0,
                    chunk.as_mut_ptr().cast(),
                    chunk.len() as u32,
                    &mut read,
                ),
                "WinHttpReadData",
            )?;
            if read == 0 {
                return Ok(body);
            }
            body.extend_from_slice(&chunk[..read as usize]);
            if body.len() > limit {
                return Err(format!("{url} is larger than {limit} bytes"));
            }
            if started.elapsed() > TOTAL_TIME {
                return Err(format!("{url} took longer than {} s", TOTAL_TIME.as_secs()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    /// Serves `responses` in order, one connection each, on a local port.
    fn serve(responses: Vec<String>) -> u16 {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for response in responses {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0u8; 4096];
                let _ = stream.read(&mut request);
                stream.write_all(response.as_bytes()).unwrap();
            }
        });
        port
    }

    fn response(status: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[test]
    fn gets_a_body_and_rejects_errors_and_oversized_bodies() {
        let port = serve(vec![
            response("200 OK", "hello"),
            response("404 Not Found", "missing"),
            response("200 OK", "0123456789"),
        ]);
        let url = format!("http://127.0.0.1:{port}/latest");
        assert_eq!(
            get(&url, "PecoFence-test", "Accept: text/plain", 100).unwrap(),
            b"hello"
        );
        assert!(
            get(&url, "PecoFence-test", "", 100)
                .unwrap_err()
                .contains("HTTP 404")
        );
        assert!(
            get(&url, "PecoFence-test", "", 4)
                .unwrap_err()
                .contains("larger")
        );
    }

    #[test]
    fn only_https_and_local_test_servers_are_allowed() {
        assert_eq!(
            split_url("https://api.github.com/repos/x/y").unwrap(),
            (true, "api.github.com", 443, "/repos/x/y")
        );
        assert_eq!(
            split_url("http://127.0.0.1:8080").unwrap(),
            (false, "127.0.0.1", 8080, "/")
        );
        assert!(split_url("http://example.com/").is_err());
        assert!(split_url("file:///C:/x").is_err());
    }
}
