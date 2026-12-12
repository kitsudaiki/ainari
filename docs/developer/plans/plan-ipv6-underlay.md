# Plan: IPv6 support for the underlay network

This plan makes it possible to run the underlay of the gateways (torii) over IPv6. It is written to
be worked through without any other context: everything needed is described here or referenced by
its path in this repository.

## 0. Rules for working on this plan

- **No commits, no pull requests.** `AI_POLICY.md` requires commit messages and pull requests to
  be written by a human. Leave all changes uncommitted in the working tree and end every step with
  a short summary of what was changed, so the human can review and commit it.
- **Code style**: match the surrounding code. Every Rust file starts with the Apache license
  header. Functions have doc comments with `# Arguments` and `# Returns`, as in the existing code.
- **Checks before a step counts as done** (as in `.github/workflows/build_test.yml`):
    - `cargo fmt`
    - `cargo clippy --all-targets --all-features`
    - `cargo test -p torii -- --test-threads=1`
    - `cargo test -p hanami -- --test-threads=1`
    - `cargo test -p izakaya -- --test-threads=1`
    - `cargo test -p torii_common -p ainari_api_structs`
    - the eBPF build of `torii-ebpf` (verifier errors only show up when the program is loaded, so
      start a torii after every change of the datapath)
    - `make lint-docs` (needs docker) for changed markdown
- **Breaking changes without migration path**: ainari is a prototype, all torii, hanami and
  izakaya are updated together. Change the eBPF map layout, API fields, config settings and
  database schemas directly. Don't write database migrations, conversions of persisted state
  (MLS state, routes), deprecated aliases or compatibility code for a mixed old/new deployment.
  Existing setups are redeployed with fresh databases.

## 1. Scope

**In scope**

- The *outer* headers of the tunnel (`underlay_iface`): Ethernet + IPv6 + UDP + VXLAN instead of
  Ethernet + IPv4 + UDP + VXLAN.
- The IPsec path (`ROUTE_ACTION_KERNEL`): ESP in tunnel mode with IPv6 outer addresses.
- The underlay-address as identity of a gateway (MLS `client_id`, `get_underlay_internal`, hanami).
- Config, API, databases, deployment (operator, kind, vagrant) and docs.

**Out of scope** (each one is a plan of its own)

- IPv6 inside the overlay (addresses of the VMs, routes, filters, ARP → NDP).
- IPv6 floating IPs and an IPv6 uplink (`uplink_iface`, `uplink_next_hop`).
- Mixed deployments: every gateway of one deployment uses the same address family on its
  underlay. A dual-stack underlay with a per-peer choice of the family is not supported.
- IPv6 extension headers in the underlay: a tunnel packet must have UDP directly as next header.

## 2. How the underlay works today

Read `docs/deployer/installation/network_overview.md` first. Everything below is IPv4-only.

### Datapath (`src/binaries/torii-ebpf/src/`, shared types in `src/libs/rust/torii_common/src/lib.rs`)

- `torii_common::RouteTarget` holds `encap_dst_ip: u32` and `encap_src_ip: u32`, together with
  the MACs of the underlay next hop. `OVERLAY_OVERHEAD = 14 + 20 + 8 + 8` (50 bytes),
  `OVERLAY_PORT = 5555`.
- `encap.rs::encap_and_redirect` grows the head by `OVERLAY_OVERHEAD`, writes Ethernet
  (`EtherType::Ipv4`), `Ipv4Hdr` (with `ipv4_checksum`), `UdpHdr` (checksum 0) and `VxlanHdr`,
  then `bpf_redirect`s to the underlay. A `const` assertion ties `OVERLAY_OVERHEAD` to the header
  sizes.
- `decap.rs::is_tunnel_packet` checks `EtherType::Ipv4`, `IpProto::Udp`, port `OVERLAY_PORT`;
  `tunnel_vni` reads the VXLAN header at the fixed offset `EthHdr::LEN + Ipv4Hdr::LEN +
  UdpHdr::LEN`; `process_tunnel_packet` strips `OVERLAY_OVERHEAD` bytes.
- `main.rs::underlay_ingress` passes everything that is no tunnel packet to the kernel (ARP, the
  ESP packets of the IPsec path, the api traffic).
- `headers.rs` has no IPv6 header.

### Control plane (`src/binaries/torii/src/`)

- `core/utils.rs`: `get_local_ip` (`ip -4 addr show`), `get_next_hop` (`ip -4 route get`),
  `get_arp_mac` (ping + `/proc/net/arp`), all `Ipv4Addr`.
- `core/routing.rs::build_route_target`:
    - unencrypted remote route → `ROUTE_ACTION_ENCAP`, fills `encap_*` from `gateway_ip`, the next
      hop on `underlay_iface` and the address of `underlay_iface`.
    - encrypted route → `ROUTE_ACTION_KERNEL`, `ip route replace <vm>/32 via <next hop>` and
      `ip route replace <peer gateway>/32` in the tenant table, plus the block policies.
- `core/crypto.rs`: xfrm policies and SAs, `tmpl src <local gw> dst <peer gw> proto esp mode
  tunnel`; inner selectors are the `/32` of the VMs.
- `core/mls_key_exchange/*`: the identity (`client_id`) is `get_local_ip(underlay_iface)` as
  string; `keys.rs`, `pairs.rs`, `state.rs` key peers by `Ipv4Addr`.
- `config.rs`: `default_gateway_ip: Option<Ipv4Addr>` (underlay-address of the edge).
- `core/ebpf_interface.rs`: attaches `underlay_ingress`, sets up the default route towards
  `default_gateway_ip`.
- `api/http_endpoints/network_interface/get_underlay_internal_v1_0.rs`: returns the
  underlay-address (`UnderlayResp.address: Option<Ipv4Addr>`).
- Database: `gateway_ip`, `next_hop_ip` of the route table are `VARCHAR(16)`
  (`docs/deployer/database/torii_db.md`).

### hanami, izakaya, API

- `src/libs/rust/ainari_api_structs/src/route_structs.rs`: `RouteReq.gateway_ip`,
  `RouteResp.gateway_ip: Option<Ipv4Addr>`.
- `src/libs/rust/ainari_api_structs/src/network_interface_structs.rs`: `UnderlayResp`.
- `src/binaries/hanami/src/core/routing.rs`: `underlay_address`, `host_underlay_address`,
  `edge_underlay_address`, `underlay_or_edge` (returns `Ipv4Addr::UNSPECIFIED` for a single-node
  setup), `create_overlay_route`, `ensure_route`. Used by `reserve_virtual_machine_v1_0.rs`,
  `delete_virtual_machine_v1_0.rs`, `core/host_restore.rs`, `core/migration/network.rs`.
- `src/binaries/hanami/src/core/mls.rs`: compares and grants `client_id = host_ip.to_string()`;
  `mls_client_id` is stored in the host table (`docs/deployer/database/hanami_db.md`).
- izakaya stores `client_id` as `VARCHAR` (`database/mls_client_table.rs`,
  `mls_grant_table.rs`, `mls_operation_table.rs`), it doesn't interpret it.

## 3. Design decisions

1. **One family per gateway, chosen by config.** New setting `network.underlay_family = "ipv4" |
   "ipv6"` (default `ipv4`), plus an optional `network.underlay_address` to pin the address. Without
   a pinned address, torii takes the first address of `underlay_iface` of that family with global
   scope that is neither `tentative`, `deprecated` nor `temporary` (SLAAC privacy addresses must
   never become the identity: they change and would trigger `identity_outdated`).
2. **The family travels with the route, not with the gateway.** `RouteTarget` gets a
   16-byte address and a family flag, so the datapath decides per packet which outer header it
   writes. This keeps the eBPF code free of global state and makes a later dual-stack step cheap.
3. **Rust types: `IpAddr` for every underlay-address**, `Ipv4Addr` stays for everything inside
   the overlay (VM addresses, floating IPs, filters). That draws the line of this plan in the type
   system: the compiler finds every place that has to be touched.
4. **Canonical text form.** Addresses that are compared as strings (MLS `client_id`, HKDF info in
   `keys.rs::derive_sa`, database columns) are always produced by `IpAddr`'s `Display`, which is
   RFC 5952 for IPv6. Never store or compare user-written strings.
5. **UDP checksum of the outer IPv6 header: zero** (RFC 6935 / RFC 6936 allow it for tunnel
   protocols, the receiving side is our own XDP program, which doesn't check it). A full checksum
   over the payload is not practical in XDP. This is documented as a requirement on the underlay
   (no middlebox that drops zero-checksum UDP/IPv6). Revisit if that turns out to be a problem
   (encap in TC with checksum offload, see section 6).
6. **MTU**: the overhead grows from 50 to 70 bytes. The underlay MTU has to be at least VM MTU +
   70. torii logs a warning at startup when the MTU of `underlay_iface` is too small for the
   configured family.

## 4. Steps

### Step 1: Spike — kernel features of the IPsec path

Before touching code, verify on the target kernel (and in the kind / vagrant setups) by hand:

- An IPv4 route with an IPv6 next hop: `ip route add 192.168.100.2/32 via inet6 fd00::1 dev
  underlay0 table <t>` (RFC 5549, kernel ≥ 5.2). The encrypted route needs it, because the inner
  destination stays IPv4 while the next hop on the underlay is IPv6.
- Inter-family xfrm (IPv4 inside, IPv6 outside, tunnel mode): `ip xfrm state add src fd00::2 dst
  fd00::3 proto esp spi … mode tunnel aead 'rfc4106(gcm(aes))' … sel src 0.0.0.0/0 dst
  0.0.0.0/0` (possibly `flag af-unspec`) and a policy with IPv4 selectors and an IPv6 `tmpl`.
  Check that `ip -s xfrm state get` still prints the counter that `parse_packet_count` parses.

Write down the exact working commands in the summary; steps 6 and 7 use them. If the inter-family
xfrm doesn't work, stop and report: the encrypted path would need a different design.

### Step 2: Shared types (`torii_common`)

File: `src/libs/rust/torii_common/src/lib.rs`

- `RouteTarget`: replace `encap_dst_ip: u32` / `encap_src_ip: u32` by `encap_dst_ip: [u8; 16]` /
  `encap_src_ip: [u8; 16]` and add `encap_family: u32` (`UNDERLAY_FAMILY_IPV4 = 4`,
  `UNDERLAY_FAMILY_IPV6 = 6`). IPv4 addresses are stored in the first 4 bytes, in network byte
  order. Keep `#[repr(C)]`, check the explicit padding fields (`_pad*`) and that the `Pod` impl is
  still valid. Add a test, which asserts the size of the struct.
- Replace `OVERLAY_OVERHEAD` by `OVERLAY_OVERHEAD_V4 = 14 + 20 + 8 + 8` and
  `OVERLAY_OVERHEAD_V6 = 14 + 40 + 8 + 8`, with a helper `overlay_overhead(family) -> usize`.
- Add helpers on the userspace side only (`#[cfg(feature = "user")]` or however the crate splits
  userspace and eBPF today): `RouteTarget::set_encap(src: IpAddr, dst: IpAddr)`, which refuses
  mixed families.

### Step 3: eBPF datapath (`src/binaries/torii-ebpf/src/`)

- `headers.rs`: add `Ipv6Hdr` (`vtc_flow: u32`, `payload_len: u16`, `next_hdr: u8`,
  `hop_limit: u8`, `src_addr: [u8; 16]`, `dst_addr: [u8; 16]`, `LEN = 40`), `#[repr(C, packed)]`
  like the others.
- `encap.rs`: split into `encap_and_redirect` (dispatch on `target.encap_family`) and two inline
  helpers `write_outer_v4` / `write_outer_v6`. The v6 header: version 6, traffic class and flow
  label 0, `payload_len = pkt_len - EthHdr::LEN - Ipv6Hdr::LEN`, `next_hdr = IpProto::Udp`,
  `hop_limit = 64`, UDP checksum 0, `EtherType::Ipv6`. Keep one `const` assertion per family.
  Optional: set the flow label from a hash of the inner header for ECMP in the underlay.
- `decap.rs`: replace `is_tunnel_packet` by `tunnel_header_len(ctx) -> Option<usize>`, which
  returns the outer header length (`OVERLAY_OVERHEAD_V4` or `_V6`) of a tunnel packet, or `None`.
  For IPv6: `EtherType::Ipv6`, `next_hdr == IpProto::Udp` (no extension headers, see scope), port
  `OVERLAY_PORT`. `tunnel_vni` and the `bpf_xdp_adjust_head` in `process_tunnel_packet` take that
  length instead of the constant. Keep the offsets compile-time constants within each branch, so
  the verifier can follow the bounds checks.
- `main.rs::underlay_ingress`: call `tunnel_header_len` once and pass the result into
  `process_tunnel_packet`. Everything else, including NDP and ESP over IPv6, still goes
  `XDP_PASS` to the kernel.
- Load the program in a torii with an IPv4 and an IPv6 route and check that the verifier accepts
  it.

### Step 4: Address discovery and neighbours (`src/binaries/torii/src/core/utils.rs`)

- `get_local_ip(iface) -> Option<Ipv4Addr>` becomes `get_underlay_ip(iface, family) ->
  Option<IpAddr>` (honours `underlay_address` from the config). Use `ip -j -<family> addr show dev
  <iface> scope global` and parse the JSON with `serde_json` instead of splitting text; skip
  `tentative`, `deprecated`, `temporary`, `dadfailed`. Keep `get_local_ip` only if other callers
  outside the underlay need it.
- `get_next_hop(ip: IpAddr, iface)`: `ip -4|-6 route get`, `parse_route_via` returns `IpAddr`.
  Note: an IPv6 route can have a link-local `via fe80::…`; that is a valid next hop for the
  neighbour lookup.
- `get_arp_mac` becomes `get_neighbor_mac(ip: IpAddr, iface) -> [u8; 6]`: trigger resolution
  (`ping -c1 -W1` resp. `ping -6 -c1 -W1 -I <iface>`), then read `ip -j neigh show to <ip> dev
  <iface>` for both families instead of `/proc/net/arp`. Keep the retry loop and the `[0xff; 6]`
  fallback.
- Unit tests for the parsers with recorded output of `ip -j addr`, `ip -6 route get`, `ip -j
  neigh` (iproute2 6.1, like the existing tests in `crypto.rs`).

### Step 5: Config (`src/binaries/torii/src/config.rs`)

- Add `underlay_family` (enum `UnderlayFamily { Ipv4, Ipv6 }`, serde lowercase, default `Ipv4`)
  and `underlay_address: Option<IpAddr>`; validate that a pinned address matches the family.
- `default_gateway_ip: Option<IpAddr>`; validate that it matches `underlay_family`.
- `uplink_next_hop` stays `Ipv4Addr` (uplink is out of scope).
- Startup check in `core/ebpf_interface.rs`: warn if the MTU of `underlay_iface` is smaller than
  1500 + `overlay_overhead(family)` (or than the MTU of the TAPs, if that is configurable).
- Update the config tests and `example_configs/`, `testing/local_stack/configs/*.toml`.

### Step 6: Routes and IPsec (`src/binaries/torii/src/core/routing.rs`, `crypto.rs`)

- `build_route_target`, encap branch: `gateway_ip: IpAddr`; refuse a route whose family differs
  from `underlay_family`; `set_encap(local, gateway_ip)`; neighbour lookup via
  `get_neighbor_mac(next_hop, underlay_iface)`.
- `build_route_target`, encrypted branch: if the next hop is IPv6, write `via inet6 <next hop>`
  for the IPv4 VM route (as verified in step 1); the peer route becomes `<gateway>/128` and needs
  `ip -6 route replace … table <t>`. Extend `with_table` / `run_ip` callers accordingly.
- `crypto.rs`: `apply_connection_policies`, `install_sa`, `remove_sa`, `sa_packet_count`,
  `remove_connection_policies` take `IpAddr` for the gateway addresses; the VM selectors stay
  `Ipv4Addr`. Add whatever step 1 found necessary for inter-family states (`sel`, `flag
  af-unspec`). Extend the test of `parse_packet_count` with an IPv6 sample.
- `core/models.rs`: `peer_gateway_ip`, `gateway_ip` → `IpAddr`; `dest_ip`, `local_ip`,
  `remote_ip`, `next_hop_ip` of overlay routes stay `Ipv4Addr` (but `next_hop_ip` of an underlay
  route becomes `IpAddr` if it is ever set for one).
- `core/ebpf_interface.rs`: `setup_default_route` with an `IpAddr` gateway.
- `api/http_endpoints/route/*`: follow the type changes.

### Step 7: MLS identity (`src/binaries/torii/src/core/mls_key_exchange/`)

- `state.rs`, `agent.rs`, `identity.rs`: identity = `get_underlay_ip(...)` formatted with
  `Display`. `identity_outdated` compares parsed `IpAddr`, not strings.
- `keys.rs` (`Connection.peer_gateway_ip`, `desired_connections`, `apply_network_keys`),
  `pairs.rs`, `state.rs::peers`, `network_keys.rs`, `pair_messages.rs`, `gateway.rs`: `Ipv4Addr`
  of a gateway → `IpAddr`. The HKDF info of `derive_sa` keeps its format; with IPv6 it contains
  colons, which is unambiguous because the prefix `…:{vni}:` is fixed. Add a test that both sides
  of an IPv6 connection derive the same SA.
- The format of the persisted MLS state may change freely; old state is not converted (section 0).
- Update `test_support.rs` and add test cases with IPv6 gateways.

### Step 8: API structs, clients and databases

- `ainari_api_structs`: `UnderlayResp.address`, `RouteReq.gateway_ip`, `RouteResp.gateway_ip`
  → `Option<IpAddr>`; check the `utoipa` schemas (`IpAddr` must render as `string`). Follow the
  changes in `src/libs/rust/ainari_clients/` and check `src/sdk`, `src/cli`, `src/dashboard` for
  users of these fields.
- torii database: `gateway_ip` (and `next_hop_ip`) of the route table `VARCHAR(16)` →
  `VARCHAR(45)`, changed directly in the table definition in `src/binaries/torii/src/database/`
  (no migration, section 0), and update `docs/deployer/database/torii_db.md`.
- hanami database: widen `mls_client_id` of the host table to at least 45 characters, directly
  in the table definition, and update `docs/deployer/database/hanami_db.md`.
- izakaya database: the same for the `client_id` columns.
- Regenerate the OpenAPI files in `docs/user/rest_api/` with `scripts/collect-api-specs.sh`; if
  that can't be run, list them as "to regenerate" in the summary.

### Step 9: hanami (`src/binaries/hanami/src/`)

- `core/routing.rs`: `underlay_address`, `host_underlay_address`, `edge_underlay_address`,
  `underlay_or_edge`, `create_overlay_route`, `overlay_route`, `ensure_route` → `IpAddr` for
  gateway addresses. `underlay_or_edge` keeps returning `IpAddr::V4(Ipv4Addr::UNSPECIFIED)` for
  the single-node setup.
- Validate the family: when hanami creates a route between two gateways with different families,
  return a clear error instead of programming a route that can never work.
- Follow the changes in `reserve_virtual_machine_v1_0.rs`, `delete_virtual_machine_v1_0.rs`,
  `core/host_restore.rs` (the `parse::<Ipv4Addr>()` of the previous address), `core/mls.rs`,
  `core/migration/network.rs`.
- Check isekai (`src/binaries/isekai/src/core/backup/collect_metadata.rs`,
  `core/restore/plan.rs`) for underlay-addresses in the backup metadata.
- Extend the existing unit tests (`test_underlay_or_edge`, route tests) with IPv6 addresses.

### Step 10: Deployment and test setups

- Operator (`deploy/operator/`): `torii.underlay.edgeAddress` accepts IPv6, new field for the
  family in `api/v1alpha1/ainari_types.go`, CRD in `config/crd/bases/`, templates
  `internal/render/templates/torii-*.toml` and `start_torii.sh`, tests in
  `internal/render/render_test.go`.
- kind (`testing/kind/ainari-underlay.sh`, `setup_kind_stack.sh`): option to give
  `br-underlay` and the pods ULA addresses (`fd00:ainari::/64`), raise the MTU by 20 more bytes,
  disable DAD on the veths (`accept_dad=0`) so the address is usable immediately.
- vagrant (`testing/vagrant/files/ainari-underlay.sh`, `group_vars/all.yml`, `playbook.yaml`):
  same.
- Local stack (`testing/local_stack/`): an IPv6 variant of `verify_encryption_test.py`, which
  checks with `tcpdump -i <underlay> ip6 and esp` resp. `udp port 5555` that the traffic really
  goes over IPv6.

### Step 11: Documentation

- `docs/deployer/config/torii_config.md`: `underlay_family`, `underlay_address`, family of
  `default_gateway_ip`.
- `docs/deployer/installation/network_overview.md`: one short section "IPv6 underlay" with the
  MTU requirement (+70 bytes), the zero UDP checksum and the "one family per deployment" rule.
- `docs/deployer/installation/kubernetes_installation.md`: the operator setting.
- `docs/developer/sequence_diagrams/network_crypto_key_exchange.md`: the identity may be an IPv6
  address.
- `CHANGELOG.md`.

## 5. Order and dependencies

```text
1 spike ──► 2 torii_common ──► 3 eBPF ─────────────┐
                 │                                 ├──► 10 deployment ──► 11 docs
                 └──► 4 utils ──► 5 config ──► 6 routes/IPsec ──► 7 MLS ──► 8 API/DB ──► 9 hanami ─┘
```

Steps 2–4 can be done in parallel by different people. Step 6 can be split: the unencrypted
encap path (only the encap branch of `build_route_target`) works end to end after steps 2–6 plus the
`RouteReq` / `UnderlayResp` changes of step 8, with routes added directly through the torii API,
and is the first milestone worth testing in kind; the encrypted path is the second milestone.

## 6. Risks and open questions

- **Inter-family xfrm** (step 1) is the biggest unknown. Fallback: an IPv6-only overlay for
  encrypted networks is out of scope, so the plan would stop at "IPv6 underlay for unencrypted
  routes only" and hanami would have to refuse encrypted networks on an IPv6 underlay.
- **Zero UDP checksum** may be dropped by some cloud underlays. Fallback: move the encap into a
  TC program, where `bpf_l4_csum_replace` / checksum offload are available, or compute the
  checksum with `bpf_csum_diff` in bounded chunks (verifier cost).
- **Verifier complexity** of the two branches in encap and decap; keep the branches small and
  `#[inline(always)]`, check the instruction count after step 3.
- **Address stability**: SLAAC, DHCPv6 and privacy addresses can change the identity of a
  gateway. The recommended setup is a static address or `underlay_address` in the config.
- **Kubernetes**: in kind and in real clusters the underlay is a separate bridge, not the pod
  network, so the IPv6 support of the CNI doesn't matter. If the pod network should ever be used
  as underlay, its family has to match.
