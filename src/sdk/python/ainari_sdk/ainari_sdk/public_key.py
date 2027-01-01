# SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
# SPDX-License-Identifier: Apache-2.0

from . import ainari_request
from .access_context import AccessContext


def upload_public_key(context: AccessContext,
                      name: str,
                      public_key: str) -> dict:
    """
    Uploads a ssh-public-key in its one-line openssh-representation. The fingerprint is calculated
    by the server.
    """
    path = "/v1alpha/public_key"
    json_body = {
        "name": name,
        "public_key": public_key,
    }
    return ainari_request.send_post_request(context,
                                            context.omamori_address,
                                            path,
                                            json_body)


def get_public_key(context: AccessContext,
                   public_key_uuid: str) -> dict:
    path = f"/v1alpha/public_key/{public_key_uuid}"
    return ainari_request.send_get_request(context,
                                           context.omamori_address,
                                           path,
                                           "")


def list_public_keys(context: AccessContext) -> dict:
    path = "/v1alpha/public_key"
    return ainari_request.send_get_request(context,
                                           context.omamori_address,
                                           path,
                                           "")


def delete_public_key(context: AccessContext,
                      public_key_uuid: str):
    path = f"/v1alpha/public_key/{public_key_uuid}"
    ainari_request.send_delete_request(context,
                                       context.omamori_address,
                                       path,
                                       "")


def delete_all_public_keys(context: AccessContext):
    body = list_public_keys(context)["public_keys"]
    for entry in body:
        delete_public_key(context, entry["uuid"])
