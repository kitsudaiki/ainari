#!/bin/bash
#
# Copyright 2022-2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
#
# Licensed under the Apache License, Version 2.0 (the "License")
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#    http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.
#
# Starts the local docker-compose setup and connects the host to it. Everything in here needs
# root: the veth-pair towards the gateway is moved into the network-namespace of a container and
# the host has to forward and masquerade the traffic of the virtual machines.
#
# Usage:
#   sudo ./testing/local_stack/setup_local_stack.sh          start the stack and connect the host to it
#   sudo ./testing/local_stack/setup_local_stack.sh --down   stop the stack and remove the veth-pair again

set -e

# range of the floating ip-addresses, which is configured in the config of hanami. The host owns
# the first address of that range and is the next hop of the gateway at the edge.
FLOATING_IP_CIDR="10.0.0.0/24"
HOST_ADDRESS="10.0.0.1/24"
# address of the gateway on the other end of the veth-pair. The floating ip-addresses are served
# on that interface, so it sits in the same subnet as the host.
GATEWAY_ADDRESS="10.0.0.254/24"
# owner of the network-namespace of the gateway at the edge of the network, which the veth-pair
# is injected into. It is not the gateway itself, so the veth-pair survives a restart of the
# gateway.
GATEWAY_CONTAINER="torii-public-netns"

PROJECT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"

# The proxies of torii-public pick the sakura-host by the server name of the TLS-connection and
# don't terminate tls, so the external api of the sakura-hosts gets a certificate for the names of
# the proxies. It is signed by a CA, which is created once and kept over all runs, so it only has
# to be trusted once. Its name-constraints limit it to localhost, like the CA of the kind-setup.
PROXY_DOMAIN="ainari.localhost"
CERT_DIR="$PROJECT_DIR/temporary_files/local"
CA_CERT="$CERT_DIR/ainari-local-ca.crt"
CA_KEY="$CERT_DIR/ainari-local-ca.key"
PROXY_CERT="$CERT_DIR/certs/proxy.crt"
PROXY_KEY="$CERT_DIR/certs/proxy.key"

if [ "$EUID" -ne 0 ]; then
    echo "Please run as root (e.g. sudo ./testing/local_stack/setup_local_stack.sh)"
    exit 1
fi

cd "$PROJECT_DIR"

# the interface of the default-route of the host, which the virtual machines reach the internet over
DEFAULT_IF=$(ip route show default | awk '/default/ {print $5}' | head -n 1)

# removes the rules for the traffic of the virtual machines. net.ipv4.ip_forward stays enabled,
# because docker needs it for its own networks as well.
remove_nat_rules() {
    local default_if="$1"
    iptables -t nat -D POSTROUTING -s "$FLOATING_IP_CIDR" -o "$default_if" -j MASQUERADE 2>/dev/null || true
    iptables -D FORWARD -s "$FLOATING_IP_CIDR" -j ACCEPT 2>/dev/null || true
    iptables -D FORWARD -d "$FLOATING_IP_CIDR" -j ACCEPT 2>/dev/null || true
}

# ---------------------------------------------------------------------------------------------
# cleanup of a previous run
# ---------------------------------------------------------------------------------------------
echo "Cleaning up a previous setup ..."
ip link delete veth-host > /dev/null 2>&1 || true

# The LUKS-mappings, loop-devices and NFS-mounts of the volumes are objects of the kernel of the
# host, which neko created, so they survive the containers and are removed here.
#
# A device on an NFS-mount, whose network-namespace is gone, like after the containers were removed
# before their volumes, can't be released anymore and blocks the command in the kernel. So every
# release runs in the background and is given up after a while, which leaves the device until the
# next reboot.
release() {
    "$@" > /dev/null 2>&1 &
    local pid=$!
    for _ in $(seq 1 20); do
        kill -0 "$pid" 2> /dev/null || return 0
        sleep 0.5
    done
    echo "WARNING: '$*' hangs on an unreachable NFS-mount, it is released by the next reboot."
}

cleanup_volumes() {
    for mapping in /dev/mapper/ainari-vol-*; do
        [ -e "$mapping" ] && release dmsetup remove "$(basename "$mapping")"
    done
    # The mounts are taken from the mount-table instead of the directory, because every access to a
    # hard NFS-mount blocks, when its server is gone, like after an interrupted shutdown.
    grep -F " $PROJECT_DIR/temporary_files/local/sakura" /proc/self/mounts | \
        while read -r _ mount_dir _; do
            umount --force --lazy "$mount_dir" > /dev/null 2>&1 || true
        done
    # The loop-devices show their file relative to the root of the NFS-export, so they are found
    # by the name of the file of a volume: '<backend_id>.img'.
    losetup --list --noheadings --output NAME,BACK-FILE | while read -r device file _; do
        if [[ "$file" =~ ^/[0-9a-f-]{36}\.img$ ]]; then
            release losetup --detach "$device"
        fi
    done
    return 0
}

# Stops the stack. The virtual machines, their LUKS-mappings, loop-devices and NFS-mounts are
# removed first, while the NFS-server still runs, because the hard NFS-mounts on the host block
# every access, after their server is gone, and the server can't be stopped, while it serves them.
stop_stack() {
    docker compose stop sakura sakura-2 neko neko-2 > /dev/null 2>&1 || true
    cleanup_volumes
    docker compose down --remove-orphans --volumes
}

if [ "$1" == "--down" ]; then
    stop_stack
    if [ -n "$DEFAULT_IF" ]; then
        remove_nat_rules "$DEFAULT_IF"
    fi
    echo "Stack stopped, the veth-pair and the NAT-rules removed."
    exit 0
fi

stop_stack > /dev/null 2>&1 || true

# the container 'nfs' exports the volumes of onsen with the NFS-server of the kernel
if ! modprobe nfsd; then
    echo "The kernel-module 'nfsd' could not be loaded, so the volumes are not available."
fi

# /dev/kvm belongs to a group, whose id differs between hosts. Sakura runs as a normal user, so
# it needs that group to open the virtual machines.
KVM_GID="$(stat -c '%g' /dev/kvm 2>/dev/null || echo "")"
if [ -z "$KVM_GID" ]; then
    echo "/dev/kvm not found. The host needs kvm to run the virtual machines."
    exit 1
fi
export KVM_GID

# major number of the device-mapper, whose devices of the LUKS-mappings of the volumes sakura opens.
# It differs between the hosts, so it is given to docker-compose.
DM_MAJOR="$(awk '$2 == "device-mapper" {print $1}' /proc/devices)"
if [ -z "$DM_MAJOR" ]; then
    echo "The device-mapper is not available, so the volumes can't be opened by sakura."
fi
export DM_MAJOR

# ---------------------------------------------------------------------------------------------
# check that nothing else on the host owns the floating ip-addresses
# ---------------------------------------------------------------------------------------------
# Another interface in the same subnet steals the traffic of the floating ip-addresses and, if it
# carries the address of the gateway, the host even ignores the arp-requests of the gateway.
# 'uplink0' of testing/local_stack/setup_single_node_uplink.sh is such an interface.
FIP_PREFIX="$(echo "$FLOATING_IP_CIDR" | cut -d. -f1-3)."
CONFLICTS="$(ip -o -4 addr show | awk '{print $2, $4}' | grep " ${FIP_PREFIX}" | awk '{print $1}' | sort -u)"

if [ -n "$CONFLICTS" ]; then
    echo "The following interfaces of the host already have an address in $FLOATING_IP_CIDR:"
    for iface in $CONFLICTS; do
        echo "    $iface"
    done
    echo "They collide with the floating ip-addresses of the setup. Remove them, for example with"
    echo "    sudo ip link delete <interface>"
    echo "or set another range in FLOATING_IP_CIDR of this script and in the config of hanami."
    exit 1
fi

# ---------------------------------------------------------------------------------------------
# certificate of the proxies
# ---------------------------------------------------------------------------------------------
"$PROJECT_DIR/testing/kind/create_local_ca.sh" "$CA_CERT" "$CA_KEY" "ainari local-setup CA" \
    "permitted;DNS:localhost"

echo "Creating the certificate of the proxies for *.$PROXY_DOMAIN ..."
mkdir -p "$(dirname "$PROXY_CERT")"
(
    umask 077
    openssl req -new -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes \
        -keyout "$PROXY_KEY" -subj "/CN=*.$PROXY_DOMAIN" 2> /dev/null |
    openssl x509 -req -CA "$CA_CERT" -CAkey "$CA_KEY" -CAcreateserial -days 365 \
        -out "$PROXY_CERT" \
        -extfile <(printf "subjectAltName=DNS:*.%s\nextendedKeyUsage=serverAuth\n" "$PROXY_DOMAIN") \
        2> /dev/null
)
# nginx reads the key as root, but drops its privileges for the workers
chmod 644 "$PROXY_CERT"

# ---------------------------------------------------------------------------------------------
# start the stack
# ---------------------------------------------------------------------------------------------
# Always rebuild first: starting with stale images silently runs a different version than the one
# in this working tree.
echo "Building the images ..."
# The images of the components are built from the debian-based Dockerfiles, which are easier to
# debug than the nix-based ones. They are built on the image with the toolchain, which is built
# locally with the tag, which dockerfiles/debian_based/Dockerfile_services uses by default, so it
# doesn't have to be published before.
docker build -f dockerfiles/debian_based/Dockerfile_build_base \
    -t kitsudaiki/ainari_build_base_debian:0.5.0 .
docker compose build

echo "Starting the containers ..."
docker compose up -d

echo "Waiting for $GATEWAY_CONTAINER to come up ..."
while ! docker inspect -f '{{.State.Pid}}' "$GATEWAY_CONTAINER" > /dev/null 2>&1 || \
      [ "$(docker inspect -f '{{.State.Pid}}' "$GATEWAY_CONTAINER")" == "0" ]; do
    sleep 1
done

PID=$(docker inspect -f '{{.State.Pid}}' "$GATEWAY_CONTAINER")

# ---------------------------------------------------------------------------------------------
# connect the host to the gateway at the edge of the network
# ---------------------------------------------------------------------------------------------
echo "Injecting veth-gw into $GATEWAY_CONTAINER (pid $PID) ..."
ip link add veth-host type veth peer name veth-gw

# The host only reaches the floating ip-addresses. The internal addresses of the virtual machines
# stay behind the gateway, which translates them.
ip addr add "$HOST_ADDRESS" dev veth-host
ip link set veth-host up

# No checksum offloading: the datapath of the gateway rewrites addresses with incremental
# checksum updates, which are only correct on complete checksums.
ethtool -K veth-host tx off rx off > /dev/null 2>&1 || true

ip link set veth-gw netns "$PID"
nsenter -t "$PID" -n ip addr add "$GATEWAY_ADDRESS" dev veth-gw
nsenter -t "$PID" -n ip link set veth-gw up
nsenter -t "$PID" -n ethtool -K veth-gw tx off rx off > /dev/null 2>&1 || true

# ---------------------------------------------------------------------------------------------
# let the virtual machines reach the internet through the host
# ---------------------------------------------------------------------------------------------
echo "Enabling forwarding and NAT for $FLOATING_IP_CIDR ..."
sysctl -w net.ipv4.ip_forward=1 > /dev/null

if [ -n "$DEFAULT_IF" ]; then
    # remove the rules of a previous run first, so they are not added twice
    remove_nat_rules "$DEFAULT_IF"

    iptables -t nat -A POSTROUTING -s "$FLOATING_IP_CIDR" -o "$DEFAULT_IF" -j MASQUERADE
    iptables -A FORWARD -s "$FLOATING_IP_CIDR" -j ACCEPT
    iptables -A FORWARD -d "$FLOATING_IP_CIDR" -j ACCEPT
else
    echo "WARNING: no default route found on the host, so the virtual machines have no internet."
fi

# ---------------------------------------------------------------------------------------------
# mark the second onsen as backup-target, so isekai stores the backups there
# ---------------------------------------------------------------------------------------------
echo "Marking the onsen of the backups as backup-target ..."
"$PROJECT_DIR/testing/local_stack/mark_backup_targets.sh" \
    "http://127.0.0.1:11417" "http://127.0.0.1:11416" || true

# ---------------------------------------------------------------------------------------------
# isekai, which orchestrates the backups and restores
# ---------------------------------------------------------------------------------------------
ISEKAI_ADDRESS="http://127.0.0.1:11425"

echo "Waiting for isekai at $ISEKAI_ADDRESS ..."
# isekai is restarted by docker, until miko and the other components are reachable
ISEKAI_READY=false
for _ in $(seq 1 60); do
    if curl -sf "$ISEKAI_ADDRESS/v1alpha/is_ready" > /dev/null 2>&1; then
        ISEKAI_READY=true
        break
    fi
    sleep 2
done
if [ "$ISEKAI_READY" != true ]; then
    echo "WARNING: isekai is not ready, so no backups can be created. Check its logs with"
    echo "         docker compose logs isekai"
fi

echo ""
echo "The stack is up. The api is reachable at:"
echo "    miko     http://127.0.0.1:11417"
echo "    hanami   http://127.0.0.1:11418"
echo "    ryokan   http://127.0.0.1:11416"
echo "    omamori  http://127.0.0.1:11421"
echo "    izakaya  http://127.0.0.1:11423"
echo "    omikuji  http://127.0.0.1:11424"
echo "    isekai   http://127.0.0.1:11425"
echo "    torii    http://127.0.0.1:11419"
echo ""
echo "Every virtual machine is reachable over the proxy https://<vm-uuid>.$PROXY_DOMAIN:10042,"
echo "which hanami returns as 'torii_address'. Its certificate is signed by the CA $CA_CERT"
echo "It stays the same over all runs, so it only has to be trusted once, see"
echo "testing/local_stack/Readme.md. Otherwise the clients have to skip the verification."
echo ""
echo "The two sakura-hosts (sakura on torii-vmm and sakura-2 on torii-vmm-2) register themselves"
echo "in hanami, as soon as it is up. The test waits for both of them, before it creates a"
echo "virtual machine, which hanami then puts on one of them."
echo ""
echo "Now the test can be started as a normal user:"
echo "    python3 testing/ainari_test/vm_lifecycle_test.py"
