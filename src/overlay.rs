//! Fixed loopback routes for the OBS browser source. No filesystem access.
pub mod card;
use std::{
    io::{self, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
pub const URL: &str = "http://127.0.0.1:17846/rank";
const HTML: &[u8] = include_bytes!("../assets/rank.html");
macro_rules! icons {
 ($($tier:literal),*)=>{[$((concat!("/emblems/emblem-",$tier,".png"),include_bytes!(concat!("../assets/emblems/emblem-",$tier,".png")) as &[u8])),*]};
}
const ICONS: [(&str, &[u8]); 10] = icons!(
    "iron",
    "bronze",
    "silver",
    "gold",
    "platinum",
    "emerald",
    "diamond",
    "master",
    "grandmaster",
    "challenger"
);

pub struct Server {
    pub data: Arc<Mutex<String>>,
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}
impl Server {
    pub fn start(port: u16) -> io::Result<Self> {
        let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], port)))?;
        let addr = listener.local_addr()?;
        let data = Arc::new(Mutex::new("{}".to_owned()));
        let stop = Arc::new(AtomicBool::new(false));
        let (state, done) = (data.clone(), stop.clone());
        let handle = thread::Builder::new().spawn(move || {
            while !done.load(Ordering::Acquire) {
                let Ok((socket, _)) = listener.accept() else {
                    break;
                };
                if done.load(Ordering::Acquire) {
                    break;
                }
                let _ = respond(socket, &state);
            }
        })?;
        Ok(Self {
            data,
            addr,
            stop,
            handle: Some(handle),
        })
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = TcpStream::connect_timeout(&self.addr, Duration::from_millis(300));
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn respond(mut socket: TcpStream, data: &Mutex<String>) -> io::Result<()> {
    let timeout = Duration::from_millis(500);
    socket.set_write_timeout(Some(timeout))?;
    socket.set_read_timeout(Some(timeout))?;
    let start = Instant::now();
    let mut buf = [0; 8192];
    let mut used = 0;
    let end = loop {
        let n = socket.read(&mut buf[used..])?;
        if n == 0 || start.elapsed() > timeout {
            return Ok(());
        }
        used += n;
        if let Some(end) = buf[..used].windows(4).position(|w| w == b"\r\n\r\n") {
            break end;
        }
    };
    let Ok(header) = std::str::from_utf8(&buf[..end]) else {
        return Ok(());
    };
    let mut lines = header.split("\r\n");
    let mut req = lines.next().unwrap_or_default().split_whitespace();
    let method = req.next();
    let path = req
        .next()
        .unwrap_or_default()
        .split('?')
        .next()
        .unwrap_or_default();
    let mut hosts = lines
        .filter_map(|l| l.split_once(':'))
        .filter(|(k, _)| k.eq_ignore_ascii_case("host"))
        .map(|(_, v)| v.trim());
    if method != Some("GET")
        || hosts.next() != Some(socket.local_addr()?.to_string().as_str())
        || hosts.next().is_some()
    {
        return socket.write_all(
            b"HTTP/1.1 403 Forbidden\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
        );
    }
    let snapshot;
    let (mime, body) = match path {
        "/rank" | "/sample" => ("text/html; charset=utf-8", HTML),
        "/data" => {
            snapshot = data.lock().unwrap().clone();
            ("application/json", snapshot.as_bytes())
        }
        _ => match ICONS.iter().find(|(url, _)| *url == path) {
            Some((_, bytes)) => ("image/png", *bytes),
            None => {
                return socket.write_all(
                    b"HTTP/1.1 404 Not Found\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
                );
            }
        },
    };
    write!(
        socket,
        "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nCross-Origin-Resource-Policy: same-origin\r\nContent-Security-Policy: default-src 'self'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; frame-ancestors 'none'\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    socket.write_all(body)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fixed_routes_only() {
        let server = Server::start(0).unwrap();
        let client = reqwest::blocking::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(2))
            .build()
            .unwrap();
        let get = |path: &str| client.get(format!("http://{}{path}", server.addr));
        for path in ["/rank", "/sample"] {
            assert_eq!(get(path).send().unwrap().bytes().unwrap().as_ref(), HTML)
        }
        for tier in crate::rank::TIERS {
            let response = get(&format!("/emblems/emblem-{}.png", tier.to_lowercase()))
                .send()
                .unwrap();
            assert!(response.bytes().unwrap().starts_with(b"\x89PNG"));
        }
        assert_eq!(get("/data").send().unwrap().text().unwrap(), "{}");
        assert_eq!(
            get("/data")
                .header("Host", "example.org")
                .send()
                .unwrap()
                .status(),
            403
        );
        assert_eq!(get("/settings.json").send().unwrap().status(), 404);
        let addr = server.addr;
        drop(server);
        assert!(TcpStream::connect(addr).is_err());
    }
}
