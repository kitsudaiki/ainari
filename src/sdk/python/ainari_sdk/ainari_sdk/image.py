# SPDX-FileCopyrightText: 2023 Tobias Anker <tobias.anker@kitsunemimi.moe>
# SPDX-License-Identifier: Apache-2.0

from . import ainari_request
# from .ainari_messages import proto3_pb2
from .access_context import AccessContext


def list_images(context: AccessContext) -> dict:
    path = "/v1alpha/image"
    return ainari_request.send_get_request(context,
                                           context.ryokan_adress,
                                           path,
                                           "")


def get_image_count(context: AccessContext) -> dict:
    path = "/v1alpha/image/count"
    return ainari_request.send_get_request(context,
                                           context.ryokan_adress,
                                           path,
                                           "")


def get_image(context: AccessContext,
              image_uuid: str) -> dict:
    path = f"/v1alpha/image/{image_uuid}"
    return ainari_request.send_get_request(context,
                                           context.ryokan_adress,
                                           path,
                                           "")


def delete_image(context: AccessContext,
                 image_uuid: str):
    path = f"/v1alpha/image/{image_uuid}"
    ainari_request.send_delete_request(context,
                                       context.ryokan_adress,
                                       path,
                                       "")


def delete_all_images(context: AccessContext):
    body = list_images(context)["images"]
    for entry in body:
        delete_image(context, entry["uuid"])


def upload_disk_file(context: AccessContext,
                     name: str,
                     input_file_path: str,
                     secret_uuid: str = None) -> dict:
    """
    Uploads a disk-image, which is used as boot-disk of a virtual machine. The file is stored as
    it is, so it has to be an image, which cloud-hypervisor can boot, like a qcow2-cloud-image.

    With `secret_uuid`, the image is encrypted with this already existing secret, instead of a new
    generated secret. Type and size of the file are identified by ryokan and returned as
    `file_type` and `file_size`.
    """
    path = "/v1alpha/image"
    form_fields = {
        "name": name,
        "image_type": "disk",
        "secret_uuid": secret_uuid,
    }

    return ainari_request.upload_file(context,
                                      context.ryokan_adress,
                                      path,
                                      form_fields,
                                      input_file_path)
