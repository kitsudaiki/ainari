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

from . import ainari_request
from .access_context import AccessContext


def create_volume(context: AccessContext,
                  name: str,
                  size: int) -> dict:
    """
    Creates a new, empty volume with the given size in GiB, which can be attached by every
    sakura-host as disk of a virtual machine.
    """
    path = "/v1alpha/volume"
    json_body = {
        "name": name,
        "size": size,
    }
    return ainari_request.send_post_request(context,
                                            context.ryokan_adress,
                                            path,
                                            json_body)


def get_volume(context: AccessContext,
               volume_uuid: str) -> dict:
    path = f"/v1alpha/volume/{volume_uuid}"
    return ainari_request.send_get_request(context,
                                           context.ryokan_adress,
                                           path,
                                           "")


def list_volumes(context: AccessContext) -> dict:
    path = "/v1alpha/volume"
    return ainari_request.send_get_request(context,
                                           context.ryokan_adress,
                                           path,
                                           "")


def get_volume_count(context: AccessContext) -> dict:
    path = "/v1alpha/volume/count"
    return ainari_request.send_get_request(context,
                                           context.ryokan_adress,
                                           path,
                                           "")


def resize_volume(context: AccessContext,
                  volume_uuid: str,
                  size: int) -> dict:
    """
    Grows a volume, which is not used by a virtual machine, to the new size in GiB.
    """
    path = f"/v1alpha/volume/{volume_uuid}/size"
    json_body = {
        "size": size,
    }
    return ainari_request.send_put_request(context,
                                           context.ryokan_adress,
                                           path,
                                           json_body)


def delete_volume(context: AccessContext,
                  volume_uuid: str):
    """
    Deletes a volume, which is not used by a virtual machine.
    """
    path = f"/v1alpha/volume/{volume_uuid}"
    ainari_request.send_delete_request(context,
                                       context.ryokan_adress,
                                       path,
                                       "")


def delete_all_volumes(context: AccessContext):
    body = list_volumes(context)["volumes"]
    for entry in body:
        delete_volume(context, entry["uuid"])
