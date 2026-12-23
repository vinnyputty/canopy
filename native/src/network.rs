//! Whether this computer is on a network at all.

/// False only when no interface could reach a provider. Being on a network doesn't mean the
/// provider answers.
pub fn online() -> bool {
    interfaces().is_none_or(|all| all.into_iter().any(reaches_out))
}

type Interface = (libc::c_int, Option<std::net::IpAddr>);

/// The flags and address of each interface, unless the system won't tell.
fn interfaces() -> Option<Vec<Interface>> {
    let mut list = std::ptr::null_mut();
    // SAFETY: `list` receives a linked list that stays valid until it is freed below.
    if unsafe { libc::getifaddrs(&mut list) } != 0 {
        return None;
    }
    let mut found = vec![];
    let mut next = list;
    while !next.is_null() {
        // SAFETY: a non-null entry of the list points to an initialized `ifaddrs`.
        let entry = unsafe { &*next };
        // SAFETY: the address is null or matches the family it names.
        found.push((entry.ifa_flags as _, unsafe { address(entry.ifa_addr) }));
        next = entry.ifa_next;
    }
    // SAFETY: `list` came from `getifaddrs` and is freed once.
    unsafe { libc::freeifaddrs(list) };
    Some(found)
}

fn reaches_out((flags, address): Interface) -> bool {
    let running = libc::IFF_UP | libc::IFF_RUNNING;
    flags & running == running
        && flags & libc::IFF_LOOPBACK == 0
        && address.is_some_and(leaves_the_link)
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
    fn only_a_running_interface_with_an_address_reaches_out() {
        let running = libc::IFF_UP | libc::IFF_RUNNING;
        let address = "192.168.1.20".parse().ok();
        for (flags, address, expected) in [
            (running, address, true),
            (running, None, false),
            (running, "fe80::1".parse().ok(), false),
            (libc::IFF_UP, address, false),
            (libc::IFF_RUNNING, address, false),
            (running | libc::IFF_LOOPBACK, address, false),
        ] {
            assert_eq!(reaches_out((flags, address)), expected, "{flags:x} {address:?}");
        }
    }

    #[test]
    fn this_computer_lists_its_own_address() {
        let own = Some(std::net::Ipv4Addr::LOCALHOST.into());
        let all = interfaces().unwrap();
        let (flags, _) = all.iter().find(|(_, address)| *address == own).unwrap();
        assert_ne!(flags & libc::IFF_LOOPBACK, 0);
    }
}
