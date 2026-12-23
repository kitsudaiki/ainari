# Architecture Overview

Ainari is an IaaS stack built of micro-services. Each component has its own REST-API with a public
and an internal port and is only reachable over TLS. The overview below shows how the components
are distributed over the hosts and how they are connected:

![Overview](/img/architecture_overview_detailed.svg)

## Control plane

The control plane components are stateless, can be replicated and keep their state in MySQL. Every
request of a user is authenticated with a JWT of Miko.

### Miko

Miko is the authentication service and the most trusted component of the stack. It manages users,
projects and quotas. A login returns a short-lived JWT and a refresh-token, which the user sends
to all other components.

The other components verify the JWT themselves with the public keys of Miko, so Miko is not asked
for every request. They sync the revocation-state of Miko (ended sessions, changed roles, locked
projects) every few seconds, so revoked tokens are rejected quickly.

### Hanami

Hanami manages the compute and network resources.

- Selects the Sakura-host of a new virtual machine and sends the requests to create, start or
  migrate it.
- Manages networks, floating IPs and network filters and configures all Torii gateways for them.

### Ryokan

Ryokan manages the storage and the Onsen-hosts.

- Converts uploaded images and encrypts them with a key of Omamori, before they are stored in an
  Onsen.
- Tracks images, snapshots and volumes: which Onsen stores them and to which virtual machine a
  volume is attached (at most one).

### Omamori

Omamori is the key-manager. It stores the secrets of images, snapshots and volumes and can upload,
generate and download keys.

### Izakaya

Izakaya is the MLS (Messaging Layer Security) delivery service. The Torii gateways use it to agree
on the keys of the IPsec encryption between the hosts. It has no public API.

### Omikuji

Omikuji collects the error- and audit-logs of all components.

### Isekai

Isekai is the orchestrator for backup and disaster recovery. It stores the backups of virtual
machines and projects on Onsen-hosts, which are marked as backup targets.

## Hosts

### Sakura

Sakura runs on every compute host and manages the virtual machines with cloud-hypervisor.

- The root-disk of a virtual machine is a local disk or a volume of an Onsen.
- Privileged steps, like the NFS-mount and LUKS of the volumes, are done by the root-wrapper Neko
  beside Sakura, so only this host sees the plain data of a volume.
- Virtual machines with a volume can be migrated live to another host (see
  [Attachment of a volume](../developer/sequence_diagrams/volume_attach.md)).

### Onsen

Onsen is the storage-pool on the storage hosts. It is only reachable over the internal network.

- Stores images and snapshots, which are already encrypted before Ryokan and Sakura upload them.
- Exports volumes as LUKS files over NFS to the Sakura-hosts, so it only stores their cipher-text.

### Torii

Torii is the gateway and is configured by Hanami. There is one public Torii on the edge and one
Torii on each Sakura-host.

- Connects the virtual machines with each other and with the internet: VXLAN, encrypted with IPsec,
  between the hosts and floating IPs on the public Torii.
- Provides a proxy from the user to the control endpoints of a virtual machine on its Sakura-host.
  The TLS connection is not terminated, so it stays end-to-end encrypted, also after a migration.

## Clients

- [Dashboard](/user/dashboard/dashboard/)
- [CLI](/user/cli_sdk/cli_sdk_docu/)
- [Python-SDK](/user/cli_sdk/cli_sdk_docu/#__tabbed_2_2)
