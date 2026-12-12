# Plan: delay tolerant communication between the compute-hosts and the controller

This plan makes the communication of the compute-hosts (sakura + torii) with the controller
(miko, hanami, izakaya, omikuji, ryokan/onsen, omamori, isekai) tolerant to delays and
disruptions: a host, which loses the connection to the controller for minutes or hours, keeps
running, and both sides converge again once messages get through. The transport for long or
scheduled disruptions is the Bundle Protocol via [µD3TN](https://gitlab.com/d3tn/ud3tn), the same
daemon as in `plan-dtn-underlay.md`. The feature is optional. The setup runs **without
Kubernetes**: controller and hosts are plain machines with systemd (or the docker-compose stack
for testing). It is written to be worked through without any other context: everything needed is
described here or referenced by its path in this repository.

## 0. Rules for working on this plan

- **No commits, no pull requests.** `AI_POLICY.md` requires commit messages and pull requests to
  be written by a human. Leave all changes uncommitted in the working tree and end every step with
  a short summary of what was changed, so the human can review and commit it.
- **Code style**: match the surrounding code. Every Rust file starts with the Apache license
  header. Functions have doc comments with `# Arguments` and `# Returns`, as in the existing code.
- **Checks before a step counts as done** (as in `.github/workflows/build_test.yml`):
    - `cargo fmt`
    - `cargo clippy --all-targets --all-features`
    - `cargo test -p <every changed crate> -- --test-threads=1`
    - `make lint-docs` (needs docker) for changed markdown
- **Breaking changes without migration path**: ainari is a prototype, all components are updated
  together. Change APIs, database schemas and tokens directly; no compatibility code.
- **µD3TN is not vendored and not linked** (AGPL-3.0), see section 0 of `plan-dtn-underlay.md`.
- **Phase A has value without µD3TN** and comes first. Don't start phase B before phase A runs
  over HTTPS.

## 1. The core problem

A Bundle Protocol transport alone doesn't make the control plane delay tolerant, because the
control plane is built on **synchronous request/response over HTTPS** (`awc`, 60 s timeout,
`src/libs/rust/ainari_clients/src/lib.rs::prepare_client`). Tunnelling these requests through
bundles would only turn timeouts into late, stale requests. What has to change:

1. **Calls become messages**: commands with an id, a target generation and an expiry, executed
   idempotently, answered by events. Nothing waits for an answer in the request path.
2. **Hosts act on their own** while disconnected: authenticate users locally, start without the
   controller, buffer what they have to report.
3. **The transport is exchangeable**: HTTPS when connected (today's latency), bundles when
   not.

**Scope**

- In: sakura ↔ controller, torii ↔ controller (hanami, izakaya, miko, omikuji), the
  data that sakura pulls (images, secrets, public keys).
- Out: communication between controller services (they sit together); onsen/ryokan hosts (on
  the controller side); the clients (CLI, SDK, dashboard) talk to the controller as today; VM
  migration between hosts (needs a live connection; refused for a disconnected host, see
  step A7); the data plane (`plan-dtn-underlay.md`).
- Users talking *directly* to a disconnected host (sakura's public endpoints through the torii
  proxy) can't get a delay tolerant answer. They get queued actions through hanami instead
  (step A7).

## 2. How the communication works today

### Flows (`src/libs/rust/ainari_clients/src/`)

| Flow | Direction | Today | Breaks on disruption because |
| --- | --- | --- | --- |
| Service discovery | host → miko | `endpoints::get_endpoints` before almost every call (sakura: 7 call sites, torii, `omikuji_logging.rs`) | every action needs miko first |
| Registration | sakura → hanami | `hanami_interaction::register_host()` in `sakura/src/main.rs`, with `?` | **sakura doesn't start** without miko + hanami |
| Token check | host → miko | `ainari_api/src/auth_middleware.rs::check_auth_header` asks miko per request; tokens are signed with a symmetric key (`docs/deployer/config/token_key.md`) | only miko can verify a token; project lock comes from miko |
| VM lifecycle | hanami → sakura | `virtual_machine.rs` (`reserve_virtual_machine_internal`, `delete_virtual_machine`, …), `virtual_machine_migration.rs` | synchronous, the user request fails |
| VM tasks | user → sakura (via torii proxy) | `sakura/src/api/http_endpoints/virtual_machine/*_v1_0.rs`, tasks queued in sakura with the `UserContext` (incl. the **user token**) | token expires while a task waits; image/secret fetches with that token |
| Task / delete status | hanami → sakura (polling) | `task::get_task`, `hanami/src/core/delete_watcher.rs` (1 s, up to 3600 checks) | resources are never released after an hour |
| Network state | hanami → torii | `route.rs`, `network_interface.rs` (TAP, config), `network_filter.rs`, `proxy.rs`, `floating_ip.rs`; `hanami/src/core/host_restore.rs` re-programs a host (5 runs × 30 s) | changes are lost, restore gives up |
| Key exchange | torii ↔ izakaya | `izakaya.rs`, torii agent polls every 1 s; izakaya removes members after `member_timeout` (120 s), rounds stall 30 s | a disconnected gateway is removed from its groups |
| Images, secrets, keys | sakura → ryokan/onsen/omamori | `image.rs`, `storage.rs` (file transfer), `secret::get_secret_payload` (public endpoint, user token), `public_key.rs` | large, not resumable, needs the user token |
| Backups | isekai → sakura → onsen | `backup.rs`, `prepare_backup_disk` | long transfers |
| Logs | all → omikuji | `ainari_api/src/omikuji_logging.rs::run_sender`, in-memory queue | entries are **dropped** on failure |

### Useful building blocks, which exist already

- Sakura's task queue and task table (`sakura/src/core/processing/`, `database/task_table.rs`).
- `host_restore.rs`: a full, idempotent "make host X match the controller" pass for the network.
- hanami signs MLS membership grants with Ed25519 (`hanami/src/core/mls.rs`,
  `ainari_api_structs::mls_structs::parse_verifying_key`), torii verifies them with
  `mls.grant_public_key`: the pattern for signed controller messages.
- MLS itself is designed for asynchronous delivery (izakaya is a mailbox).
- The token renewal of long running jobs (`hanami/src/core/migration/session.rs`).

## 3. Design decisions

1. **Controller = source of truth for the desired state, host = source of truth for the actual
   state.** The controller sends commands, the host reports events. A host never waits for the
   controller to keep its VMs and its datapath running.
2. **One message envelope for both transports** (new crate `src/libs/rust/ainari_messaging`):

   ```text
   Envelope {
     version, msg_id (uuid v7), kind, sender, recipient,
     stream_seq   (u64, per (sender, recipient) stream, for ordering),
     created_at, expires_at,
     correlation_id (Option<uuid>, the command an event answers),
     payload      (JSON of the existing ainari_api_structs types),
     signature    (Ed25519 over everything above)
   }
   ```

   Payloads with secrets (secret payloads, keys) are additionally encrypted to the recipient
   (HPKE, X25519 + AES-GCM). Neither µD3TN nor HTTPS-terminating proxies see them.
3. **Durable outbox and inbox on both sides.** The sender stores a message before it is sent and
   deletes it on an *application ack* (also a message) or on expiry. The receiver dedups by
   `msg_id`, applies a stream in `stream_seq` order and holds back what arrives early. That makes
   any transport, including a plain retrying HTTPS, delay tolerant. The Bundle Protocol adds
   store-and-forward over relays and scheduled contacts on top of it.
4. **Commands are idempotent and carry a generation.** Every resource the controller manages on a
   host (VM, TAP, route, filter, proxy, floating IP) gets a `generation: u64` in hanami. A host
   ignores a command with a generation lower than the applied one, so a delayed "create" can't
   resurrect a VM, which was deleted in the meantime. Every command has an `expires_at`; an
   expired one is reported as `expired`, never executed.
5. **Snapshots beat long backlogs.** After a reconnect the controller doesn't replay a long
   command history for network state: it sends one desired-state snapshot per host (the
   existing `host_restore` logic) and the host applies the difference. Commands with side effects
   that are not state (snapshot, reboot, backup) stay single commands.
6. **Identities.** The controller has a *control signing key* (Ed25519, owned by hanami, public
   key in the configs of sakura and torii like `mls.grant_public_key`). Every host creates its own
   key pair at first start and registers the public key with the registration key
   (`SAKURA_REGISTRATION_KEY`); hanami pins it. torii uses the host key of its host. The shared
   `INTERNAL_API_KEY` is no longer accepted for host → controller messages.
7. **Tokens are verifiable without miko.** miko signs tokens with Ed25519 instead of the
   symmetric token key, hosts verify them with miko's public key. The project lock state
   is sent to the hosts as a message (`ProjectLockChanged`) instead of being asked for per request.
8. **Bulk data stays out of the bundles.** Images, migration files and backups are transferred
   in resumable chunks over HTTPS (range requests + checksums) whenever there is a connection.
   Hosts keep an image cache. Moving gigabytes through the SQLite storage of µD3TN is not a goal.
9. **Connectivity is a host state in hanami**: `online` (last contact < 30 s), `delayed`
   (messages get through, but late), `offline` (nothing within `offline_after`). The scheduler
   places new VMs on `online` hosts only (configurable); the API shows the state, and actions on
   VMs of a non-`online` host are accepted as `pending`.
10. **One µD3TN per machine**, shared with `plan-dtn-underlay.md` (data plane): node ID
    `dtn://gw-<address>/` on the hosts (same derivation), `dtn://controller/` on the controller.
    Endpoints: `…/sakura`, `…/torii-ctl` (control, separate from `…/torii` of the data plane),
    `dtn://controller/hanami`, `…/izakaya`, `…/omikuji`, `…/miko`.

## 4. Steps

### Phase A — asynchronous control plane (over HTTPS)

#### Step A1: Messaging crate (`src/libs/rust/ainari_messaging`)

- `Envelope`, `MessageKind` (enum, `Display`/`FromStr` like `MlsMessageType`), signing and
  verification (`ed25519-dalek`), payload encryption (`hpke`), canonical encoding (serialize the
  envelope without `signature` with `serde_json` in a fixed field order, or CBOR via `ciborium`;
  decide once, test vectors in the crate).
- `Outbox` / `Inbox` traits with a diesel implementation. Tables `message_outbox`
  (`msg_id`, `recipient`, `stream_seq`, `expires_at`, `envelope`, `attempts`, `next_attempt_at`)
  and `message_inbox` (`msg_id`, `sender`, `stream_seq`, `received_at`, `applied`). sqlite and
  mysql migrations for the controller services (like izakaya), sqlite for sakura and torii.
- `Transport` trait: `async fn send(&Envelope) -> Result<Delivery, _>` and a receive side.
  First implementation `HttpsTransport`: `POST /v1alpha/message/internal` on the recipient (new
  endpoint in each participating service, following the endpoint layout), retry with backoff and
  jitter.
- A `Dispatcher` that runs the outbox loop, acks, dedup, ordering per stream and expiry, and
  hands applied messages to a handler registered per `MessageKind`.
- Unit tests: ordering with gaps, duplicates, expiry, bad signature, wrong recipient.

#### Step A2: Identities and keys

- hanami: control signing key (file, like the grant key; config `control.signing_key_path`),
  logs its public key at start.
- sakura and torii: host key pair created at first start under the data directory, config
  `control.controller_public_key`.
- Registration carries the host public key; hanami stores it in the host table
  (`docs/deployer/database/hanami_db.md`) and verifies every host message against it.
- torii and sakura of the same host share the host identity (torii reads the key file of sakura,
  or both get the same path in their configs, decide in this step and document it).

#### Step A3: Tokens verifiable on the hosts (miko, `ainari_api`)

- miko: sign tokens with Ed25519 (`token_key_path` becomes a private key; update
  `docs/deployer/config/token_key.md` and the example config), publish the public key in the
  config of all services (`miko.token_public_key`).
- `auth_middleware.rs::check_auth_header`: verify locally (signature, expiry); the call to miko
  stays only for what can't be derived from the token. Project lock: a local table, filled by
  `ProjectLockChanged` messages from miko (step A6); miko keeps answering for services on the
  controller.
- Accepted trade-off: a revoked token stays valid on a disconnected host until it expires. Keep
  `token_expire_time` short and document it.

#### Step A4: Start and run without the controller (sakura, torii)

- Endpoint cache: `get_endpoints` result persisted in the local database, refreshed in the
  background; all call sites use the cache (sakura: the 7 call sites, torii, `omikuji_logging`).
- `sakura/src/main.rs`: `register_host()` no longer fails the start. Registration becomes the
  first outbox message (`HostRegistered` with resources, VM list, host public key); sakura serves
  its VMs before the answer arrives. hanami starts `host_restore` when the message arrives.
- torii: already restores from its own database (`core/restore.rs`); make sure nothing on its
  start path waits for miko/hanami (MLS agent, `OmikujiLogging`).

#### Step A5: Host events instead of polling

- sakura emits `TaskStateChanged`, `VirtualMachineStateChanged`, `HostResources` (periodic, also
  the heartbeat) through the outbox.
- hanami: handlers update its tables and the host connectivity state (`last_contact`,
  decision 9). `delete_watcher.rs` becomes a handler of `VirtualMachineStateChanged(Deleted)`;
  the polling of `get_task` / `is_virtual_machine_deleted` goes away.
- isekai: waits for the task events of the backup tasks instead of polling `get_task`.

#### Step A6: Durable logs and lock state

- `omikuji_logging.rs`: replace the in-memory sender by the outbox (kind `AuditLog` /
  `ErrorLog`, batched, low priority, own size cap per host; when full, drop the oldest error logs,
  never audit logs, and count the drops).
- miko → hosts: `ProjectLockChanged` (step A3).

#### Step A7: Commands to the hosts (hanami, isekai → sakura, torii)

- Add `generation` to the managed resources in hanami (VM, address/TAP, route, filter, proxy,
  floating IP), increment on every change.
- Command kinds, each with `expires_at`, `generation`, answered by an event with
  `correlation_id`: `ReserveVirtualMachine`, `DeleteVirtualMachine`, `VirtualMachineAction`
  (start, stop, reboot, snapshot save/restore, create with image), `BackupVirtualMachine`, and for
  torii `ApplyNetworkState` (snapshot, decision 5) plus small deltas (`RouteChanged`,
  `FilterChanged`, …) for the connected case.
- sakura/torii: handlers that call the existing core functions (e.g.
  `core/routing.rs::add_route`, sakura's task creation) and store the applied generation per
  resource.
- **No user token in commands.** hanami authorizes the user when it accepts the action; the
  command is signed by hanami. Data, which sakura needs for it (image, public key, secret), is
  named in the command and fetched with the host identity from new internal endpoints
  (`ryokan` image download, `omamori` secret payload and public key), which check that a valid
  signed command names the resource. The `UserContext` in sakura tasks keeps the user only for the
  audit log.
- hanami API: actions on a VM of a non-`online` host return `202` with a pending action, and the
  action state can be read from hanami (`pending`, `delivered`, `done`, `failed`, `expired`). The
  direct sakura endpoints stay for the connected case, so the dashboard and CLI keep working.
- Migration: hanami refuses it if one of both hosts is not `online`.
- Replace the fixed retries of `host_restore.rs` (5 × 30 s) by "send a new `ApplyNetworkState`
  snapshot on reconnect and on every generation change of the host".

#### Step A8: MLS key exchange across disruptions (torii, izakaya)

Read `plan-mls-pairwise-pacing.md` first. It removes the global barrier of the rounds, which this
step depends on.

- The MLS messages already go through the izakaya mailbox. Carry `list/send/delete` of
  `ainari_clients::izakaya` over the messaging crate (izakaya becomes a recipient), so a
  disconnected torii catches up on reconnect.
- izakaya: don't remove a member, whose host hanami reports as `delayed` / `offline`, before
  `dtn_member_timeout` (new config, e.g. 24 h, instead of 120 s); its pairs stay on their last
  keys. Document the security trade-off (a lost host keeps its keys longer).
- Key rotation while a member is away: the member processes the commits in order on reconnect.
  Check `max_past_epochs` against the expected backlog.

#### Step A9: Resumable bulk transfers and image cache (sakura, `storage.rs`, onsen)

- `storage.rs`: chunked download/upload with HTTP range, per-chunk checksum, resume state on
  disk. onsen: range support on its file endpoints if it isn't there.
- sakura image cache: keep images used on the host (size limit, LRU), so a create on a
  disconnected host works if the image is cached. hanami may pre-place images on hosts that are
  known to be disconnected often (later).

### Phase B — Bundle Protocol transport

#### Step B1: AAP 2.0 client as a library (`src/libs/rust/ainari_dtn`)

Move the AAP 2.0 client and the dispatcher of `plan-dtn-underlay.md` (steps 4 and 5, there in
`torii/src/core/dtn/`) into a shared crate, so torii (data and control), sakura and the controller
services use the same code. If plan 1 isn't implemented yet, build them here first, in the
crate.

#### Step B2: `BundleTransport` (`ainari_messaging`)

- Envelope = bundle payload, destination = the EID of the recipient (decision 10); receiving
  through a subscriber connection per service.
- Size limit per message (e.g. 256 KiB); larger payloads are refused by the transport, bulk data
  goes over step A9.
- Lifetime of the bundles: per gateway (µD3TN `-l`), so set it to the longest expiry of the
  control messages (e.g. 24 h) on machines that carry control traffic, and let `expires_at` in
  the envelope do the fine-grained expiry. Check that it conflicts with nothing in the data plane
  (plan 1 sets 60 s): if both run, the lifetime must be chosen for the control plane and the data
  plane frames are dropped by torii by `created_at` instead (add that to plan 1).

#### Step B3: Transport selection

- Per peer: HTTPS while it succeeds, bundles after `https_failures` failed attempts or when the
  config forces it (`control.transport = "https" | "bundle" | "auto"`).
- A message is handed to exactly one transport at a time; on a switch, the outbox resends with
  the same `msg_id` (the receiver dedups).

#### Step B4: Controller as DTN node

- The controller runs one µD3TN (`dtn://controller/`) on its management address. The controller
  services connect to it (each its own AAP 2.0 endpoint, or one forwarding process; decide in the
  spike).
- The dispatcher (BDM) on the controller sends to a host when its link is up, otherwise to
  storage, like on the gateways. Additionally it supports **relays**: a host, which is only
  reachable through another node (`reachable_eids` of µD3TN contacts / static next-hop table in
  the config), and **scheduled contacts** (link windows from the config, e.g. satellite passes).
- Hosts know the controller as a static peer (`control.controller_cla_addr`).

### Phase C — Deployment, tests, docs (without Kubernetes)

#### Step C1: Deployment on plain machines

- systemd units in `deploy/systemd/` (new): `ud3tn.service` (with `EnvironmentFile` for the AAP
  2.0 secret, `StateDirectory=ud3tn` for the SQLite storage, socket under `/run/ud3tn/`), and
  `After=`/`Wants=` for the units of sakura, torii and the controller services. A start script
  computes the node ID (same rule as torii). The secret file is readable by root and the group of
  the ainari services only.
- Firewall: the CLA port only from the controller and the peer hosts.
- Key handling: control signing key and miko key on the controller, host key on each host
  (created on first start), public keys distributed through the config files.
- Docker image of µD3TN (`dockerfiles/debian_based/Dockerfile_ud3tn`) for the docker-compose
  stack; the systemd deployment can use the release build directly.

#### Step C2: Test setup (`docker-compose.yml`, `testing/local_stack/`)

- Add a µD3TN container per "machine" (controller, sakura/torii host), sharing the socket by a
  volume.
- Disruption tests (Python, like `restart_torii_test.py`), with `tc qdisc … netem loss 100%` or
  `docker network disconnect` between host and controller:
    1. Host starts while the controller is unreachable; VMs come up; registration arrives later.
    2. VM create and delete issued during an outage end as `done` after it; a delete issued
       after a pending create wins (generation).
    3. A route of a new VM on another host reaches the disconnected torii after the outage.
    4. Audit logs written during the outage arrive in omikuji.
    5. The gateway stays in its MLS groups across a 10 min outage.
    6. A command, which expired during the outage, is reported as `expired` and not executed.
- Unit tests of each handler with a fake transport.

#### Step C3: Documentation

- `docs/deployer/installation/`: new page "Delay tolerant control plane" (what works while
  disconnected, what doesn't, connectivity states, systemd setup, keys, firewall).
- Config docs of every changed service (`docs/deployer/config/*.md`), database docs
  (`docs/deployer/database/*.md`), `token_key.md`.
- `docs/developer/sequence_diagrams/`: one diagram of command → event → ack.
- Regenerate the OpenAPI files with `scripts/collect-api-specs.sh` or list them as "to
  regenerate".
- `CHANGELOG.md`.

## 5. Order and milestones

```text
A1 messaging ──► A2 identities ──► A4 autonomous start ──► A5 events ──► A7 commands ──► A8 MLS
                      │                                        │
                      └──► A3 local tokens                     └──► A6 logs        A9 bulk (parallel)
                                                                                        │
B1 ainari_dtn ──► B2 BundleTransport ──► B3 selection ──► B4 controller node ──► C1 ──► C2 ──► C3
```

- **Milestone 1** (A1–A6): hosts start and run without the controller, report everything late
  instead of never, users authenticate on the hosts locally. Works over HTTPS.
- **Milestone 2** (A7–A9): controller actions on disconnected hosts are queued and converge.
- **Milestone 3** (B, C): long disruptions, relays and scheduled contacts through µD3TN.

A spike at the start of phase B repeats step 1 of `plan-dtn-underlay.md` for the controller node
(several AAP 2.0 clients on one daemon, throughput of small bundles, storage behaviour over hours).

## 6. Risks and open questions

- **Size of phase A**: it touches almost every service. It is also what makes the control plane
  robust against plain network failures and controller restarts, independent of DTN, which is why
  it comes first.
- **Split brain on actions**: an admin acts on the controller while the host acts on its own
  (e.g. a VM crashed and was restarted). The rule "controller desired state, host actual state,
  generations decide" has to be applied consistently; list every exception found in step A7.
- **Stale authorization**: tokens valid until expiry, project locks and quota changes arriving
  late on a disconnected host. Quotas are checked on the controller when an action is accepted,
  so a host never decides about quotas.
- **Key compromise of a host**: it can only sign messages as itself; hanami must never accept
  a host message about another host.
- **Clocks**: `expires_at`, token expiry and bundle lifetime need NTP-synchronized clocks. A
  host, which is disconnected for long, drifts. Give the expiries a margin and log large drifts
  (the `created_at` of incoming messages vs. the local clock).
- **Storage limits**: outboxes and µD3TN storage grow during long outages; caps per peer and
  priorities (commands and events before logs) are needed from the start.
- **µD3TN attack surface** and **no BPSec**: see `plan-dtn-underlay.md`; here mitigated by the
  signed and partly encrypted envelope.
