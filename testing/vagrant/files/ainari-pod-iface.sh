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
# Moves an interface of a network of vagrant into a pod on this virtual machine, so the traffic of
# that network doesn't run over the pod-network of flannel. It runs as the template-service
# ainari-pod-iface@<name> with the settings of /etc/default/ainari-pod-iface-<name>:
#
#   ainari-pod-iface@underlay  the underlay of the gateways, on the virtual machine ainari-torii
#                              (pod of torii-public) and on the sakura-hosts (pod of sakura, whose
#                              torii owns the TAP-devices)
#   ainari-pod-iface@storage   the storage network, on the sakura-hosts (pod of sakura, whose neko
#                              mounts the NFS-exports of the onsen-hosts over it)
#
# The whole interface is moved into the network-namespace of the pod. When the namespace is gone,
# the kernel moves it back into the namespace of the virtual machine, so the service moves it into
# the next pod again. It is found by its mac-address, because its name changes on the way. A
# NFS-mount keeps the namespace alive after the pod is gone, so a new sakura-pod releases the
# stale mounts of the previous pod at its start.
#
# Settings:
#   POD_APP        label 'app' of the pod, which gets the interface
#   IFACE_MAC      mac-address of the interface
#   IFACE_ADDRESS  address of the interface within the pod in CIDR-notation
#   IFACE_MTU      mtu of the network
#   IFACE_NAME     name of the interface within the pod, like torii.underlay.iface or
#                  sakura.storageNetwork.iface

set -u

: "${POD_APP:?}" "${IFACE_MAC:?}" "${IFACE_ADDRESS:?}" "${IFACE_MTU:?}" "${IFACE_NAME:?}"
NAMESPACE="ainari"

CRICTL=(k3s crictl)

# name of the interface with the mac-address in the namespace of this virtual machine, empty, if it
# is within a pod
host_iface() {
    ip -o link show | awk -v mac="$IFACE_MAC" '$0 ~ "link/ether " mac { sub(":$", "", $2); sub("@.*", "", $2); print $2 }'
}

while true; do
    IFACE="$(host_iface)"
    if [ -n "$IFACE" ]; then
        SANDBOX_ID="$("${CRICTL[@]}" pods --namespace "$NAMESPACE" --label "app=$POD_APP" \
            --state ready -q 2> /dev/null | head -n 1)"
        if [ -n "$SANDBOX_ID" ]; then
            SANDBOX_PID="$("${CRICTL[@]}" inspectp -o go-template --template '{{.info.pid}}' \
                "$SANDBOX_ID" 2> /dev/null)"
            if [ -n "$SANDBOX_PID" ] && [ "$SANDBOX_PID" != "0" ]; then
                echo "Moving $IFACE into the pod of $POD_APP (pid $SANDBOX_PID) ..."
                ip link set "$IFACE" down
                if ! ip link set "$IFACE" netns "$SANDBOX_PID"; then
                    echo "Failed to move $IFACE into the pod, retrying ..."
                elif nsenter -t "$SANDBOX_PID" -n ip link set "$IFACE" name "$IFACE_NAME" \
                    && nsenter -t "$SANDBOX_PID" -n ip link set "$IFACE_NAME" mtu "$IFACE_MTU" \
                    && nsenter -t "$SANDBOX_PID" -n ip addr replace "$IFACE_ADDRESS" dev "$IFACE_NAME" \
                    && nsenter -t "$SANDBOX_PID" -n ip link set "$IFACE_NAME" up; then
                    echo "The pod of $POD_APP has $IFACE_NAME with $IFACE_ADDRESS."
                else
                    # back into this virtual machine, so it is moved and configured again
                    echo "Failed to configure $IFACE_NAME within the pod, retrying ..."
                    POD_IFACE="$(nsenter -t "$SANDBOX_PID" -n bash -c "$(declare -f host_iface); IFACE_MAC=$IFACE_MAC host_iface")"
                    [ -n "$POD_IFACE" ] && nsenter -t "$SANDBOX_PID" -n ip link set "$POD_IFACE" netns 1
                fi
            fi
        fi
    fi
    sleep 2
done
