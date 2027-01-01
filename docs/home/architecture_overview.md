# Architecture Overview

Ainari consist of a micro-service architecture. The overview of the current state of the setup is
shown and described below:

![Overview](/img/architecture_overview_detailed.svg)

## Core-Components

### Miko

Miko is the most trustworthy component of the setup and provides the authentication service. It
provides user-, project- and quota-management. Whenever users want to interact with the backend,
they first log in over Miko, which starts a session and returns a short-living JWT-token together
with a refresh-token. With this token the user can access all other components.

- Miko signs the tokens with its private key. The other components verify them themselves with the
  public keys of Miko, so Miko is not asked for every request.
- The components sync the revocation-state of Miko every few seconds (ended sessions, changed
  roles, deleted users and projects, locked projects), so revoked tokens are rejected quickly.
- Long-running jobs, like backups or migrations, use their own job-sessions, which are not ended by
  a logout of the user.

### Sakura

Sakura is the compute hosts of this IaaS stack. It manage the cloud hypervisor VMs.

The root-disk of a virtual machine is a local disk of the host or a volume of an Onsen. Sakura
opens a volume with LUKS, so only this host sees its plain data. The privileged steps, like the
NFS-mount and LUKS, are executed by the root-wrapper Neko, which runs beside Sakura. Virtual
machines with a volume can be migrated live to another host
(see [Attachment of a volume](../developer/sequence_diagrams/volume_attach.md)).

### Hanami

Hanami manage the Sakura-hosts. Whenever a new virtual machine is requested by the user, this
request goes against Hanami, which selects the Sakura-host of the new model and configures the Torii
for the new connection. Also the handling of networks, floating ips and network filters is done by
Hanami.

### Torii

Torii is the gateway-component, is configured by hanami and handles 2 different pathways:

1. It is basically only a layer-3-proxy. Torii creates a port for each virtual machine and the user
   can directly interact with the Sakura compute host, which holds the VM. Torii doesn't terminate
   the HTTPS-connection between the user and the Sakura-host, which basically provides an end-to-end
   encrypted connection for all user interactions with the control endpoints for the VM. The path
   was added to the setup instead of direct access to the compute host, to make later added
   migration of virtual machines easier for the user to handle.

2. Torii also provides the networks between the virtual machines and from the virtual machines to
   the internet. There is a public Torii as gateway to the outside and one Torii on each Sakura
   Host.

### Onsen

The Onsen is the storage-pool all images and snapshots from the Ryokan and Sakura are stored
here. This component is/must not be accessible from the internet. Its REST-API only has internal
endpoints, which are protected by the internal API-key and, like for all other components, by the
JWT-token of the user, which is verified with the keys of Miko. The Ryokan and Sakura store and
read the files over this API on behalf of the user, which is secured by TLS like the APIs of all
other components.
All images and snapshots are already encrypted, before they are sent to the Onsen.

An Onsen can also store volumes, the network-disks of the virtual machines, in its storage-backend
(local files, which the Sakura-hosts mount over NFS). It only stores their cipher-text.

The files of the object store are stored flat under their UUID. Only their download is possible
with the internal API-key alone, without the token of a user, so Ryokan can serve the public files.

### Ryokan

Ryokan manage the Onsen-hosts. Images for new virtual machines
can be uploaded, and will be converted and against a key from Omamori encrypted before the files are
placed in the Onsen.

Ryokan also manages the volumes: which Onsen stores a volume, its secret in Omamori and to which
virtual machine it is attached, so a volume is used by at most one virtual machine.

Ryokan also provides the object store, a directory tree of files of a project:

- The tree is stored in the database of Ryokan, the files encrypted on the Onsen-hosts.
- Private files are encrypted with a secret of the project in Omamori, public files with a key
  of the config of Ryokan.
- Public files and directories are served by Ryokan without token.

### Omikuji

Omikuji is the central point to collect error- and audit-log entries from all components of the stack.

### Izakaya

Izakaya provide the key-exchange mechanism to provide keys to the hosts for the IPsec encryption. It
uses the MLS (Messaging Layer Security) for the exchange.

### Omamori

Omamori is the key-manager and protects the secrets of the infrastructure. It provides basic functionality
to upload, generate and download keys.

### Isekai

Isekai is the orchestrator for backup and disaster recovery, for example in case the deployment is
hit by a white truck. The backup data are stored in ryokan and the onsen instances, which are
explicitly marked as backup targets.

## other

### Dashboard

See [Dashboard docu](/user/dashboard/dashboard/)

### Python-SDK

See [Python SDK docu](/user/cli_sdk/cli_sdk_docu/#__tabbed_2_2)

### CLI

See [CLI docu](/user/cli_sdk/cli_sdk_docu/)
