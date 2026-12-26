// Copyright 2022-2026 Tobias Anker <tobias.anker@kitsunemimi.moe>

// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at

//     http://www.apache.org/licenses/LICENSE-2.0

// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! Interface of the storage network, over which the NFS-exports of the onsen-hosts are mounted.
//!
//! The interface is moved into the network-namespace of sakura and neko from the outside, like the
//! underlay of the gateways, so it may not be there yet, when sakura starts.

use std::time::Duration;

/// Flag of a route in `/proc/net/route`, which is up
const RTF_UP: u32 = 0x0001;

/// Interval between two checks of the interface
const WAIT_INTERVAL: Duration = Duration::from_secs(1);

/// Waits, until an interface is up and has an IPv4-address.
///
/// The interface counts as ready, as soon as the kernel has a route over it, which it adds for the
/// subnet of every IPv4-address of an interface, which is up. Without it, the NFS-mounts of the
/// volumes would go over another interface or fail.
///
/// # Arguments
/// * `iface` - Name of the interface
pub fn wait_for_interface(iface: &str) {
    log::info!("Waiting for the interface '{iface}' of the storage network and its address ...");
    loop {
        match std::fs::read_to_string("/proc/net/route") {
            Ok(routes) if has_route(&routes, iface) => break,
            Ok(_) => {}
            Err(e) => log::warn!("Failed to read the routes: {e}"),
        }
        std::thread::sleep(WAIT_INTERVAL);
    }
    log::info!("The interface '{iface}' of the storage network is ready");
}

/// Checks, if a routing-table in the format of `/proc/net/route` has a route over an interface,
/// which is up.
///
/// # Arguments
/// * `routes` - Content of the routing-table
/// * `iface` - Name of the interface
///
/// # Returns
/// True, if at least one route over the interface is up.
fn has_route(routes: &str, iface: &str) -> bool {
    routes.lines().skip(1).any(|line| {
        let mut fields = line.split_whitespace();
        let name = fields.next();
        // the fourth field are the flags in hex
        let flags = fields
            .nth(2)
            .and_then(|flags| u32::from_str_radix(flags, 16).ok())
            .unwrap_or(0);
        name == Some(iface) && flags & RTF_UP != 0
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROUTES: &str = "\
Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT
eth0\t00000000\t010011AC\t0003\t0\t0\t0\t00000000\t0\t0\t0
eth0\t000011AC\t00000000\t0001\t0\t0\t0\t0000FFFF\t0\t0\t0
storage0\t000020AC\t00000000\t0001\t0\t0\t0\t00FFFFFF\t0\t0\t0
down0\t000021AC\t00000000\t0000\t0\t0\t0\t00FFFFFF\t0\t0\t0
";

    #[test]
    fn test_has_route() {
        assert!(has_route(ROUTES, "storage0"));
        assert!(has_route(ROUTES, "eth0"));
        // a route, which is not up, doesn't count
        assert!(!has_route(ROUTES, "down0"));
        // an interface without address has no route
        assert!(!has_route(ROUTES, "underlay0"));
        // the header is no route
        assert!(!has_route(ROUTES, "Iface"));
        assert!(!has_route("", "storage0"));
    }
}
