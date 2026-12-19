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
Volumes, which are stored by an onsen-host with support of volumes. Only their management is
tested here, the attachment by a virtual machine follows with the sakura-part of the volumes.
"""

import uuid

from ainari_sdk import ainari_exceptions
from ainari_sdk import host
from ainari_sdk import quota
from ainari_sdk import volume

from ainari_test.checks import (check, check_equal, check_in, check_not_in, expect_error,
                                exists)
from ainari_test.framework import Suite

suite = Suite("volumes", "creation, resize and deletion of volumes")


@suite.test("an onsen-host supports volumes", provides=("volume_host",))
def volume_host(ctx):
    hosts = [entry for entry in host.list_onsen_hosts(ctx.api)["hosts"]
             if entry["supports_volumes"] and not entry["is_backup_target"]]
    check(hosts, "no onsen-host supports volumes, nfs_server and nfs_export have to be set in "
                 "[storage.local] of its config")
    for entry in hosts:
        ctx.log(f"onsen-host '{entry['name']}' stores volumes ({entry['backend_type']})")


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
