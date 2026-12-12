# Plan: the whole stack as a single docker-image (single-node)

This plan builds one docker-image, which runs the whole stack on one host, like the compounds
`Ainari Debug` / `Ainari Release` of `.vscode/launch.json`, but without any toolchain on the host.
The network-layer is the one of the VSCode-setup: one torii (`src/binaries/torii` +
`src/binaries/torii-ebpf`) as single-node gateway (`[development] single_node = true`, no overlay,
no underlay, see `example_configs/ainari/torii_single_node.toml`). Its uplink is connected to the
host the same way as in `make up local`: a veth-pair `veth-host` (host, `10.0.0.1/24`) <->
`veth-gw` (container, `10.0.0.254/24`), so the host reaches the floating ip-addresses directly.
izakaya is not part of the image. The image is started with a single `docker run` on a plain
docker-ce installation. It is written to be worked through without any other context.

## 0. Rules for working on this plan

- **No commits, no pull requests.** `AI_POLICY.md` requires commit messages and pull requests to
  be written by a human. Leave all changes uncommitted and end every step with a short summary.
- **Don't touch unrelated changes** in the working tree (e.g. `ud3tn/`, the other new plans).
- **Code style**: match the surrounding code. Every new file (Rust, shell, Dockerfile) starts with
  the Apache license header of the other files (the CI has a license check). Rust functions have
  doc comments with `# Arguments` and `# Returns`.
- **Checks before a step counts as done**: `cargo fmt`, `cargo clippy --all-targets
  --all-features`, `cargo test -p <changed crate> -- --test-threads=1`, `make lint-docs` for
  changed markdown, and the smoke-test of section 5 for everything, that touches the image.
- **Documentation**: keep it short (`AI_POLICY.md`: "no walls of generated text").

## 1. Decisions

| Topic | Decision |
| ----- | -------- |
| network | the container has its **own network-namespace** on a normal docker bridge-network with published ports, `--privileged`. All processes of the container share this namespace, like `torii-vmm` and `sakura` in `docker-compose.yml`. The TAP-devices and the eBPF-programs live in it, nothing of them is left on the host. |
| uplink | like `make up local` (`testing/local_stack/setup_local_stack.sh`): veth-pair `veth-host` `10.0.0.1/24` on the host <-> `veth-gw` `10.0.0.254/24` in the container, torii uses `veth-gw` as `uplink_iface` and `10.0.0.1` as `uplink_next_hop` |
| who creates the uplink | the **entrypoint of the container** at every start, not a script on the host. It reaches the network-namespace of the host over a mount of `/proc/1/ns/net`. So `docker restart` and a plain `docker run` without `make` work, and no `sudo` is needed. |
| access to the VMs | directly from the host over `veth-host`: `ssh ubuntu@10.0.0.x`, no `ip netns exec` |
| internet of the VMs | MASQUERADE- and FORWARD-rules on the host like `setup_local_stack.sh`, added by the entrypoint, removed on stop |
| components | miko, omamori, omikuji, hanami, ryokan, onsen, sakura, torii, isekai, onsen-backup, dashboard, ainarictl. **No izakaya** |
| state | named volume, the databases, VM-disks and images survive a recreation of the container |
| processes | one supervisor as PID 1 (`supervisord` from debian, see 3.3), every component is one program |
| base | `debian:13.7-slim` (pinned digest as in `Dockerfile_services`) |
| test-setup | a fourth local test-setup next to `local`, `kind` and `vagrant`: `make up single` / `make down single`, own page in `docs/developer/local_testing/` (section 4.1 and 6) |

`testing/local_stack/setup_single_node_uplink.sh` (`uplink0` + netns `torii-outside`) stays the
uplink of the VSCode-setup only, the image doesn't use it.

### 1.1 Why izakaya can be left out

hanami only talks to izakaya in `src/binaries/hanami/src/core/mls.rs` (`grant_membership`,
`revoke_membership`). Both are only called, when `is_encrypted(...)` is true, which requires two
*different* hosts (`host_ip != other_host_ip`). With a single node every VM is behind the same
torii, so no grant is ever issued. Things to verify while implementing (step 2.3):

- the `[endpoints.izakaya]` block of `miko.toml` can be removed (`#[serde(default)]` in
  `src/libs/rust/ainari_common/src/config.rs`),
- the grant-refresher (`core::mls::spawn_grant_refresher`, started in hanami `main.rs`) doesn't
  log an error every `mls_grant_refresh_interval`, when there are no grants / no izakaya.
  If it does, skip the call to izakaya, when there is nothing to refresh,
- `MLS_GRANT_SIGNING_KEY` is still required by hanami (`config.rs`), so the entrypoint generates
  one (section 3.4),
- `torii_single_node.toml` has no `[mls]` block, so torii never starts its key-exchange agent.

## 2. Code- and config-changes outside the image

### 2.1 Host names of onsen and onsen-backup

onsen registers in ryokan with `System::host_name()`
(`src/binaries/onsen/src/core/ryokan_interaction.rs`), sakura does the same in
`src/binaries/sakura/src/hanami_interaction.rs`. All processes of the container share one host
name, so onsen and onsen-backup would register under the same name.

- Add an optional `host_name` to the config of onsen (and, for symmetry, of sakura). If it is
  set, it replaces `System::host_name()`. Unit-test the config parsing.
- `testing/local_stack/mark_backup_targets.sh` detects the backup-target by the name prefix
  `onsen-backup-` or by `//onsen-backup` in the address. The single-node config sets
  `host_name = "onsen-backup-single-node"`, so the existing script logic works. Move the marking
  into the image (section 3.3) instead of calling the script from the host.

### 2.2 Configs of the single-node image

New directory `dockerfiles/files/single_node/` with one config per component, derived from
`example_configs/ainari/*.toml`. All addresses are `127.0.0.1` (one shared network-namespace),
all state goes to `/var/lib/ainari` (the volume), the configs themselves stay in `/etc/ainari`
(image).

| component | public / internal port | published on the host | state in `/var/lib/ainari` |
| --------- | ---------------------- | --------------------- | --------------------------- |
| ryokan | 11416 / 10416 | 11416 | `ryokan_db`, temp: `/tmp/ryokan` |
| miko | 11417 / 10417 | 11417 | `miko_db`, `token_key` |
| hanami | 11418 / 10418 | 11418 | `hanami_db` |
| torii | 11419 / 10419, proxy 10042 | 11419, 10042 | `torii_db` |
| sakura | 11420 / 10420, TLS 9443 | - (over the proxy 10042) | `sakura_db`, `virtual_machines/` |
| omamori | 11421 / 10421 | 11421 | `omamori_db` |
| omikuji | 11424 / 10424 | 11424 | `omikuji_db` |
| isekai | 11425 / 10425 | 11425 | `isekai_db` |
| onsen | 11426 / 10426 | 11426 | `onsen/` |
| onsen-backup | **11427 / 10427** | 11427 | `onsen_backup/` |
| dashboard | 8080 | 8080 | - |

Only the public ports are published, the internal ones stay within the container, like in
`docker-compose.yml`. The public port of every component is published under the same number, so
the addresses of the endpoints, which miko hands out (`http://127.0.0.1:<port>`), work for the
clients on the host as well.

Details:

- `torii.toml`: based on `torii_single_node.toml` with `uplink_iface = "veth-gw"`,
  `uplink_next_hop = "10.0.0.1"` (like `testing/local_stack/configs/torii_public.toml`) and the
  database in `/var/lib/ainari/torii_db`.
- `hanami.toml`: `floating_ip_cidr = "10.0.0.0/24"`.
- `sakura.toml`: `external_address = "https://127.0.0.1:9443"` (TLS by the nginx of 3.2, like
  `sakura-tls` in `docker-compose.yml`), `local_vm_storage_path = "/var/lib/ainari/virtual_machines"`.
  `reserved_cores` / `reserved_memory` / `reserved_disk` stay at the defaults, so a small host
  still has room. Document them as the knobs.
- `miko.toml`: endpoints of all components above, `[endpoints.izakaya]` removed,
  `token_key_path = "/var/lib/ainari/token_key"`.
- `onsen_backup.toml`: ports 11427 / 10427, `host_name` of 2.1, storage `/var/lib/ainari/onsen_backup`.
- Add a config-test like `the_single_node_example_config_is_valid` in
  `src/binaries/torii/src/config.rs` for the torii-config, so it can't drift.

### 2.3 Verify izakaya-free operation

Run the VSCode-compound without `Izakaya Debug Build` and with the trimmed `miko.toml` and go
through steps 2-4 of `testing/local_stack/Readme.md`. Fix every error, that this produces (see
the list in 1.1), before the image is built. This keeps container-problems and izakaya-problems
apart.

## 3. The image

New file `dockerfiles/debian_based/Dockerfile_single_node`. It reuses the existing stages instead
of duplicating them.

### 3.1 Build-stages

1. **services-builder**: `FROM ${BUILD_BASE_IMAGE}` like `Dockerfile_services`, with
   `BINARIES="miko omamori omikuji isekai ryokan onsen hanami sakura"` (no izakaya). Same cache
   mounts and `CARGO_PROFILE` / `GIT_VERSION` args.
2. **torii-builder**: the builder-stage of `Dockerfile_torii` (nightly + `rust-src` +
   `bpf-linker`), building `-p torii`. Check, whether the build of torii already builds
   `torii-ebpf` through its `build.rs` (the Dockerfile only runs `cargo build -p torii`, while
   `tasks.json` builds the eBPF-payload in a separate step). If the payload is not embedded
   automatically, add the `cargo +nightly build --package torii-ebpf --target bpfel-unknown-none
   -Z build-std=core,panic_abort` step from `tasks.json`.
3. **hypervisor**: the `hypervisor`-stage of `Dockerfile_services` (cloud-hypervisor +
   `CLOUDHV.fd`).
4. **dashboard-builder**: the build-stage of `dockerfiles/debian_based/Dockerfile_dashboard` with
   `VITE_MIKO_API_URL=http://localhost:11417`. Only `dist/` is copied into the runtime.
5. **cli-builder**: `golang` image, builds `src/cli/ainarictl` (its `go.mod` replaces the SDK with
   `../../sdk/go/ainari_sdk`, so `src/sdk/go` has to be copied as well).

### 3.2 Runtime-stage

`debian:13.7-slim` with the union of the runtime-packages of `Dockerfile_services` and
`Dockerfile_torii`:

- `openssl curl libsqlite3-0 libmariadb3 ca-certificates`
- `iproute2 ethtool iputils-ping openssh-client` (torii, uplink, ssh into VMs)
- `iptables` (NAT-rules on the host, see 3.4 and the backend-check in 3.5)
- `qemu-utils cloud-image-utils libcap2-bin` (sakura)
- `nginx-light` (TLS of the external api of sakura and the dashboard)
- `supervisor`. `python3` is **not** needed, if the backup-target marking of 2.1 is done with
  `curl` + `ainarictl` or a small shell helper. Avoid python in the image.

Layout:

```text
/usr/local/bin/{miko,omamori,omikuji,isekai,ryokan,onsen,hanami,sakura,torii,ainarictl}
/usr/local/bin/cloud-hypervisor            (setcap cap_net_admin+ep, as in Dockerfile_services)
/usr/local/share/CLOUDHV.fd
/usr/local/share/ainari/dashboard/         (dist of the dashboard)
/usr/local/lib/ainari/entrypoint.sh
/usr/local/lib/ainari/uplink.sh            (veth-pair and NAT-rules, see 3.4)
/etc/ainari/*.toml                         (section 2.2)
/etc/nginx/nginx.conf                      (sakura TLS on 9443 + dashboard on 8080)
/etc/supervisor/conf.d/ainari.conf
/var/lib/ainari/                           (VOLUME)
```

User `ainari` as in `Dockerfile_services`. torii and nginx run as root, all other components as
`ainari` (supervisord `user=`). The group of `/dev/kvm` differs per host, so the entrypoint reads
its gid at runtime (`stat -c %g /dev/kvm`) and adds `ainari` to it, instead of the build-arg
`KVM_GID`.

### 3.3 Process supervision and start order

`supervisord` in the foreground as the command of the image, every program logs to stdout/stderr
(`stdout_logfile=/dev/stdout`, `stdout_logfile_maxbytes=0`), so `docker logs` shows everything.
`autorestart=true` for all of them. Order (with `priority` and a small wait-wrapper, which polls
the port of the dependency with `curl` before `exec`):

1. **torii**: the entrypoint has already created the uplink and resolved the next hop (3.4).
   torii is started with `CONFIG_FILE=/etc/ainari/torii.toml`. It is the only process, which
   needs the capabilities `cap_sys_admin,cap_net_admin,cap_bpf,cap_ipc_lock,cap_net_raw` (root in
   a privileged container covers them).
2. **miko** (with `AINARI_ADMIN_*`), waits for nothing.
3. **omamori, omikuji, ryokan** wait for miko.
4. **hanami** waits for miko, omamori and torii (internal port 10419).
5. **onsen, onsen-backup** wait for ryokan.
6. **sakura** waits for hanami, ryokan and torii.
7. **isekai** waits for miko, omamori, ryokan and hanami.
8. **nginx**, independent.
9. **mark-backup-target**: one-shot program (`autorestart=false`, `startsecs=0`), which waits for
   the registration of onsen-backup in ryokan and marks it (2.1).

Check for every component, whether it retries its registration (sakura -> hanami, onsen -> ryokan)
on its own. If it does, the wait-wrappers are only a nicer start, otherwise they are required.

### 3.4 Entrypoint and uplink

`/usr/local/lib/ainari/entrypoint.sh` runs as root before supervisord. The network-namespace of
the host is mounted at `/run/host-netns` (`-v /proc/1/ns/net:/run/host-netns:ro`, the source is
resolved by the docker-daemon on the host, so it is the namespace of the init-process of the
host). Every command on the host side runs with `nsenter --net=/run/host-netns`.

1. **Prerequisites**, fail with a clear message, if one is missing:
    - `/dev/kvm` and `/dev/net/tun` exist, the container is privileged.
    - `/run/host-netns` is mounted and is **not** the own namespace (compare the inode of
      `/run/host-netns` and `/proc/self/ns/net` with `stat -L -c %i`). If both are equal, the
      container runs with `--network host`, which this setup doesn't support.
    - the bpf-fs is mounted at `/sys/fs/bpf` (mount it, if not).
2. **Directories** in `/var/lib/ainari`, chowned to `ainari`.
3. **Secrets**, first start only (files missing in the volume), into
   `/var/lib/ainari/secrets.env`:
    - `INTERNAL_API_KEY`, `SAKURA_REGISTRATION_KEY`, `ONSEN_REGISTRATION_KEY`: `openssl rand -hex 32`
    - `MLS_GRANT_SIGNING_KEY`: 32 random bytes, base64
    - `token_key` of miko
    - the CA and the certificate of the proxies for `*.ainari.localhost`, like lines 118-130 of
      `testing/local_stack/setup_local_stack.sh` (nginx on 9443 uses it). If
      `/var/lib/ainari/certs-provided` is mounted (`make up single`, 4.1), its certificate is
      used instead and nothing is generated.

   Every value can be overridden with an env-variable of `docker run`. The admin-login is
   `AINARI_ADMIN_ID` / `AINARI_ADMIN_NAME` / `AINARI_ADMIN_PASSPHRASE`, with the defaults
   `asdf` / `asdf` / `asdfasdf` of the other local setups. Print a warning, when the defaults are
   used.
4. **Uplink** (`uplink.sh up`), the same steps as lines 165-180 of `setup_local_stack.sh`, only
   executed from within the container:
    - remove a `veth-host` of a previous, killed run on the host
      (`nsenter --net=/run/host-netns ip link delete veth-host`); fail, if `veth-host` belongs to
      a running `make up local` (its peer is in another container: then the stop of the previous
      run didn't happen, see 3.5).
    - `ip link add veth-gw type veth peer name veth-host netns /run/host-netns` (iproute2 accepts
      a path as namespace).
    - host side: `10.0.0.1/24` on `veth-host`, link up, `ethtool -K veth-host tx off rx off`.
    - container side: `10.0.0.254/24` on `veth-gw`, link up, `ethtool -K veth-gw tx off rx off`.
    - resolve the next hop `10.0.0.1` with `ping`, like `start.sh` of `Dockerfile_torii`, because
      torii resolves its MAC once at its start.
5. **NAT** (`uplink.sh up`, continued), the same rules as lines 186-197 of `setup_local_stack.sh`,
   on the host: `sysctl -w net.ipv4.ip_forward=1`, the MASQUERADE of `10.0.0.0/24` towards the
   interface of the default route of the host and the two FORWARD-rules. Every rule is checked
   with `iptables -C` first, so it is never added twice.
6. **Stop**: `trap` on SIGTERM: stop supervisord (VMs and torii shut down), then `uplink.sh down`,
   which removes the NAT-rules on the host. The veth-pair goes away on its own with the
   network-namespace of the container. Set `--stop-timeout 30` in the docs, so there is enough
   time for it.
7. `exec supervisord -n` (supervisord as child of a shell with the trap: the entrypoint starts it
   in the background and `wait`s for it, so the trap can run).

The image also accepts the command `cleanup` (`docker run --rm ... ainari/single-node:local
cleanup`), which only runs `uplink.sh down` plus the deletion of `veth-host` on the host. It
repairs the host after a `docker kill` or a crash, without `sudo` (used by `make down single`).

### 3.5 Things to verify

- **Mount of the namespace of the host**: verify, that the bind-mount of `/proc/1/ns/net` into a
  privileged container works with the docker-ce version of the docs and that `ip link ...
  netns /run/host-netns` and `nsenter --net=/run/host-netns` use it.
- **Restart with running VMs**: the TAP-devices and the eBPF-programs are gone with the
  namespace, cloud-hypervisor as well. Verify, that a new start restores everything from the
  databases (torii from `torii_db`, sakura from `sakura_db`): the VM is running again and
  reachable over the same floating ip-address. If sakura doesn't restart its VMs on its own, that
  is a code-step of its own.
- **iptables-backend**: the rules are added with the `iptables` of the image, but have to land in
  the backend, which the host uses (nft or legacy). Check the backend of the host (e.g. which of
  `iptables-nft-save` / `iptables-legacy-save` in the namespace of the host shows the rules of
  docker) and use the matching binary. Docker itself has the same problem and solves it the same
  way.
- **FORWARD-policy of docker**: docker sets the policy of `FORWARD` to `DROP`, so the two
  `ACCEPT`-rules are required, exactly as in `make up local`.
- **conflicts with the host**: `10.0.0.0/24` must not be used by the host (other than
  `veth-host`), and the published ports of 2.2 must be free. `make up local`, the VSCode-setup and
  this image can't run at the same time, because all of them use `10.0.0.0/24`. The entrypoint
  fails early with a clear message, if `veth-host` or `uplink0` already exist with a live peer, or
  if `10.0.0.0/24` is routed on the host.
- **memlock**: if loading the eBPF-maps fails with `EPERM`, add `--ulimit memlock=-1` to the
  documented `docker run`.
- **Checksum offloading**: switched off on both ends of the veth-pair by the entrypoint (4. of
  3.4). There is no underlay in single-node mode, so nothing else is needed.

## 4. Build- and run-integration

- `scripts/build_docker_images.sh`: add the image `ainari/single-node` (local tag
  `ainari/single-node:local`), built with `CARGO_PROFILE=local` locally and `release` in the CI.
- `Makefile`: `make up single` / `make down single` next to `local|kind|vagrant`, see 4.1.
- `dockerfiles/dockerhub/single-node.md`: description for docker hub, like the other files there.
- CI (`.github/workflows/`): build the image in the existing image job. A runtime test needs
  `/dev/kvm` and a privileged container, so only add it if the runners provide that; otherwise
  only build.

Documented start command:

```bash
docker volume create ainari-data
docker run -d --name ainari --hostname ainari \
    --privileged \
    --stop-timeout 30 \
    -p 11416-11421:11416-11421 -p 11424-11427:11424-11427 \
    -p 10042:10042 -p 8080:8080 \
    -v ainari-data:/var/lib/ainari \
    -v /proc/1/ns/net:/run/host-netns:ro \
    -v /sys/kernel/debug:/sys/kernel/debug:ro \
    -e AINARI_ADMIN_PASSPHRASE=change-me \
    ainari/single-node:local
docker logs -f ainari

ssh ubuntu@10.0.0.2      # a floating ip-address, directly from the host
```

`--privileged` makes all devices available, so `--device /dev/kvm` is not needed. Requirements of
the host: rootful docker-ce (rootless docker can't load eBPF and has no access to the namespace
of the host), x86_64 with KVM, a kernel with BTF (same as for `make up local`). A fresh start is
`docker rm -f ainari && docker volume rm ainari-data`.

### 4.1 Test-setup `make up single`

The image becomes the fourth setup of `docs/developer/local_testing/local_testing.md`. It
behaves like the other setups, so the same tests and the same workflow work with it.

New script `testing/single_node/setup_single_node_stack.sh` (start without arguments, stop with
`--down`), called by the `Makefile` like `testing/local_stack/setup_local_stack.sh`:

- **up**:
    1. check the requirements (docker, `/dev/kvm`, `/dev/net/tun`, no `veth-host` and no
       `uplink0` on the host, so neither `make up local` nor the VSCode-setup runs) and fail with
       a clear message.
    2. build the build-base image locally, the same way as `setup_local_stack.sh` does it, and
       then `ainari/single-node:local` with `CARGO_PROFILE=local`.
    3. create the CA of the setup once and keep it over all runs, like the other setups:
       `temporary_files/single/ainari-single-ca.crt` with `testing/kind/create_local_ca.sh` and
       the name-constraint `permitted;DNS:localhost`, and the certificate of the proxies for
       `*.ainari.localhost` in `temporary_files/single/certs`. The code is shared with
       `setup_local_stack.sh` (step F1).
    4. `docker run` of section 4 with the container name `ainari`, the volume `ainari-data`, the
       certificates mounted read-only to `/var/lib/ainari/certs-provided` (the entrypoint uses
       them instead of generating its own, see step D2), and `AINARI_USER` /
       `AINARI_PASSPHRASE` / `RUST_LOG` passed through as in `docker-compose.yml`.
    5. wait until all programs are `RUNNING` and the sakura-host is registered in hanami, then
       print the addresses, the admin-login and the hint for the CA, like `setup_local_stack.sh`.
- **down**: `docker rm -f` after a `docker stop` with the stop-timeout (so the entrypoint removes
  the NAT-rules), `docker volume rm ainari-data`, so every run starts with empty databases like
  the other setups. Afterwards `docker run --rm ... ainari/single-node:local cleanup` (3.4), which
  removes what a killed container left on the host. Print a warning, if it found something.

The script needs no `sudo` at all, only access to docker: everything on the host is done by the
privileged container.

End-to-end test: `testing/ainari_test/vm_lifecycle_test.py` reaches the floating ip-addresses
directly over `veth-host`, like in `make up local`, so it runs unchanged:

```bash
make up single
AINARI_SAKURA_HOSTS=1 .venv/bin/python testing/ainari_test/vm_lifecycle_test.py
make down single
```

The tools-container (`dockerfiles/Dockerfile_local_test_tools`) runs with `--network host` and the
docker of the host, so `make up single` works out of it as well. Verify it and document it like
in the other pages.

## 5. Smoke-test

The life-cycle of the VMs is tested with `vm_lifecycle_test.py` (4.1). Script
`testing/single_node/smoke_test.sh` covers only what is special for this setup and runs these
steps:

1. `make up single`, wait until all programs are `RUNNING` (`docker exec ainari supervisorctl
   status`).
2. `ainarictl` against `http://127.0.0.1:11417`: login, create a key, an image, a network, a VM
   and a floating ip-address, as in steps 2-4 of `testing/local_stack/Readme.md`.
3. `ssh -i <key> ubuntu@<floating ip> true` directly from the host.
4. Internet of the VM: `ssh ... curl -sI https://cloud-images.ubuntu.com` succeeds.
5. Proxy: `curl --cacert temporary_files/single/ainari-single-ca.crt
   https://<vm-uuid>.ainari.localhost:10042/...`.
6. Backup and restore of the VM over isekai, check that it lands in onsen-backup.
7. `docker restart ainari`, the VM comes back and is reachable over the same floating ip.
8. `docker kill ainari`, then `make down single`: the `cleanup` reports and removes the leftovers.
9. After `make down single`: no `veth-host` on the host (`ip link show veth-host`) and no rule
   for `10.0.0.0/24` in `iptables -t nat -S` / `iptables -S` (read with `sudo` or within
   `docker run --rm --privileged --network host ainari/single-node:local iptables-save`).
10. Dashboard: `http://localhost:8080` loads and logs in.

Steps 2-3 can be dropped from the script, if `vm_lifecycle_test.py` already ran in the same
check.

## 6. Documentation

- `docs/developer/local_testing/single_node_setup.md`: new page with the same structure as
  `docker_compose_setup.md` (Overview, Requirements, Usage, addresses of the api, Certificates,
  End-to-end test, Running from the tools-container). The page has to be readable without the
  other pages (rule of `local_testing.md`). Differences to point out: one container, one torii
  without underlay, no izakaya and no encryption, the uplink and the NAT-rules are created by
  the container itself (no `sudo`), sakura over the proxy on `10042`, the dashboard is part of
  the setup (port 8080).
- `docs/developer/local_testing/local_testing.md`: four setups instead of three in the list, a
  new column `Single-node setup` in the table of the differences (start/stop, setup-script,
  deployment, images, configuration `dockerfiles/files/single_node`, nodes, database, address of
  the api and the proxies, dashboard, network between the gateways: none, uplink `veth-host` on
  the host created by the container, reaching the floating ip-addresses directly over
  `veth-host`, NAT on the host, sudo: not needed, tools, eBPF, resources, suited for).
- `docs/developer/local_testing/https_ca.md`: `make up single` in the first sentence, one row
  `single` in the table of the CAs, `SETUP=single` as an option of the commands.
- `docs/user/` (where the other installation guides live): one page "Single-node with docker",
  with the requirements, the `docker run` of section 4, the env-variables, how to reach a VM, how
  to reset, what to do after a `docker kill` (`cleanup`), and the warning, that it is for
  development and testing only (`debug = true`, `skip_tls_verification = true`, no network
  encryption, single host, changes the network-configuration of the host).
- `zensical.toml`: add both new pages to the navigation (the developer-page after
  `vagrant_setup.md`).
- `CHANGELOG.md`: one entry.

## 7. Implementation steps

Every step is one reviewable change: it touches few files, can be checked on its own and leaves
the repository in a working state. Work through them in order and stop after every step with a
summary (rule 0), so a human can review and commit it, before the next step starts. A step, which
turns out to be bigger than described, is split instead of finished in one go.

Every step lists the **files**, the **changes** and the **check**, which proves that it is done.
The checks of rule 0 (fmt, clippy, tests, lint-docs) apply in addition to every step, which
touches Rust or markdown.

### Phase A: the stack without izakaya (on the host, no docker)

#### Step A1: trim the endpoints of miko for single-node

- Files: `example_configs/ainari/miko.toml` (only, if the VSCode-setup shall run without izakaya
  as well, otherwise a local copy in `/etc/ainari/`).
- Changes: none in the code. Remove `[endpoints.izakaya]` from the local copy.
- Check: start the VSCode-compound without `Izakaya Debug Build` (remove it from the compound
  locally, don't commit that). All components start, `GET /v1alpha/endpoints` of miko works.
- Result for the review: a list of all errors and warnings in the logs, which mention izakaya or
  MLS. No code change yet, if the list is empty, A2 is skipped.

#### Step A2: hanami without izakaya

- Only, if A1 found errors.
- Files: `src/binaries/hanami/src/core/mls.rs` (grant-refresher), maybe
  `src/binaries/hanami/src/main.rs`.
- Changes: the refresher doesn't call izakaya, when there is no grant to refresh, or when the
  endpoint of izakaya is empty (default of `Endpoint`). No change of the behaviour with izakaya.
- Check: unit-test for "no grants -> no call", A1 runs without izakaya-errors in the logs.

#### Step A3: walk through a VM-lifecycle without izakaya

- Files: none.
- Check: steps 2-4 of `testing/local_stack/Readme.md` with the setup of A1, ssh into the VM
  through `torii-outside`, delete the VM. Fix only what is caused by the missing izakaya, as an
  own step A3a, A3b, ...

#### Step A4: optional host name of onsen

- Files: `src/binaries/onsen/src/config.rs`, `src/binaries/onsen/src/core/ryokan_interaction.rs`,
  `example_configs/ainari/onsen.toml` (commented example).
- Changes: optional `host_name: Option<String>` in the config, used instead of
  `System::host_name()`, if set.
- Check: config-test with and without the field; two onsens with different `host_name` on one
  host register as two hosts in ryokan.

#### Step A5: optional host name of sakura

- Files: `src/binaries/sakura/src/config.rs`, `src/binaries/sakura/src/hanami_interaction.rs`,
  `example_configs/ainari/sakura.toml` (commented example).
- Changes and check: the same as A4, for sakura.

### Phase B: configs of the image

#### Step B1: configs of the services

- Files: new `dockerfiles/files/single_node/{miko,omamori,omikuji,ryokan,hanami,isekai}.toml`.
- Changes: copies of `example_configs/ainari/`, paths and ports as in the table of 2.2,
  no izakaya.
- Check: diff against `example_configs/ainari/` shows only the intended lines (paste the diff in
  the summary).

#### Step B2: configs of the hosts

- Files: new `dockerfiles/files/single_node/{onsen,onsen_backup,sakura,torii}.toml`.
- Changes: as in 2.2: `torii.toml` with `uplink_iface = "veth-gw"` and
  `uplink_next_hop = "10.0.0.1"`, `onsen_backup.toml` with ports 11427 / 10427 and
  `host_name = "onsen-backup-single-node"`.
- Check: as B1.

#### Step B3: config-tests for the torii-config

- Files: `src/binaries/torii/src/config.rs`.
- Changes: a test like `the_single_node_example_config_is_valid`, which loads
  `dockerfiles/files/single_node/torii.toml` and checks `single_node` and the uplink.
- Check: `cargo test -p torii config`.

#### Step B4: nginx-config

- Files: new `dockerfiles/files/single_node/nginx.conf`.
- Changes: one `server` on 9443 with TLS in front of `127.0.0.1:11420` (taken from
  `testing/local_stack/configs/nginx_sakura_external.conf`), one `server` on 8080, which serves
  `/usr/local/share/ainari/dashboard` with `try_files $uri /index.html`. Certificates from
  `/var/lib/ainari/certs/`.
- Check: `docker run --rm -v ...:/etc/nginx/nginx.conf nginx nginx -t` with dummy certificates.

### Phase C: the image, binaries only

#### Step C1: Dockerfile with the builder of the services

- Files: new `dockerfiles/debian_based/Dockerfile_single_node`.
- Changes: license header, the `services-builder`-stage (3.1, item 1) and a runtime-stage, which
  only copies the eight binaries and installs the packages of 3.2. `CMD ["bash"]` for now.
- Check: `docker build -f dockerfiles/debian_based/Dockerfile_single_node --build-arg
  CARGO_PROFILE=local -t ainari/single-node:local .`, then `docker run --rm ainari/single-node:local
  miko --help` (or the equivalent, that shows, that the binary runs).

#### Step C2: torii and its eBPF-programs

- Files: `Dockerfile_single_node`.
- Changes: the `torii-builder`-stage (3.1, item 2). First find out, whether `cargo build -p torii`
  embeds the eBPF-payload on its own (look at `src/binaries/torii/build.rs` and at how
  `Dockerfile_torii` works). Add the explicit nightly-build only, if it doesn't.
- Check: `docker run --rm --privileged ainari/single-node:local torii` starts and fails only
  because of the missing config, not because of a missing eBPF-object.

#### Step C3: hypervisor

- Files: `Dockerfile_single_node`.
- Changes: the `hypervisor`-stage, copy of the binary and the firmware, `setcap` as in
  `Dockerfile_services`, user `ainari`.
- Check: `docker run --rm ainari/single-node:local getcap /usr/local/bin/cloud-hypervisor`.

#### Step C4: dashboard

- Files: `Dockerfile_single_node`.
- Changes: `dashboard-builder`-stage (3.1, item 4), copy of `dist/`.
- Check: `docker run --rm ainari/single-node:local ls /usr/local/share/ainari/dashboard/index.html`.

#### Step C5: ainarictl

- Files: `Dockerfile_single_node`, maybe `.dockerignore` (the go-sources must be in the context).
- Changes: `cli-builder`-stage (3.1, item 5) with `src/cli/ainarictl` and `src/sdk/go`.
- Check: `docker run --rm ainari/single-node:local ainarictl --help`.

#### Step C6: configs into the image

- Files: `Dockerfile_single_node`.
- Changes: copy the configs of phase B to `/etc/ainari/` and the nginx-config.
  `VOLUME /var/lib/ainari`.
- Check: `docker run --rm ainari/single-node:local ls -l /etc/ainari`.

### Phase D: start of the stack

#### Step D1: entrypoint, checks only

- Files: new `dockerfiles/files/single_node/entrypoint.sh`, `Dockerfile_single_node`
  (`ENTRYPOINT`).
- Changes: items 1 and 2 of 3.4 (prerequisites, directories), then `exec "$@"`.
- Check: the container fails with a clear message without `--privileged`, without the mount of
  `/run/host-netns`, with `--network host` and without `/dev/kvm`; with the options of section 4
  it reaches `bash`, and `nsenter --net=/run/host-netns ip link` within it lists the interfaces of
  the host.

#### Step D2: entrypoint, secrets

- Files: `entrypoint.sh`.
- Changes: item 3 of 3.4 (secrets, `token_key`, CA and certificate), env-overrides, warning for
  the default admin-login, use of `/var/lib/ainari/certs-provided`, if it is mounted.
- Check: first start creates all files in the volume, a second start keeps them unchanged
  (compare the checksums), an env-variable overrides the stored value. (That the mounted
  certificate is served, is checked in D7 together with nginx.)

#### Step D3: uplink, veth-pair

- Files: new `dockerfiles/files/single_node/uplink.sh` (`up` / `down`), `entrypoint.sh`,
  `Dockerfile_single_node` (copy of the script).
- Changes: item 4 of 3.4. `down` only deletes a leftover `veth-host` on the host for now.
- Check: `docker run ... sleep 30` with the options of section 4: on the host `veth-host` has
  `10.0.0.1/24` and `ping 10.0.0.254` answers; after the end of the container `veth-host` is gone
  on its own. A `veth-host` left by a killed run is replaced at the next start.

#### Step D4: uplink, NAT-rules and stop

- Files: `uplink.sh`, `entrypoint.sh`.
- Changes: items 5 and 6 of 3.4 (NAT-rules, `trap` with `uplink.sh down`), the command
  `cleanup`. The backend-check of 3.5 (nft or legacy) belongs to this step.
- Check: while the container runs, the three rules exist exactly once on the host (also after a
  second start); after `docker stop` they are gone; after `docker kill` they stay and
  `docker run --rm ... cleanup` removes them. The rules of docker itself are untouched (compare
  `iptables-save` of the host before and after).

#### Step D5: supervisord with torii and miko

- Files: new `dockerfiles/files/single_node/supervisord.conf`, new
  `dockerfiles/files/single_node/wait_for.sh` (polls a port with `curl` and then `exec`s the
  command), `entrypoint.sh` (item 7 of 3.4), `Dockerfile_single_node` (`CMD`).
- Changes: only the programs torii and miko, logs to stdout.
- Check: `docker logs` shows `HTTP-server listen internally` of torii and the start of miko;
  `curl http://127.0.0.1:11417/...` from the host with the admin-login returns a token;
  `docker stop` still removes the NAT-rules (the trap works with supervisord running).

#### Step D6: the control plane

- Files: `supervisord.conf`.
- Changes: omamori, omikuji, ryokan, hanami with the wait-dependencies of 3.3.
- Check: all `RUNNING` in `supervisorctl status`, `ainarictl` on the host can list projects /
  networks.

#### Step D7: onsen, sakura and nginx

- Files: `supervisord.conf`, `entrypoint.sh` (add `ainari` to the group of `/dev/kvm`).
- Changes: onsen, sakura, nginx.
- Check: onsen and sakura are registered in ryokan / hanami (`ainarictl` host-lists); a VM can be
  created, `ssh ubuntu@<floating ip>` works directly from the host and the VM reaches the
  internet; nginx on 9443 serves the mounted certificate of D2.

#### Step D8: isekai and onsen-backup

- Files: `supervisord.conf`, new `dockerfiles/files/single_node/mark_backup_target.sh`.
- Changes: isekai, onsen-backup and the one-shot program, which marks onsen-backup as
  backup-target (logic of `testing/local_stack/mark_backup_targets.sh`, without python).
- Check: onsen-backup is marked as backup-target in ryokan, a backup of a VM lands in it.

### Phase E: robustness

Each item of 3.5 is checked on its own. Only a found problem becomes a code-step (E1a, E1b, ...).

#### Step E1: restart with running VMs

- Check: `docker restart ainari` with one running VM: the VM is running again, reachable over the
  same floating ip-address, no error in the logs. Also after a reboot of the host with
  `--restart unless-stopped`.

#### Step E2: nothing left on the host

- Check: after `docker stop`, on the host: no `veth-host`, no TAP-device of a VM, no rule for
  `10.0.0.0/24`, `bpftool prog` / `bpftool net` show no program of torii. Add
  `--ulimit memlock=-1` to the docs, if it was needed.

#### Step E3: iptables-backends

- Check: the setup works on one host with the nft-backend (default of debian 13 / ubuntu 24.04)
  and, if available, on one with the legacy-backend: the rules show up next to the rules of
  docker in `iptables-save` of the host.

#### Step E4: conflicts

- Files: `entrypoint.sh`.
- Changes: fail early, if `veth-host` or `uplink0` exist with a live peer, or `10.0.0.0/24` is
  routed on the host.
- Check: start the image while `make up local` runs and while the VSCode-setup runs: clear error
  message, nothing of the running setup is changed. A published port, which is taken, already
  makes `docker run` fail; check, that its message is understandable.

### Phase F: test-setup `make up single`

#### Step F1: shared creation of the CA and the proxy-certificate

- Files: new `testing/local_stack/create_proxy_cert.sh` (or a similar name),
  `testing/local_stack/setup_local_stack.sh`.
- Changes: move the creation of the CA and the certificate of the proxies (lines 118-130 of
  `setup_local_stack.sh`) into the new script with the target-directory and the name of the CA as
  arguments. `setup_local_stack.sh` calls it, nothing else changes.
- Check: `make up local` with an existing `temporary_files/local` keeps the CA (checksum), with a
  deleted one it creates a new one; `vm_lifecycle_test.py` passes on `make up local`.

#### Step F2: setup-script, start

- Files: new `testing/single_node/setup_single_node_stack.sh`.
- Changes: items 1-5 of "up" in 4.1, without `--down` yet.
- Check: on a host without any running setup, the script brings up the stack without `sudo` and
  prints the addresses; a second call while it runs fails with a clear message instead of
  replacing it.

#### Step F3: setup-script, stop

- Files: `setup_single_node_stack.sh`.
- Changes: `--down` of 4.1, including the `cleanup`-run.
- Check: after `--down` there is no container `ainari`, no volume `ainari-data`, no `veth-host`
  and no NAT-rule on the host; `temporary_files/single` with the CA is still there. The same
  after a `docker kill ainari` before `--down`.

#### Step F4: Makefile

- Files: `Makefile`.
- Changes: `single` as setup of `up` / `down` (in `STACK`, in the `case`, in the target
  `local kind vagrant`), help text.
- Check: `make up single`, `make down single`; `make up local` / `make down local` still work.

#### Step F5: end-to-end test against `make up single`

- Files: only, if needed, `testing/ainari_test/` (e.g. if the test assumes two sakura-hosts or
  izakaya somewhere).
- Check: the command of 4.1 passes (without `AINARI_SSH_NETNS`), `AINARI_VIRTUAL_MACHINES=1` as
  well.

#### Step F6: smoke-test of the setup

- Files: new `testing/single_node/smoke_test.sh`.
- Changes: the steps of section 5, which `vm_lifecycle_test.py` doesn't cover (internet of the
  VM, proxy, backup over isekai, restart, `docker kill` + cleanup, dashboard).
- Check: passes after `make up single` on a fresh host with docker-ce and KVM.

#### Step F7: tools-container

- Files: only, if needed, `dockerfiles/Dockerfile_local_test_tools`,
  `dockerfiles/files/local_test_tools_entrypoint.sh`.
- Check: `make up single`, the end-to-end test and `make down single` work within the
  tools-container as described in `docker_compose_setup.md`.

### Phase G: integration and documentation

#### Step G1: build-script and docker hub

- Files: `scripts/build_docker_images.sh`, new `dockerfiles/dockerhub/single-node.md`.
- Check: the script builds the new image next to the others.

#### Step G2: CI

- Files: the workflow of the images in `.github/workflows/`.
- Changes: build of the image (no runtime-test without KVM on the runners).
- Check: the job is green on a branch.

#### Step G3: page of the test-setup

- Files: new `docs/developer/local_testing/single_node_setup.md`, `zensical.toml`.
- Changes: the page of section 6, every command in it is copied from a run of phase F.
- Check: `make lint-docs`, the page shows up in the navigation of the local docs-build.

#### Step G4: overview of the test-setups

- Files: `docs/developer/local_testing/local_testing.md`,
  `docs/developer/local_testing/https_ca.md`.
- Changes: the fourth setup in the list, the new column in the table of the differences, the row
  of the CA, `SETUP=single` (section 6).
- Check: `make lint-docs`, the table renders correctly in the local docs-build.

#### Step G5: user documentation and changelog

- Files: new page in `docs/user/`, `zensical.toml`, `CHANGELOG.md`.
- Check: `make lint-docs`, the page shows up in the navigation of the local docs-build.
