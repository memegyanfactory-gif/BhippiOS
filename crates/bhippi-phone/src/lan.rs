//! Which addresses the phone server may listen on and accept from: private
//! IPv4 networks only (RFC 1918 and link-local), loopback for tests and the
//! smoke run. Public, carrier-grade NAT, multicast and IPv6 global
//! addresses are refused, so the server is never reachable from the
//! internet even on a PC with a public address.

use std::net::{IpAddr, Ipv4Addr, UdpSocket};

/// Whether `ip` is on a private LAN (10/8, 172.16/12, 192.168/16, or
/// link-local 169.254/16; IPv6 unique-local fc00::/7 and link-local fe80::/10).
pub fn is_private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_private_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_private_v4(v4);
            }
            let first = v6.segments()[0];
            (first & 0xfe00) == 0xfc00 || (first & 0xffc0) == 0xfe80
        }
    }
}

fn is_private_v4(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    a == 10
        || (a == 172 && (16..=31).contains(&b))
        || (a == 192 && b == 168)
        || (a == 169 && b == 254)
}

/// Whether a peer at `ip` may talk to the server: private, or loopback when
/// the server allows it (tests, the smoke run).
pub fn peer_allowed(ip: IpAddr, allow_loopback: bool) -> bool {
    let ip = match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        v4 => v4,
    };
    is_private(ip) || (allow_loopback && ip.is_loopback())
}

/// The addresses to listen on, out of every interface address: private IPv4
/// only, sorted with `preferred` first and without duplicates.
pub fn listen_addresses(all: &[IpAddr], preferred: Option<IpAddr>) -> Vec<Ipv4Addr> {
    let mut out: Vec<Ipv4Addr> = all
        .iter()
        .filter_map(|ip| match ip {
            IpAddr::V4(v4) if is_private_v4(*v4) && !v4.is_loopback() => Some(*v4),
            _ => None,
        })
        .collect();
    out.sort();
    out.dedup();
    // Link-local (no DHCP) last: a phone is almost never on it.
    out.sort_by_key(|ip| ip.octets()[0] == 169);
    if let Some(IpAddr::V4(p)) = preferred
        && let Some(at) = out.iter().position(|ip| *ip == p)
    {
        let p = out.remove(at);
        out.insert(0, p);
    }
    out
}

/// Every address of this PC's network interfaces.
pub fn interface_addresses() -> Vec<IpAddr> {
    if_addrs::get_if_addrs()
        .map(|list| list.into_iter().map(|i| i.ip()).collect())
        .unwrap_or_default()
}

/// The address this PC uses for its default route: a UDP socket
/// "connected" to a public address picks it, and nothing is sent.
pub fn default_route_address() -> Option<IpAddr> {
    let socket = UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    socket.connect(("192.0.2.1", 9)).ok()?;
    socket.local_addr().ok().map(|a| a.ip())
}

/// The private addresses to listen on now, the default route's first.
pub fn current() -> Vec<Ipv4Addr> {
    listen_addresses(&interface_addresses(), default_route_address())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn private_ranges_are_recognised() {
        for good in ["10.0.0.5", "172.16.0.1", "172.31.255.254", "192.168.1.23", "169.254.3.4"] {
            assert!(is_private(ip(good)), "{good}");
        }
        for bad in [
            "8.8.8.8",
            "172.15.0.1",
            "172.32.0.1",
            "100.64.0.1",
            "127.0.0.1",
            "224.0.0.1",
            "0.0.0.0",
            "255.255.255.255",
            "192.169.1.1",
            "2001:4860::1",
            "::1",
        ] {
            assert!(!is_private(ip(bad)), "{bad}");
        }
        assert!(is_private(ip("fd12:3456::1")));
        assert!(is_private(ip("fe80::1")));
        assert!(is_private(ip("::ffff:192.168.0.9")));
    }

    #[test]
    fn peers_are_private_or_allowed_loopback() {
        assert!(peer_allowed(ip("192.168.0.10"), false));
        assert!(!peer_allowed(ip("127.0.0.1"), false));
        assert!(peer_allowed(ip("127.0.0.1"), true));
        assert!(peer_allowed(ip("::ffff:127.0.0.1"), true));
        assert!(!peer_allowed(ip("203.0.113.9"), true));
        assert!(!peer_allowed(ip("100.100.1.1"), true), "carrier-grade NAT is not a LAN");
    }

    #[test]
    fn only_private_ipv4_is_listened_on_with_the_default_route_first() {
        let all = [
            ip("127.0.0.1"),
            ip("203.0.113.7"),
            ip("172.20.1.1"),
            ip("192.168.1.23"),
            ip("169.254.10.10"),
            ip("fe80::1"),
            ip("192.168.1.23"),
            ip("10.0.0.2"),
        ];
        let out = listen_addresses(&all, Some(ip("192.168.1.23")));
        assert_eq!(
            out,
            vec![
                "192.168.1.23".parse::<Ipv4Addr>().unwrap(),
                "10.0.0.2".parse().unwrap(),
                "172.20.1.1".parse().unwrap(),
                "169.254.10.10".parse().unwrap(),
            ]
        );
        // A public default route is not listened on.
        let out = listen_addresses(&all, Some(ip("203.0.113.7")));
        assert!(!out.contains(&"203.0.113.7".parse().unwrap()));
        assert!(listen_addresses(&[ip("8.8.8.8"), ip("::1")], None).is_empty());
    }
}
