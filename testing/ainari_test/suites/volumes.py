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

"""
Volumes, which are stored by an onsen-host with support of volumes, and virtual machines, whose
root-disk is a volume.
"""

import re
import uuid

from ainari_sdk import ainari_exceptions
from ainari_sdk import host
from ainari_sdk import quota
from ainari_sdk import task
from ainari_sdk import virtual_machine
from ainari_sdk import volume

from ainari_test.checks import (check, check_equal, check_in, check_not_in, expect_error,
                                exists)
from ainari_test.framework import Suite
from ainari_test.waiting import wait_for_task, wait_for_vm_state, wait_until

suite = Suite("volumes", "volumes and virtual machines with a volume as root-disk",
              depends=("hosts", "resources"))


@suite.test("an onsen-host supports volumes", provides=("volume_host",))
def volume_host(ctx):
    hosts = [entry for entry in host.list_onsen_hosts(ctx.api)["hosts"]
             if entry["supports_volumes"] and not entry["is_backup_target"]]
    check(hosts, "no onsen-host supports volumes, nfs_server and nfs_export have to be set in "
                 "[storage.local] of its config")
    for entry in hosts:
        ctx.log(f"onsen-host '{entry['name']}' stores volumes ({entry['backend_type']})")
    ctx.state["volume_host"] = hosts[0]["uuid"]


@suite.test("create volume", requires=("volume_host",), provides=("volume",))
def create_volume(ctx):
    name = ctx.name("volume")
    result = volume.create_volume(ctx.api, name, 1)
    volume_uuid = result["uuid"]
    ctx.cleanup.add("volume", volume_uuid, name,
                    lambda: volume.delete_volume(ctx.api, volume_uuid),
                    lambda: exists(volume.get_volume, ctx.api, volume_uuid))
    ctx.state["volume"] = volume_uuid

    check_equal(result["name"], name, "name of the volume")
    check_equal(result["size"], 1, "size of the volume")
    check_equal(result["volume_status"], "AVAILABLE", "status of the new volume")
    check_equal(result["is_initialized"], False, "initialization of the new volume")
    check_equal(result["is_snapshot"], False, "snapshot-flag of the new volume")
    check_equal(result["attached_vm_uuid"], None, "virtual machine of the new volume")
    ctx.log(f"volume {volume_uuid}")


@suite.test("get, list and count volume", requires=("volume",))
def get_volume(ctx):
    volume_uuid = ctx.state["volume"]
    check_equal(volume.get_volume(ctx.api, volume_uuid)["uuid"], volume_uuid, "uuid of the volume")
    check_in(volume_uuid, [entry["uuid"] for entry in volume.list_volumes(ctx.api)["volumes"]],
             "created volume in list")
    check(volume.get_volume_count(ctx.api)["number_of_items"] >= 1, "no volume counted")


@suite.test("unknown volume is not found")
def unknown_volume(ctx):
    expect_error(ainari_exceptions.NotFoundException, volume.get_volume, ctx.api,
                 str(uuid.uuid4()))


@suite.test("invalid size is rejected", requires=("volume_host",))
def invalid_size(ctx):
    expect_error(ainari_exceptions.BadRequestException,
                 volume.create_volume, ctx.api, ctx.name("invalid-volume"), 0)


@suite.test("volume over the quota is rejected", requires=("volume_host",))
def volume_over_quota(ctx):
    max_size = quota.get_own_quota(ctx.api)["max_volume_size"]
    expect_error(ainari_exceptions.ConflictException,
                 volume.create_volume, ctx.api, ctx.name("too-big-volume"), max_size + 1)


@suite.test("resize volume", requires=("volume",))
def resize_volume(ctx):
    volume_uuid = ctx.state["volume"]
    result = volume.resize_volume(ctx.api, volume_uuid, 2)
    check_equal(result["size"], 2, "size of the grown volume")
    check_equal(result["volume_status"], "AVAILABLE", "status of the grown volume")

    # a volume never shrinks
    expect_error(ainari_exceptions.BadRequestException,
                 volume.resize_volume, ctx.api, volume_uuid, 1)
    expect_error(ainari_exceptions.BadRequestException,
                 volume.resize_volume, ctx.api, volume_uuid, 2)
    check_equal(volume.get_volume(ctx.api, volume_uuid)["size"], 2, "size after shrinking")


@suite.test("delete volume", requires=("volume",))
def delete_volume(ctx):
    volume_uuid = ctx.state["volume"]
    volume.delete_volume(ctx.api, volume_uuid)
    ctx.cleanup.discard(volume_uuid)
    expect_error(ainari_exceptions.NotFoundException, volume.get_volume, ctx.api, volume_uuid)
    check_not_in(volume_uuid,
                 [entry["uuid"] for entry in volume.list_volumes(ctx.api)["volumes"]],
                 "deleted volume in list")


def create_volume_vm(ctx, suffix: str, image_uuid=None, volume_size=None,
                     volume_uuid=None) -> str:
    """
    Creates a virtual machine with a volume as root-disk, registers it for the cleanup and
    returns its uuid.
    """
    name = ctx.name(suffix)
    reserved = virtual_machine.create_full_virtual_machine(
        ctx.api, name, ctx.state["vm_type"], ctx.state["network"], image_uuid,
        ctx.state["public_key"], volume_size=volume_size, volume_uuid=volume_uuid)
    vm_uuid = reserved["uuid"]
    ctx.cleanup.add("virtual_machine", vm_uuid, name,
                    lambda: virtual_machine.delete_virtual_machine(ctx.api, vm_uuid),
                    lambda: exists(virtual_machine.get_virtual_machine, ctx.api, vm_uuid))
    ctx.log(f"{name}: {vm_uuid}")
    return vm_uuid


def delete_volume_vm(ctx, vm_uuid: str, volume_uuid: str) -> dict:
    """
    Deletes a virtual machine with a volume and waits, until its volume is detached again.
    """
    virtual_machine.delete_virtual_machine(ctx.api, vm_uuid)
    ctx.cleanup.discard(vm_uuid)

    def detached():
        data = volume.get_volume(ctx.api, volume_uuid)
        return data if data["volume_status"] == "AVAILABLE" else None

    return wait_until(detached, ctx.config.delete_timeout, f"volume {volume_uuid} detached")


@suite.test("virtual machine with a new volume",
            requires=("volume_host", "network", "vm_type", "image", "public_key"),
            provides=("volume_vm",))
def vm_with_new_volume(ctx):
    vm_uuid = create_volume_vm(ctx, "volume-vm", image_uuid=ctx.state["image"],
                               volume_size=ctx.config.disk_size)
    vm_data = wait_for_vm_state(ctx.api, vm_uuid, "RUNNING", ctx.config.vm_create_timeout)
    check_equal(vm_data["disk_type"], "VOLUME", "disk-type of the virtual machine")
    check_equal(vm_data["disk_size"], 0, "local disk of the virtual machine")

    # the volume was created by the client with the name of the virtual machine
    root_name = f"{ctx.name('volume-vm')}-root"
    volumes = [entry for entry in volume.list_volumes(ctx.api)["volumes"]
               if entry["name"] == root_name]
    check_equal(len(volumes), 1, "number of root-volumes of the virtual machine")
    volume_uuid = volumes[0]["uuid"]
    ctx.cleanup.add("volume", volume_uuid, root_name,
                    lambda: volume.delete_volume(ctx.api, volume_uuid),
                    lambda: exists(volume.get_volume, ctx.api, volume_uuid))

    data = volume.get_volume(ctx.api, volume_uuid)
    check_equal(data["volume_status"], "IN_USE", "status of the root-volume")
    check_equal(data["attached_vm_uuid"], vm_uuid, "virtual machine of the root-volume")
    check_equal(data["is_initialized"], True, "initialization of the root-volume")
    ctx.state["volume_vm"] = (vm_uuid, volume_uuid)


@suite.test("volume can't be used by a second virtual machine", requires=("volume_vm",))
def second_vm_rejected(ctx):
    _, volume_uuid = ctx.state["volume_vm"]
    expect_error(ainari_exceptions.ConflictException,
                 virtual_machine.create_full_virtual_machine, ctx.api,
                 ctx.name("second-volume-vm"), ctx.state["vm_type"], ctx.state["network"],
                 None, ctx.state["public_key"], volume_uuid=volume_uuid)
    check_equal(volume.get_volume(ctx.api, volume_uuid)["volume_status"], "IN_USE",
                "status of the root-volume after the rejection")


@suite.test("snapshot of a virtual machine with a volume is a snapshot-volume",
            requires=("volume_vm",), provides=("volume_snapshot",))
def save_volume_snapshot(ctx):
    vm_uuid, volume_uuid = ctx.state["volume_vm"]
    torii_address = virtual_machine.get_virtual_machine(ctx.api, vm_uuid)["torii_address"]
    name = ctx.name("volume-snapshot")
    result = task.create_snapshot_save_task(ctx.api, torii_address, vm_uuid, name)

    # the snapshot is registered in ryokan before the task is queued
    match = re.search(r"snapshot-volume ([0-9a-f-]{36})", result["description"])
    check(match is not None, f"no snapshot-volume in task '{result['description']}'")
    snapshot_uuid = match.group(1)
    ctx.cleanup.add("volume", snapshot_uuid, name,
                    lambda: volume.delete_volume(ctx.api, snapshot_uuid),
                    lambda: exists(volume.get_volume, ctx.api, snapshot_uuid))
    wait_for_task(ctx.api, torii_address, result["uuid"], ctx.config.task_timeout)

    data = volume.get_volume(ctx.api, snapshot_uuid)
    check_equal(data["name"], name, "name of the snapshot-volume")
    check_equal(data["is_snapshot"], True, "snapshot-flag of the snapshot-volume")
    check_equal(data["volume_status"], "AVAILABLE", "status of the snapshot-volume")
    check_equal(data["is_initialized"], True, "initialization of the snapshot-volume")
    check_equal(data["attached_vm_uuid"], None, "virtual machine of the snapshot-volume")
    check_equal(data["size"], volume.get_volume(ctx.api, volume_uuid)["size"],
                "size of the snapshot-volume")
    check_equal(virtual_machine.get_virtual_machine(ctx.api, vm_uuid)["vm_state"], "RUNNING",
                "state after the snapshot")
    ctx.state["volume_snapshot"] = snapshot_uuid
    ctx.log(f"snapshot-volume {snapshot_uuid}")


@suite.test("snapshot-volume can't be the root-disk", requires=("volume_snapshot",))
def snapshot_not_root_disk(ctx):
    expect_error(ainari_exceptions.ConflictException,
                 virtual_machine.create_full_virtual_machine, ctx.api,
                 ctx.name("snapshot-root-vm"), ctx.state["vm_type"], ctx.state["network"],
                 None, ctx.state["public_key"], volume_uuid=ctx.state["volume_snapshot"])


@suite.test("restore of an image into a virtual machine with a volume is rejected",
            requires=("volume_vm", "image"))
def restore_image_into_volume_vm(ctx):
    vm_uuid, _ = ctx.state["volume_vm"]
    torii_address = virtual_machine.get_virtual_machine(ctx.api, vm_uuid)["torii_address"]
    expect_error(ainari_exceptions.BadRequestException, task.create_snapshot_restore_task,
                 ctx.api, torii_address, vm_uuid, ctx.state["image"])


@suite.test("restore snapshot-volume", requires=("volume_snapshot",))
def restore_volume_snapshot(ctx):
    vm_uuid, volume_uuid = ctx.state["volume_vm"]
    torii_address = virtual_machine.get_virtual_machine(ctx.api, vm_uuid)["torii_address"]
    before = volume.get_volume(ctx.api, volume_uuid)

    # a volume, which is no snapshot, is not restored
    expect_error(ainari_exceptions.BadRequestException,
                 task.create_snapshot_volume_restore_task, ctx.api, torii_address, vm_uuid,
                 volume_uuid)

    result = task.create_snapshot_volume_restore_task(ctx.api, torii_address, vm_uuid,
                                                      ctx.state["volume_snapshot"])
    wait_for_task(ctx.api, torii_address, result["uuid"], ctx.config.task_timeout)
    wait_for_vm_state(ctx.api, vm_uuid, "RUNNING", ctx.config.task_timeout)

    # the volume keeps its uuid and name, the snapshot stays unchanged
    after = volume.get_volume(ctx.api, volume_uuid)
    check_equal(after["name"], before["name"], "name of the restored volume")
    check_equal(after["volume_status"], "IN_USE", "status of the restored volume")
    check_equal(after["attached_vm_uuid"], vm_uuid, "virtual machine of the restored volume")
    check_equal(volume.get_volume(ctx.api, ctx.state["volume_snapshot"])["volume_status"],
                "AVAILABLE", "status of the snapshot-volume after the restore")


@suite.test("delete snapshot-volume", requires=("volume_snapshot",))
def delete_volume_snapshot(ctx):
    snapshot_uuid = ctx.state["volume_snapshot"]
    volume.delete_volume(ctx.api, snapshot_uuid)
    ctx.cleanup.discard(snapshot_uuid)
    expect_error(ainari_exceptions.NotFoundException, volume.get_volume, ctx.api, snapshot_uuid)


@suite.test("deleted virtual machine releases its volume", requires=("volume_vm",),
            provides=("released_volume",))
def vm_deletion_releases_volume(ctx):
    vm_uuid, volume_uuid = ctx.state["volume_vm"]
    data = delete_volume_vm(ctx, vm_uuid, volume_uuid)
    check_equal(data["attached_vm_uuid"], None, "virtual machine of the released volume")
    check_equal(data["is_initialized"], True, "initialization of the released volume")
    ctx.state["released_volume"] = volume_uuid


@suite.test("used volume boots a new virtual machine", requires=("released_volume",))
def vm_with_used_volume(ctx):
    volume_uuid = ctx.state["released_volume"]

    # the content of a used volume is never overwritten by an image
    expect_error(ainari_exceptions.BadRequestException,
                 virtual_machine.create_full_virtual_machine, ctx.api,
                 ctx.name("image-on-used-volume"), ctx.state["vm_type"], ctx.state["network"],
                 ctx.state["image"], ctx.state["public_key"], volume_uuid=volume_uuid)
    wait_until(lambda: volume.get_volume(ctx.api, volume_uuid)["volume_status"] == "AVAILABLE",
               ctx.config.delete_timeout, f"volume {volume_uuid} available")

    vm_uuid = create_volume_vm(ctx, "reused-volume-vm", volume_uuid=volume_uuid)
    wait_for_vm_state(ctx.api, vm_uuid, "RUNNING", ctx.config.vm_create_timeout)
    check_equal(volume.get_volume(ctx.api, volume_uuid)["attached_vm_uuid"], vm_uuid,
                "virtual machine of the reused volume")

    delete_volume_vm(ctx, vm_uuid, volume_uuid)
    volume.delete_volume(ctx.api, volume_uuid)
    ctx.cleanup.discard(volume_uuid)
