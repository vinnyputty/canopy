//! Whether this computer is on a network at all.

/// False only when no interface could reach a provider. Being on a network doesn't mean the
/// provider answers.
pub fn online() -> bool {
    let mut list = std::ptr::null_mut();
    // SAFETY: `list` receives a linked list that stays valid until it is freed below.
    if unsafe { libc::getifaddrs(&mut list) } != 0 {
        return true;
    }
    let mut found = false;
    let mut next = list;
    while !next.is_null() && !found {
        // SAFETY: a non-null entry of the list points to an initialized `ifaddrs`.
        let entry = unsafe { &*next };
        let running = (libc::IFF_UP | libc::IFF_RUNNING) as u32;
        found = entry.ifa_flags & running == running
            && entry.ifa_flags & libc::IFF_LOOPBACK as u32 == 0
            // SAFETY: the address is null or matches the family it names.
            && unsafe { address(entry.ifa_addr) }.is_some_and(leaves_the_link);
        next = entry.ifa_next;
    }
    // SAFETY: `list` came from `getifaddrs` and is freed once.
    unsafe { libc::freeifaddrs(list) };
    found
}

/// # Safety
/// `address` must be null or point to a socket address of the family it names.
unsafe fn address(address: *const libc::sockaddr) -> Option<std::net::IpAddr> {
    if address.is_null() {
        return None;
    }
    // SAFETY: the caller promises that the structure matches the family.
    unsafe {
        match i32::from((*address).sa_family) {
            libc::AF_INET => {
                let v4 = &*address.cast::<libc::sockaddr_in>();
                Some(std::net::Ipv4Addr::from(u32::from_be(v4.sin_addr.s_addr)).into())
            }
            libc::AF_INET6 => {
                let v6 = &*address.cast::<libc::sockaddr_in6>();
                Some(std::net::Ipv6Addr::from(v6.sin6_addr.s6_addr).into())
            }
            _ => None,
        }
    }
}

/// Addresses that only work on the local link are there even with no network.
fn leaves_the_link(address: std::net::IpAddr) -> bool {
    match address {
        std::net::IpAddr::V4(v4) => !v4.is_link_local() && !v4.is_loopback(),
        std::net::IpAddr::V6(v6) => !v6.is_unicast_link_local() && !v6.is_loopback(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_addresses_beyond_the_link_count() {
        for (address, expected) in [
            ("192.168.1.20", true),
            ("2001:db8::1", true),
            ("169.254.7.7", false),
            ("fe80::1", false),
            ("127.0.0.1", false),
            ("::1", false),
        ] {
            assert_eq!(leaves_the_link(address.parse().unwrap()), expected, "{address}");
        }
    }

    #[test]
    fn matches_a_route_to_the_outside() {
        // Connecting a UDP socket sends nothing. It fails without a route.
        let routed = std::net::UdpSocket::bind("0.0.0.0:0")
            .and_then(|socket| socket.connect("192.0.2.1:9"))
            .is_ok();
        assert!(online() || !routed);
    }
}
