# Plan: optional delay tolerant transport between the gateways (µD3TN / Bundle Protocol)

This plan makes the traffic between two torii delay tolerant: while the underlay path towards a
peer gateway is broken, the overlay packets are stored and delivered once it is back, instead of
being dropped. The transport is the Bundle Protocol v7 (RFC 9171), implemented by
[µD3TN](https://gitlab.com/d3tn/ud3tn) (checked out under `ud3tn/`, v0.15.2). The feature is
optional: without the new config section nothing changes. It is written to be worked through
without any other context: everything needed is described here or referenced by its path.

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
    - `cargo test -p torii_common`
    - the eBPF build of `torii-ebpf` (verifier errors only show up when the program is loaded, so
      start a torii after every change of the datapath)
    - `make lint-docs` (needs docker) for changed markdown
- **Breaking changes are fine** (prototype): change the eBPF map layout and `GATEWAY_CONFIG`
  directly, no compatibility code.
- **µD3TN is not vendored and not linked.** It is AGPL-3.0. It runs unmodified as a separate
  process and torii talks to it over its AAP 2.0 socket. Never link `libud3tn` into torii. Only
  the two `.proto` files are copied (they are `BSD-3-Clause OR Apache-2.0`, see their SPDX
  header). The checkout under `ud3tn/` is reference material: don't commit it, add `ud3tn/` to
  `.gitignore`.

## 1. Scope

**In scope**

- Unencrypted remote routes (`ROUTE_ACTION_ENCAP`), including the default route towards the edge
  gateway.
- Two modes per gateway: `always` (all traffic to peers goes as bundles) and `fallback` (direct
  VXLAN while the peer is reachable, bundles while it isn't).
- Persistent bundle storage on the gateway (µD3TN SQLite storage) with a size limit.
- Config, deployment on plain machines with systemd (no Kubernetes), the docker-compose test
  stack, tests and docs.

**Out of scope for the first milestones** (see section 6)

- Encrypted routes (`ROUTE_ACTION_KERNEL`): their packets leave XDP for the kernel xfrm stack,
  there is nothing to divert. Covered by milestone 3 (payload protection with MLS keys).
- A per-network opt-in (hanami, API). The switch is per gateway.
- Planned contacts (contact plans with start/end times). Gateways are expected to be connected;
  DTN only bridges unplanned outages.
- Multi-hop DTN routing over intermediate gateways. Every bundle goes directly to the peer
  gateway, which hosts the destination.

**What "delay tolerant" can and cannot mean here.** The VMs still speak IP. Bundles make the
*gateway-to-gateway* hop store-and-forward, they don't make TCP inside the VMs delay tolerant:

- Outages up to roughly the retransmission timeouts of the guests (seconds to a few minutes) are
  bridged without any connection loss: packets arrive late instead of never.
- Delay tolerant applications in the VMs (UDP with own retries, message queues, store-and-forward
  apps, or applications speaking BP themselves) profit from any outage up to the bundle lifetime.
- Packets older than the bundle lifetime are dropped. The default lifetime is short (60 s),
  because delivering IP packets much older than the TCP MSL only produces noise.

## 2. How the relevant parts work today

### Datapath (`src/binaries/torii-ebpf/src/`, shared types in `src/libs/rust/torii_common/src/lib.rs`)

- `main.rs::overlay_ingress` (XDP on every TAP and the overlay interface): egress filter, DNAT,
  `lookup_route`, route filter, then by `target.action`: `ROUTE_ACTION_ENCAP` →
  `encap.rs::encap_and_redirect` (the only call site), `ROUTE_ACTION_KERNEL` → `XDP_PASS`
  (IPsec), else `forward.rs::redirect_local`.
- `encap.rs::encap_and_redirect` writes Ethernet + IPv4 + UDP (port `OVERLAY_PORT` = 5555) +
  VXLAN (VNI of the route) in front of the frame and `bpf_redirect`s to `target.ifindex`.
- `main.rs::underlay_ingress` (XDP on `underlay_iface`): `decap.rs::is_tunnel_packet` →
  `process_tunnel_packet`, which reads the VNI, strips `OVERLAY_OVERHEAD`, applies SNAT (split
  setup), the route filter and delivers locally. Everything else is `XDP_PASS`.
- `maps.rs::GATEWAY_CONFIG` is an `Array<u32>` of global switches (`CONFIG_UPLINK_MODE`,
  `CONFIG_ENTRIES = 1`).
- Programs are attached in `XdpMode::Skb` (generic XDP).

### Control plane (`src/binaries/torii/src/`)

- `main.rs`: `restore_gateway_state`, then `mls_key_exchange::agent::spawn_agent()` (a background
  loop, the pattern to follow), then the http server.
- `core/ebpf_interface.rs::init_ebpf_interface`: loads the object, takes the maps, attaches the
  programs; `EBPF_INTERFACE_HANDLE` holds the state, `routes: HashMap<Uuid, Route>` holds all
  routes (with `gateway_ip` for remote ones).
- `core/routing.rs::build_route_target`: the encap branch fills `encap_dst_ip` from
  `req.gateway_ip`.
- `core/interface.rs::register_tap`: creates TAP devices with `ip tuntap add mode tap`.
- `config.rs`: optional sections like `mls: Option<MlsConf>`; `Network::validate`.
- Protobuf: the workspace already uses `prost` / `tonic-prost-build` 0.14 (`src/binaries/neko`).

### µD3TN (`ud3tn/`)

- Daemon with Bundle Protocol Agent (BPA), convergence layer adapters (CLA: `tcpclv3`, `mtcp`,
  `smtcp`, …) and a SQLite storage CLA (`doc/sqlite-storage.md`).
- Applications talk **AAP 2.0** (`doc/aap20.md`, `components/aap2/aap2.proto`) over a UNIX
  socket (`-S`): after connect the server sends the byte `0x2F` and a `Welcome` (with its node
  ID); every message is a varint-length-delimited protobuf; the payload of a `BundleADU` follows
  the protobuf message as raw bytes. The direction of a connection is fixed by
  `ConnectionConfig.is_subscriber`.
- Privileged clients (`AuthType` FIB control / bundle dispatch) need the admin secret (`-x`
  names the environment variable holding it; mandatory in release builds).
- With `--external-dispatch` (`-d`) a **BDM** (bundle dispatcher module) decides the next hop of
  every bundle (`DispatchEvent` → `DispatchResult`). The FIB is configured with `Link` messages
  (`peer_node_id`, `peer_cla_addr`, `LINK_STATUS_UP/DOWN`), FIB changes are pushed to
  subscribers. Bundles go into storage by dispatching them to the storage node, and come back by
  a `StorageCall` (`components/agents/storage/storage_agent.proto`: `PUSH` / `DELETE` /
  `LIST` with an `eid_glob`), sent as bundle with `BUNDLE_ADU_WITH_BDM_AUTH`. The Python BDM
  `python-ud3tn-utils/ud3tn_utils/aap2/bin/aap2_bdm_ud3tn_routing.py` is the reference for
  the storage handling (push → dispatch → `TX_SUCCEEDED` → delete from storage).
- The bundle lifetime is a daemon option (`-l`); `BundleADU` has no lifetime field, so it is one
  lifetime per gateway.
- There is no BPSec: bundles are neither authenticated nor encrypted.

## 3. Design decisions

1. **The Bundle Protocol does not run in eBPF.** Store-and-forward needs storage, CBOR,
   retransmissions and timers. The eBPF datapath only *diverts* traffic to userspace and
   *re-injects* what arrives; torii bridges to a local µD3TN.

   ```text
   VM ─► TAP ─► overlay_ingress ──(peer reachable)──► VXLAN ─► underlay           (unchanged)
                     │
                     └─(peer in DTN_PEER_MAP)─► VXLAN ─► dtn0 (TAP) ─► torii dtn bridge
                                                                          │ AAP 2.0
                                       µD3TN ◄────────────────────────────┘
                                         │  tcpclv3 over the underlay, SQLite storage
   peer: µD3TN ─► torii dtn bridge ─► VXLAN frame written into dtn0
            ─► underlay_ingress (also attached to dtn0) ─► process_tunnel_packet ─► VM
   ```

2. **Reuse encap and decap unchanged.** The divert happens *after* `encap_and_redirect` built
   the VXLAN packet, only the redirect target becomes `dtn0`. On the receiving side torii writes a
   complete VXLAN packet (outer IPv4 header addressed to itself, port 5555) into `dtn0`, where the
   existing `underlay_ingress` program runs. So route filters, the egress filter, DNAT, the SNAT
   of the edge and the tenant separation by VNI work exactly as on the direct path, and the eBPF
   change stays tiny. The outer header written into `dtn0` is always IPv4, independent of the
   family of the underlay (relevant for `plan-ipv6-underlay.md`): it never leaves the host.

3. **A TAP device as the bridge** (`dtn0`, opened by torii via `/dev/net/tun`), not AF_XDP. The
   DTN path is not the fast path (one bundle costs far more than a TAP write), TAP is simple and
   works with generic XDP. AF_XDP is a later optimization (section 6).

4. **One divert map, keyed by peer.** `DTN_PEER_MAP: HashMap<u32, u32>` (peer underlay-address
   in host byte order → flags). Entry present = traffic to this peer goes as bundles. The modes
   only differ in who fills the map: `always` inserts every peer, `fallback` inserts a peer while
   its heartbeat is missing. `RouteTarget` stays unchanged. Without the feature `GATEWAY_CONFIG`
   holds `CONFIG_DTN_IFINDEX = 0` and the datapath skips the map lookup entirely.

5. **torii is the application *and* the BDM of its µD3TN.** The compat router of µD3TN plans by
   contacts, which doesn't fit unplanned outages, and the Python BDM would add a Python runtime
   to the gateway. torii's dispatch rule is short: link to the peer up → peer, else → storage;
   link comes up → push its bundles out of storage.

6. **Naming.** The node ID of a gateway is derived from its underlay-address (its MLS identity):
   `dtn://gw-<address with '.' and ':' replaced by '-'>/` (e.g. `dtn://gw-10-0-0-5/`), the
   endpoint of torii is `<node id>torii`. Both sides compute each other's IDs, nothing is
   exchanged. torii refuses to start the bridge if the `Welcome.node_id` of µD3TN differs.

7. **Bundle payload format** (`dtn/frame.rs`, versioned, supports batching from the start):

   ```text
   u8 version (=1) | u8 flags (=0) | u16 frame_count
   frame_count × ( u32 vni | u16 frame_len | frame_len bytes inner Ethernet frame )
   ```

   All integers big endian. Milestone 1 sends one frame per bundle; batching (section 4, step 9)
   only changes the sender.

8. **CLA: `tcpclv3`** (sessions with keepalive) listening on the underlay address only, default
   port 4556. To be confirmed in step 1 (`mtcp` is the alternative).

9. **Peer liveness in `fallback` mode: own heartbeat**, not the link state of µD3TN. While the
   direct path is used, the CLA session is idle and a broken path is noticed late or never.
   Every gateway sends a small UDP datagram to each peer every `heartbeat_interval_ms` (port
   `OVERLAY_PORT + 1`, passed to the kernel by `underlay_ingress` because it isn't 5555). A peer
   is *down* after `heartbeat_misses` intervals without one and *up* again after
   `heartbeat_misses` received in a row (hysteresis against flapping).

10. **Trust model of milestones 1–2 = trust model of VXLAN today.** Anyone on the underlay can
    already inject VXLAN packets with any VNI. Bundles are accepted only if their source node ID
    belongs to a known peer (a gateway in the routes), which is no authentication. Real
    authentication comes with milestone 3.

## 4. Steps

### Step 1: Spike — verify the building blocks by hand

Before writing code, verify on the target kernel and in the docker-compose stack:

- **Datapath**: generic XDP on a TAP `bpf_redirect`s a frame into a second TAP `dtn0`, and a
  reader on the `dtn0` fd receives it; a frame written into the `dtn0` fd runs the XDP program
  attached to `dtn0` and can be redirected into a VM TAP. Check the MTU behaviour of the generic
  redirect (`dtn0` needs MTU ≥ VM MTU + `OVERLAY_OVERHEAD`; use 9000).
- **µD3TN**: two daemons (`-d -x AAP2_SECRET -l 60 -c "sqlite:<file>;tcpclv3:<ip>,4556"`), with the
  Python tools (`aap2-configure-link`, `aap2-bdm-ud3tn-routing`, `aap2-send`, `aap2-receive`):
    - What happens with a `Link UP` to an unreachable peer, which events arrive, does µD3TN retry
      the connection on its own or does the BDM have to send `Link UP` again?
    - Storage round trip: dispatch to storage, `PUSH` by `eid_glob`, `TX_SUCCEEDED`, `DELETE`.
    - Throughput of `aap2-send` → `aap2-receive` over tcpclv3 with 1 KiB payloads (bundles/s);
      this decides how important batching is.
    - `tcpclv3` vs `mtcp`: which one notices a broken connection and reports `TX_FAILED`.

Write down the commands, the observed events and the numbers in the summary; steps 4 and 5 are
built on them. If the redirect between two TAPs doesn't work in generic XDP, stop and report:
the bridge would need AF_XDP.

### Step 2: Shared types (`torii_common`)

File: `src/libs/rust/torii_common/src/lib.rs`

- `CONFIG_DTN_IFINDEX: u32 = 1` (ifindex of `dtn0`, `0` = feature off), `CONFIG_ENTRIES = 2`.
  Document it like `CONFIG_UPLINK_MODE`.
- `DTN_PEER_FLAG_DIVERT: u32 = 1 << 0` as value of `DTN_PEER_MAP` (flags leave room for e.g.
  "divert only one tenant" later).
- `DTN_HEARTBEAT_PORT: u16 = OVERLAY_PORT + 1`.

### Step 3: eBPF datapath (`src/binaries/torii-ebpf/src/`)

- `maps.rs`: `DTN_PEER_MAP: HashMap<u32, u32>` (1024 entries) and

  ```rust
  /// Interface the traffic towards `peer_ip` has to take instead of the underlay, if any.
  #[inline(always)]
  pub fn dtn_divert(peer_ip: u32) -> Option<u32>
  ```

  which reads `GATEWAY_CONFIG[CONFIG_DTN_IFINDEX]` first and returns `None` without a map lookup
  when it is `0`.
- `main.rs::overlay_ingress`, encap branch: if `dtn_divert(target.encap_dst_ip)` returns an
  ifindex, copy the target, set `ifindex` to it and call `encap_and_redirect` with the copy. The
  MACs of the outer Ethernet header don't matter on `dtn0`.
- No new program: `underlay_ingress` is attached to `dtn0` as well (step 6). Check that
  `process_tunnel_packet` doesn't rely on anything of the underlay interface (it doesn't today).
- Update the doc comments of `overlay_ingress` and `underlay_ingress`.
- Load the program and check that the verifier accepts it.

### Step 4: AAP 2.0 client (`src/binaries/torii/src/core/dtn/aap2.rs`)

- Copy `ud3tn/components/aap2/aap2.proto` and `ud3tn/components/agents/storage/storage_agent.proto`
  to `src/binaries/torii/proto/` (keep their SPDX header, add a line with the upstream version),
  generate with `prost-build` in `build.rs` (`tonic-prost-build` is not needed, there is no gRPC).
- Async client on `tokio::net::UnixStream`: read and check the `0x2F` byte and the `Welcome`;
  varint-delimited encode/decode (`prost::Message::encode_length_delimited` /
  `decode_length_delimited` on a buffered reader); `BundleADU` with the payload appended;
  answering `Keepalive` with `RESPONSE_STATUS_ACK`.
- Three connections, all with the secret from the environment variable named in the config:
    - **sender** (`is_subscriber = false`, endpoint `torii`, `AUTH_TYPE_FIB_CONTROL`): sends
      `BundleADU`s, `Link` messages and storage calls (with `BUNDLE_ADU_WITH_BDM_AUTH`);
    - **receiver** (`is_subscriber = true`, endpoint `torii`): receives the `BundleADU`s from
      the peers;
    - **dispatcher** (`is_subscriber = true`, `AUTH_TYPE_BUNDLE_DISPATCH` resp.
      `FIB_AND_DISPATCH` to also get the `Link` updates): receives `DispatchEvent`s.
- Reconnect with backoff if µD3TN is not (yet) there or restarts; the bridge is "down" meanwhile
  and the datapath keeps sending directly (in `always` mode: drops, see step 7).
- Unit tests for the framing with recorded bytes (an in-memory duplex stream as fake server).

### Step 5: Dispatcher (`src/binaries/torii/src/core/dtn/bdm.rs`)

State: link state per peer node ID (from the `Link` updates), bytes in storage per peer.

- `DispatchEvent` for a bundle to peer P with reason `NO_FIB_ENTRY` / `LINK_INACTIVE`: link of P
  up → next hop P; else → storage node, unless the stored bytes of P exceed `max_stored_bytes`,
  then answer without next hop (bundle is dropped, log rate-limited).
- `TX_FAILED` → storage (same limit). `TX_SUCCEEDED` of a bundle pushed from storage →
  `DELETE` it from storage (as in the Python BDM).
- `Link` of P becomes up → `PUSH` with `eid_glob = "<node id of P>*"`.
- At start (and after a reconnect): send `Link UP` with `tcpclv3:<peer>:<port>` for every peer,
  then `PUSH "*"` for what survived a restart in storage.
- Peer set: reconcile every second from `EBPF_INTERFACE_HANDLE.routes` (all `gateway_ip` of
  unencrypted routes plus `default_gateway_ip`) instead of hooking into `routing.rs`. New peer →
  `Link UP` (+ map entry in `always` mode); peer gone → `Link DOWN` / `DROP_CLA_MAPPING`, map entry
  removed, its bundles `DELETE`d from storage.
- Unit tests for the decisions as pure functions (state in, `DispatchResult` / calls out).

### Step 6: Bridge (`src/binaries/torii/src/core/dtn/bridge.rs`, `frame.rs`)

- Create `dtn0` (`ip tuntap add mode tap dtn0`, MTU 9000, up, no address, like `register_tap`),
  open it through `/dev/net/tun` with `TUNSETIFF` (`IFF_TAP | IFF_NO_PI`), e.g. with the `tun`
  crate or `libc` directly, and wrap the fd in `tokio::io::unix::AsyncFd`.
- Attach `underlay_ingress` to `dtn0` (`XdpMode::Skb`) and write its ifindex into
  `GATEWAY_CONFIG[CONFIG_DTN_IFINDEX]`. Order: attach first, then set the switch.
- **TX**: read a VXLAN packet from the fd, take the outer destination address (= peer) and the
  VNI, strip the outer headers, encode with `frame.rs`, send as `BundleADU` to
  `<node id of peer>torii`.
- **RX**: `BundleADU` from the receiver connection → check that the source node ID belongs to a
  known peer → decode → for every frame write outer Ethernet + IPv4 (src = peer, dst = own
  underlay-address, checksum) + UDP 5555 + VXLAN(vni) + frame into the fd. The headers are built
  in userspace with the same layout as `encap.rs`; put the header building into `frame.rs` and
  unit-test it against a packet captured from the eBPF encap.
- Teardown on shutdown: switch off (`CONFIG_DTN_IFINDEX = 0`), clear `DTN_PEER_MAP`, detach,
  delete `dtn0`.
- `frame.rs` is pure and fully unit tested (roundtrip, truncated input, `frame_count` mismatch,
  `frame_len` larger than the rest).

### Step 7: Modes and heartbeat (`src/binaries/torii/src/core/dtn/peers.rs`)

- `always`: every peer of the reconciled set is in `DTN_PEER_MAP`, as long as the bridge is
  connected to µD3TN. If µD3TN is gone, the entries are removed, so traffic falls back to the
  direct path instead of being black-holed into `dtn0`.
- `fallback`: a UDP socket on `<underlay address>:DTN_HEARTBEAT_PORT` sends a heartbeat
  (`magic, version, sender underlay-address`) to every peer and records the received ones. The
  map entry of a peer is inserted on *down* and removed on *up* (hysteresis, section 3.9). Unit
  tests for the state machine with injected time.
- Known effect, documented: right after a peer is back, stored bundles and direct packets arrive
  interleaved, so packets are reordered for a moment.

### Step 8: Config, startup (`config.rs`, `main.rs`, `core/dtn/mod.rs`)

- New optional section, `dtn: Option<DtnConf>` (absent = feature off, nothing is created):

  ```toml
  [dtn]
  mode = "fallback"                       # "fallback" | "always"
  aap2_socket = "/run/ud3tn/ud3tn.aap2.socket"
  secret_env = "UD3TN_AAP2_SECRET"        # name of the env variable with the AAP 2.0 admin secret
  cla_port = 4556                         # tcpclv3 port of the peers
  interface = "dtn0"
  max_stored_bytes = 268435456            # per peer
  heartbeat_interval_ms = 1000
  heartbeat_misses = 3
  ```

  Validation: refuse together with `development.single_node` (no peers), `heartbeat_misses ≥ 1`,
  secret variable set.
- `core/dtn/mod.rs::spawn_dtn()` called in `main.rs` after `restore_gateway_state`, next to
  `spawn_agent()`; it computes the own node ID (section 3.6) from the underlay-address.
- Optional: internal endpoint `GET /v1alpha/dtn/status` (mode, connected to µD3TN, per peer: up /
  down, diverted, stored bytes), following the existing endpoint layout under
  `api/http_endpoints/`. Regenerate the OpenAPI files with `scripts/collect-api-specs.sh` or list
  them as "to regenerate".
- Example configs: `example_configs/`, `testing/local_stack/configs/*.toml` (commented out).

### Step 9: Batching (optional within milestone 1, after measuring in step 1)

Per peer, collect frames up to `batch_max_bytes` (default 64 KiB) or `batch_delay_ms` (default
`0` = off) and send them as one bundle. Only the TX side of the bridge changes.

### Step 10: Deployment and test setups

- **Image**: `dockerfiles/debian_based/Dockerfile_ud3tn` builds the upstream tag
  (`git clone --recursive --branch v0.15.2`, `make posix type=release optimize=yes`, deps
  `libsqlite3-dev libjansson-dev`). Same for `dockerfiles/nix_based/` (upstream has a flake).
  Document the image in `docs/developer/docker_images.md`.
- **Start script** for µD3TN (computes the node ID from the underlay-address the same way as
  torii): `ud3tn -d -x UD3TN_AAP2_SECRET -e <node id> -l <lifetime> -S /run/ud3tn/ud3tn.aap2.socket
  -c "sqlite:/var/lib/ud3tn/bundles.sqlite;tcpclv3:<underlay address>,4556"`. No AAP v1, no TCP
  for AAP 2.0, no `--allow-remote-config`.
- **systemd** (no Kubernetes): `deploy/systemd/ud3tn.service` (new, shared with
  `plan-dtn-control-plane.md`) with the start script, `EnvironmentFile` for the AAP 2.0 secret
  (readable by root and the torii user only), `StateDirectory=ud3tn` for the SQLite file,
  `RuntimeDirectory=ud3tn` for the socket; the torii unit gets `Wants=ud3tn.service` and
  `After=ud3tn.service`. torii still starts and runs without it (step 7).
- **docker-compose stack** (`docker-compose.yml`, `testing/local_stack/`): a µD3TN container
  next to each torii, sharing the socket by a volume, `[dtn]` (commented in) in
  `testing/local_stack/configs/torii_*.toml`.
- **Test** (docker-compose stack, both modes): two VMs on two gateways, a UDP sender with sequence
  numbers; cut the underlay between the gateways (`tc qdisc add dev <underlay> root netem loss
  100%` or an nftables drop) for 20 s; assert that all packets sent during the cut arrive after
  it, and that packets older than the lifetime don't. A `ping` shows the effect nicely (RTT
  jumps to the outage duration instead of losses). Add a test that the direct path is used again
  after the cut (`tcpdump udp port 5555` on the underlay).

### Step 11: Documentation

- `docs/deployer/config/torii_config.md`: the `[dtn]` section.
- `docs/deployer/installation/network_overview.md`: short section "Delay tolerant transport":
  the two modes, what it does and doesn't do for TCP (section 1), lifetime, storage limit,
  encrypted routes not covered, the µD3TN process and its CLA port (firewall: allow only the
  peer gateways).
- `docs/deployer/installation/`: the systemd setup of µD3TN next to torii.
- `CHANGELOG.md`.

## 5. Order and milestones

```text
1 spike ──► 2 torii_common ──► 3 eBPF ─────────────┐
   │                                               ├──► 6 bridge ──► 7 modes ──► 8 config ──► 10 deploy ──► 11 docs
   └──► 4 AAP 2.0 client ──► 5 dispatcher ─────────┘                    (9 batching, optional)
```

- **Milestone 1**: steps 1–6 and 8 with `always` mode only (step 7 reduced to "all peers in the
  map"). End-to-end test: traffic between two gateways survives an outage.
- **Milestone 2**: `fallback` mode with heartbeat (step 7), deployment and docs (10, 11).
- **Milestone 3** (own plan): payload protection and encrypted networks, see section 6.

Steps 2–3 and 4–5 can be done in parallel.

## 6. Risks, open questions and later work

- **Performance**: the DTN path is userspace, protobuf, SQLite and TCP per packet; expect orders
  of magnitude less than XDP. That is why `fallback` is the recommended mode. If it matters:
  batching (step 9), AF_XDP instead of the TAP, a storage on disk only for bundles that really
  wait.
- **Head-of-line blocking**: all tenants towards one peer share one tcpclv3 session.
- **Attack surface**: µD3TN parses bundles from the network; v0.15.1/v0.15.2 fixed several remote
  unauthenticated memory safety bugs in its parsers. Bind the CLA to the underlay address, allow
  only the peer gateways in the firewall, keep the image on the latest release, and track its
  `CHANGELOG.md`.
- **No authentication of bundles** (no BPSec in µD3TN). Milestone 3: torii derives a pairwise key
  per gateway pair from the MLS groups (like `keys.rs::derive_sa`, info
  `"ainari dtn v1:{src_gw}->{dst_gw}"`) and seals the payload with AES-256-GCM in `frame.rs`.
  That authenticates the VNI and also makes encrypted networks possible: their traffic would need
  a new route action that diverts *before* the kernel xfrm path, carrying plaintext frames only
  inside the sealed payload.
- **One lifetime per gateway** (µD3TN `-l`). A per-network lifetime would need a change in µD3TN
  (lifetime in `BundleADU`) — upstream contribution, not a fork.
- **Clock**: bundle expiry uses the creation timestamp, so the gateways need synchronized clocks
  (NTP), otherwise bundles expire too early or too late.
- **Reordering and duplicates** after an outage and on `TX_FAILED` retries; IP tolerates both.
- **Per-network opt-in**: a `dtn` flag on the network in hanami, carried in `RouteReq` and
  `RouteTarget` (flag checked next to the peer map), if not every tenant should get delayed
  packets.
- **Process model**: µD3TN as separate service is one more thing that can fail; torii degrades to the
  direct path when it is gone (step 7), which keeps the feature strictly optional at runtime too.
