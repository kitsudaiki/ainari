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


def get_own_quota(context: AccessContext) -> dict:
    """
    Returns the quota of the project, for which the token of the access-context was created.
    """
    path = "/v1alpha/quota"
    return ainari_request.send_get_request(context,
                                           context.miko_address,
                                           path,
                                           "")


def get_quota(context: AccessContext,
              project_id: str) -> dict:
    """
    Returns the quota of the given project. Only admins are allowed to do this.
    """
    path = f'/v1alpha/quota/{project_id}/admin'
    return ainari_request.send_get_request(context,
                                           context.miko_address,
                                           path,
                                           "")


def list_quotas(context: AccessContext) -> dict:
    path = "/v1alpha/quota/admin"
    return ainari_request.send_get_request(context,
                                           context.miko_address,
                                           path,
                                           "")


def set_quota(context: AccessContext,
              project_id: str,
              max_virtual_machine: int,
              max_image: int,
              max_secret: int,
              max_network: int,
              max_floating_ip: int,
              max_volume: int = 0,
              max_volume_size: int = 0) -> dict:
    """
    Sets new limits for the given project. Only admins are allowed to do this. A limit of 0 is not
    changed. max_volume_size is the size of all volumes of the project together in GiB.
    """
    path = f"/v1alpha/quota/{project_id}/admin"
    json_body = {
        "max_virtual_machine": max_virtual_machine,
        "max_image": max_image,
        "max_secret": max_secret,
        "max_network": max_network,
        "max_floating_ip": max_floating_ip,
        "max_volume": max_volume,
        "max_volume_size": max_volume_size,
    }
    return ainari_request.send_put_request(context,
                                           context.miko_address,
                                           path,
                                           json_body)
