#!/bin/bash
set -euo pipefail

# Directory with the volumes of onsen, which is shared with the onsen-container
EXPORT_DIR=/exports/volumes

# onsen runs as user 'ainari' (uid 1000) and creates the files of the volumes
mkdir -p "$EXPORT_DIR"
chown 1000:1000 "$EXPORT_DIR"

# neko opens the files as root, so root is not mapped to an unprivileged user. Only the cipher-text
# of the volumes is stored here.
echo "$EXPORT_DIR *(rw,sync,no_subtree_check,no_root_squash,fsid=1)" > /etc/exports

mount -t nfsd nfsd /proc/fs/nfsd 2>/dev/null || true
rpcbind
exportfs -ra
# only NFSv4, which needs neither the mount-daemon nor the lock-daemon of the clients
rpc.nfsd --no-nfs-version 3 8
exec rpc.mountd --no-nfs-version 3 --foreground
