# Copyright 2022-2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
#
# Licensed under the Apache License, Version 2.0 (the "License");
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

from typing import Optional

from . import ainari_request
from . import volume
from .access_context import AccessContext


def reserve_virtual_machine(context: AccessContext,
                            name: str,
                            vm_type_uuid: str,
                            network_uuid: str,
                            isolated_host: bool = False,
                            host_uuid: str = None,
                            disk_type: str = "LOCAL") -> dict:
    """
    Reserves a new virtual machine on one of the sakura-hosts. The image and the public-key are
    not deployed here, but by the task of create_virtual_machine.

    The number of cores, the memory and the size of the local root-disk are taken from the given
    vm-type. With isolated_host, the virtual machine is only placed on a host, which is isolated
    for the project of the user. With host_uuid, an admin places the virtual machine on this
    specific sakura-host, which fails, if the host has not enough free resources. disk_type is
    "LOCAL" for a local root-disk with the disk-size of the vm-type or "VOLUME" for a volume,
    which is given to create_virtual_machine.
    """
    path = "/v1alpha/virtual_machine"
    json_body = {
        "name": name,
        "vm_type_uuid": vm_type_uuid,
        "network_uuid": network_uuid,
        "isolated_host": isolated_host,
        "disk_type": disk_type,
    }
    if host_uuid is not None:
        json_body["host_uuid"] = host_uuid
    return ainari_request.send_post_request(context,
                                            context.hanami_address,
                                            path,
                                            json_body)


def create_virtual_machine(context: AccessContext,
                           torii_address: str,
                           virtual_machine_uuid: str,
                           image_uuid: Optional[str],
                           public_key_uuid: str,
                           volume_uuid: Optional[str] = None) -> dict:
    """
    Creates a task on the sakura-host of a reserved virtual machine, which installs the image and
    the public-key in the virtual machine and boots it.

    A virtual machine, which was reserved with the disk-type "VOLUME", gets the volume_uuid. A new
    volume needs an image, a volume, which was already used, needs none.
    """
    path = f"/v1alpha/virtual_machine/{virtual_machine_uuid}"
    json_body = {
        "vm_uuid": virtual_machine_uuid,
        "public_key_uuid": public_key_uuid,
    }
    if image_uuid is not None:
        json_body["image_uuid"] = image_uuid
    if volume_uuid is not None:
        json_body["volume_uuid"] = volume_uuid
    return ainari_request.send_post_request(context,
                                            torii_address,
                                            path,
                                            json_body)


def create_full_virtual_machine(context: AccessContext,
                                name: str,
                                vm_type_uuid: str,
                                network_uuid: str,
                                image_uuid: Optional[str],
                                public_key_uuid: str,
                                volume_size: Optional[int] = None,
                                volume_uuid: Optional[str] = None,
                                isolated_host: bool = False,
                                host_uuid: str = None) -> dict:
    """
    Reserves a virtual machine and creates it on its sakura-host and returns the reservation.

    Without volume_size and volume_uuid, the root-disk is a local disk with the disk-size of the
    vm-type. With volume_size, a new volume with this size in GiB is created first, which is
    deleted again, if the virtual machine can't be reserved or created. An existing volume of
    volume_uuid is never deleted.
    """
    if volume_size is not None and volume_uuid is not None:
        raise ValueError("a virtual machine can't get a new and an existing volume")

    own_volume = None
    if volume_size is not None:
        own_volume = volume.create_volume(context, f"{name}-root", volume_size)["uuid"]
        volume_uuid = own_volume
    disk_type = "LOCAL" if volume_uuid is None else "VOLUME"

    reserved = None
    try:
        reserved = reserve_virtual_machine(context, name, vm_type_uuid, network_uuid,
                                           isolated_host=isolated_host, host_uuid=host_uuid,
                                           disk_type=disk_type)
        create_virtual_machine(context, reserved["torii_address"], reserved["uuid"],
                               image_uuid, public_key_uuid, volume_uuid=volume_uuid)
    except Exception:
        # nothing of a failed creation is left behind, an existing volume is kept
        if reserved is not None:
            delete_virtual_machine(context, reserved["uuid"])
        if own_volume is not None:
            volume.delete_volume(context, own_volume)
        raise
    return reserved


def start_virtual_machine(context: AccessContext,
                          torii_address: str,
                          virtual_machine_uuid: str) -> dict:
    """
    Creates a task on the sakura-host of a virtual machine, which boots the stopped virtual
    machine again.
    """
    path = f"/v1alpha/virtual_machine/{virtual_machine_uuid}/start"
    return ainari_request.send_post_request(context,
                                            torii_address,
                                            path,
                                            {})


def stop_virtual_machine(context: AccessContext,
                         torii_address: str,
                         virtual_machine_uuid: str) -> dict:
    """
    Creates a task on the sakura-host of a virtual machine, which shuts down the virtual
    machine. It keeps all of its resources, so it can be started again later.
    """
    path = f"/v1alpha/virtual_machine/{virtual_machine_uuid}/stop"
    return ainari_request.send_post_request(context,
                                            torii_address,
                                            path,
                                            {})


def reboot_virtual_machine(context: AccessContext,
                           torii_address: str,
                           virtual_machine_uuid: str) -> dict:
    """
    Creates a task on the sakura-host of a virtual machine, which reboots the running virtual
    machine.
    """
    path = f"/v1alpha/virtual_machine/{virtual_machine_uuid}/reboot"
    return ainari_request.send_post_request(context,
                                            torii_address,
                                            path,
                                            {})


def get_virtual_machine(context: AccessContext,
                        virtual_machine_uuid: str) -> dict:
    path = f"/v1alpha/virtual_machine/{virtual_machine_uuid}"
    return ainari_request.send_get_request(context,
                                           context.hanami_address,
                                           path,
                                           "")


def list_virtual_machines(context: AccessContext) -> dict:
    path = "/v1alpha/virtual_machine"
    return ainari_request.send_get_request(context,
                                           context.hanami_address,
                                           path,
                                           "")


def get_virtual_machine_count(context: AccessContext) -> dict:
    path = "/v1alpha/virtual_machine/count"
    return ainari_request.send_get_request(context,
                                           context.hanami_address,
                                           path,
                                           "")


def migrate_virtual_machine(context: AccessContext,
                            virtual_machine_uuid: str,
                            target_host_uuid: str,
                            live: bool = None) -> dict:
    """
    Moves a virtual machine to another sakura-host, which is only allowed for admins. The
    migration runs in the background, so the call returns, as soon as it was accepted, with the
    uuids of the virtual machine and of its current and its new host.

    With `live` set to True, a running virtual machine with a volume is moved without stopping
    it, False forces a cold migration and None lets hanami decide (live for a running virtual
    machine with a volume, otherwise cold).
    """
    path = f"/v1alpha/virtual_machine/{virtual_machine_uuid}/migrate/admin"
    json_body = {
        "target_host_uuid": target_host_uuid,
    }
    if live is not None:
        json_body["live"] = live
    return ainari_request.send_post_request(context,
                                            context.hanami_address,
                                            path,
                                            json_body)


def delete_virtual_machine(context: AccessContext,
                           virtual_machine_uuid: str):
    path = f"/v1alpha/virtual_machine/{virtual_machine_uuid}"
    ainari_request.send_delete_request(context,
                                       context.hanami_address,
                                       path,
                                       "")


def delete_all_virtual_machines(context: AccessContext):
    body = list_virtual_machines(context)["virtual_machines"]
    for entry in body:
        delete_virtual_machine(context, entry["uuid"])
