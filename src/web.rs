//! Serves the phone page and finds the address to serve it on.

use crate::config::which;
use crate::daemon::{ws_handler, Ctx};
use anyhow::{bail, Context, Result};
use axum::extract::{ConnectInfo, Request};
use axum::http::{header, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::path::PathBuf;

const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
connect-src 'self'; img-src 'self' data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

fn asset(mime: &'static str, body: impl IntoResponse) -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, mime),
            (header::CONTENT_SECURITY_POLICY, CSP),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::REFERRER_POLICY, "no-referrer"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        body,
    )
}

macro_rules! file {
    ($mime:literal, $path:literal) => {
        get(|| async { asset($mime, include_str!(concat!("../web/", $path))) })
    };
}

pub fn router(ctx: Ctx) -> Router {
    Router::new()
        .route("/", file!("text/html; charset=utf-8", "index.html"))
        .route("/app.js", file!("text/javascript; charset=utf-8", "app.js"))
        .route("/style.css", file!("text/css; charset=utf-8", "style.css"))
        .route(
            "/xterm.js",
            file!("text/javascript; charset=utf-8", "vendor/xterm.js"),
        )
        .route(
            "/addon-fit.js",
            file!("text/javascript; charset=utf-8", "vendor/addon-fit.js"),
        )
        .route(
            "/xterm.css",
            file!("text/css; charset=utf-8", "vendor/xterm.css"),
        )
        .route(
            "/i18n.json",
            get(|| async { asset("application/json", crate::i18n::for_web()) }),
        )
        .route("/ws", get(ws_handler))
        .with_state(ctx)
}

/// The local network this computer is in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lan {
    pub ip: Ipv4Addr,
    mask: Ipv4Addr,
}

impl Lan {
    fn contains(&self, ip: IpAddr) -> bool {
        let IpAddr::V4(ip) = ip.to_canonical() else {
            return false;
        };
        ip.to_bits() & self.mask.to_bits() == self.ip.to_bits() & self.mask.to_bits()
    }
}

/// Lets in only devices from the same local network. Binding to the address is not enough:
/// a packet for it may also arrive through a VPN or another interface.
pub fn only_from(app: Router, lan: Lan) -> Router {
    app.layer(middleware::from_fn(
        move |ConnectInfo(peer): ConnectInfo<SocketAddr>, req: Request, next: Next| async move {
            if lan.contains(peer.ip()) {
                next.run(req).await
            } else {
                Response::builder()
                    .status(StatusCode::FORBIDDEN)
                    .body(Default::default())
                    .unwrap_or_default()
            }
        },
    ))
}

/// Finds the local network. VPN tunnels and public addresses do not count.
pub fn lan() -> Result<Lan> {
    let found = interfaces();
    // Connecting a UDP socket sends nothing, it only makes the system choose a route.
    let default = UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| {
            s.connect("192.0.2.1:9")?;
            s.local_addr()
        })
        .map(|a| a.ip())
        .ok();
    choose(&found, default).context(later!(
        "No Wi-Fi or local network. Connect to it and the page will come up by itself"
    ))
}

/// The network with the default route wins. With a VPN on, that route leads into the tunnel,
/// so a physical adapter is preferred to the bridges of virtual machines and containers.
fn choose(found: &[(String, Lan)], default: Option<IpAddr>) -> Option<Lan> {
    let physical = |n: &str| ["en", "wl", "eth"].iter().any(|p| n.starts_with(p));
    found
        .iter()
        .find(|(_, l)| Some(IpAddr::V4(l.ip)) == default)
        .or_else(|| found.iter().find(|(n, _)| physical(n)))
        .or_else(|| found.first())
        .map(|(_, l)| *l)
}

fn interfaces() -> Vec<(String, Lan)> {
    let mut out = vec![];
    let mut head: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: the system fills the list; it is read only before freeifaddrs, and every pointer
    // is checked for null and for the IPv4 family before it is read as sockaddr_in.
    unsafe {
        if libc::getifaddrs(&mut head) != 0 {
            return out;
        }
        let v4 = |p: *const libc::sockaddr| {
            let a = p.cast::<libc::sockaddr_in>().read_unaligned();
            Ipv4Addr::from(u32::from_be(a.sin_addr.s_addr))
        };
        let mut at = head;
        while let Some(i) = at.as_ref() {
            at = i.ifa_next;
            let flags = i.ifa_flags as libc::c_int;
            let up = libc::IFF_UP | libc::IFF_RUNNING;
            if i.ifa_addr.is_null()
                || i.ifa_netmask.is_null()
                || (*i.ifa_addr).sa_family as libc::c_int != libc::AF_INET
                || flags & up != up
                || flags & (libc::IFF_LOOPBACK | libc::IFF_POINTOPOINT) != 0
            {
                continue;
            }
            let lan = Lan {
                ip: v4(i.ifa_addr),
                mask: v4(i.ifa_netmask),
            };
            if lan.ip.is_private() {
                let name = std::ffi::CStr::from_ptr(i.ifa_name);
                out.push((name.to_string_lossy().into_owned(), lan));
            }
        }
        libc::freeifaddrs(head);
    }
    out
}

/// What the phone needs to open the page at this address.
pub fn hint(url: &str) -> String {
    let ip = url
        .trim_start_matches("http://")
        .trim_end_matches('/')
        .parse::<SocketAddr>()
        .map(|a| a.ip());
    match ip {
        // Tailscale gives out addresses from 100.64.0.0/10.
        Ok(IpAddr::V4(ip)) if ip.octets()[0] == 100 && ip.octets()[1] & 0xc0 == 64 => {
            t!("The phone must be in your Tailscale network").to_string()
        }
        _ => t!("The phone must be on the same Wi-Fi as this computer").to_string(),
    }
}

/// The address of this computer in the Tailscale network.
pub async fn tailscale_ip() -> Result<IpAddr> {
    let exe = which("tailscale")
        .or_else(|| {
            let p = PathBuf::from("/Applications/Tailscale.app/Contents/MacOS/Tailscale");
            p.exists().then_some(p)
        })
        .context(later!("Tailscale not found. Install it from tailscale.com"))?;
    let out = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        tokio::process::Command::new(exe)
            .args(["status", "--json"])
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .context(later!("Tailscale does not respond"))??;
    let v: serde_json::Value = serde_json::from_slice(&out.stdout)
        .context(later!("Tailscale is not running. Open the app"))?;
    match v["BackendState"].as_str() {
        Some("Running") => {}
        Some("NeedsLogin") => bail!(later!("You are not signed in to Tailscale")),
        _ => bail!(later!(
            "Tailscale is off. Turn it on and the page will come up by itself"
        )),
    }
    v["Self"]["TailscaleIPs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|ip| ip.as_str()?.parse::<IpAddr>().ok())
        .find(IpAddr::is_ipv4)
        .context(later!("Tailscale gave this computer no address"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn net(ip: &str, mask: &str) -> Lan {
        Lan {
            ip: ip.parse().unwrap(),
            mask: mask.parse().unwrap(),
        }
    }

    #[test]
    fn only_same_network_is_let_in() {
        let l = net("192.168.0.189", "255.255.255.0");
        for (ip, ok) in [
            ("192.168.0.7", true),
            ("::ffff:192.168.0.7", true),
            ("192.168.1.7", false),
            ("100.96.72.25", false),
            ("fe80::1", false),
        ] {
            assert_eq!(l.contains(ip.parse().unwrap()), ok, "{ip}");
        }
    }

    #[test]
    fn wifi_is_chosen_even_with_vpn() {
        let vm = net("192.168.64.1", "255.255.255.0");
        let wifi = net("192.168.0.189", "255.255.255.0");
        let found = [("bridge100".to_string(), vm), ("en0".to_string(), wifi)];
        let ip = |s: &str| Some(s.parse().unwrap());
        assert_eq!(choose(&found, ip("192.168.0.189")), Some(wifi));
        assert_eq!(choose(&found, ip("100.69.27.126")), Some(wifi));
        assert_eq!(choose(&found, None), Some(wifi));
        assert_eq!(choose(&[], None), None);
    }
}
