#!/bin/bash
set -euo pipefail

# Directory with the volumes of onsen, which is shared with the onsen-container
EXPORT_DIR=/exports/volumes

# onsen runs as user 'ainari' (uid 1000) and creates the files of the volumes
mkdir -p "$EXPORT_DIR"
chown 1000:1000 "$EXPORT_DIR"

# neko opens the files as root, so root is not mapped to an unprivileged user. Only the cipher-text
# of the volumes is stored here.
#
# The export is the root of the pseudo-filesystem of NFSv4 (fsid=0), so the clients mount it as
# "nfs:/". The root of the container is an overlayfs, which can't be exported, so the default
# pseudo-root "/" would fail and every lookup of the path of the export with it.
echo "$EXPORT_DIR *(rw,sync,no_subtree_check,no_root_squash,fsid=0)" > /etc/exports

# The threads of the NFS-server run in the kernel and not as processes of the container. They are
# stopped explicitly, when the container stops, because the container can't be removed, while
# they still serve clients.
stop_server() {
    exportfs -ua
    rpc.nfsd 0
    kill "$MOUNTD_PID" 2>/dev/null || true
    exit 0
}
trap stop_server TERM INT

mount -t nfsd nfsd /proc/fs/nfsd 2>/dev/null || true
rpcbind
exportfs -ra
# only NFSv4, which needs neither the mount-daemon nor the lock-daemon of the clients
rpc.nfsd --no-nfs-version 3 8
rpc.mountd --no-nfs-version 3 --foreground &
MOUNTD_PID=$!
wait "$MOUNTD_PID"
