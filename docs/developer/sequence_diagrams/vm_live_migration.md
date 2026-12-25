# Live migration of a virtual machine

A running virtual machine with a volume as root-disk is moved to another sakura-host without
stopping it. The volume is not transferred, because the target opens the same volume, and the
memory is sent by cloud-hypervisor. The flow around it, like the job, the network and the
rollback, is the one of the [cold migration](vm_migration.md).

## Components

- **hanami**: runs the job, generates the one-time token of the migration and moves the network.
- **sakura** (source): freezes the running virtual machine and sends it with
  `vm.send-migration` of cloud-hypervisor.
- **sakura** (target): opens the volume and receives the virtual machine with
  `vm.receive-migration` of a new cloud-hypervisor process.
- **ryokan**: stores the target as `migration_host_uuid`, so the volume is open on both hosts only
  during the migration and never becomes `AVAILABLE` in between.

## Channel of the memory

The stream of cloud-hypervisor contains the plain memory of the guest, so it never leaves a host
directly. Both processes use a local unix-socket, and sakura forwards it over a websocket of the
internal api of the target, which is protected by the same TLS like all internal requests. The
target only accepts it with the one-time token of the migration (`X-Migration-Token`).

```mermaid
flowchart LR
    chS["cloud-hypervisor<br/>(source)"] -- unix-socket --> sS["sakura (source)"]
    sS -- "websocket over TLS<br/>/migration/stream/internal" --> sT["sakura (target)"]
    sT -- unix-socket --> chT["cloud-hypervisor<br/>(target)"]
```

## Steps

```mermaid
sequenceDiagram
    participant H as hanami
    participant SS as sakura (source)
    participant ST as sakura (target)
    participant R as ryokan

    H->>SS: POST .../migration/live/prepare/internal
    Note over SS: MIGRATING, the VM keeps running
    H->>H: prepare the network on the target,<br/>the gateways still route to the source
    H->>ST: POST .../migration/live/receive/internal {token}
    ST->>H: GET /virtual_machine/{uuid}/host/internal (source host)
    ST->>SS: description (UUID and project checked) and seed-image
    ST->>R: POST /volume/{uuid}/migration/internal (migration_host_uuid)
    ST->>ST: open the volume, start cloud-hypervisor,<br/>vm.receive-migration on a unix-socket
    H->>SS: POST .../migration/live/send/internal {target, token}
    SS->>SS: vm.send-migration to a unix-socket
    SS->>ST: channel with the token (websocket)
    Note over SS,ST: memory is copied, the VM is paused only for the last part
    Note over SS: end of the channel, the process<br/>exits only after a successful send
    SS->>SS: close the volume
    H->>ST: POST .../migration/live/finish/internal
    ST->>R: POST /volume/{uuid}/migration/finish/internal {success: true}
    Note over ST: RUNNING
    H->>H: route to the target, take over, remove the copy on the source
```

## Failures

- Until the send was successful, a failure rolls the migration back like a cold one: the target
  removes its copy and aborts the migration of the volume, the source continues the virtual
  machine, which never stopped.
- `vm.send-migration` only starts the send in the background. Its end is the end of the channel,
  and only the exit of the process of the source afterwards shows a successful send.
- After the send, the virtual machine runs on the target, so a failure is only logged for a manual
  cleanup.
- A virtual machine in `ERROR`, whose volume is still migrated to its host, aborts the migration of
  the volume on its deletion, so the volume can be detached.
- cloud-hypervisor keeps the paths of the source in the received configuration, so all sakura-hosts
  need the same `local_vm_storage_path`.
