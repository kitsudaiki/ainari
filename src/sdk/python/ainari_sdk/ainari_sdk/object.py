# SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe>
# SPDX-License-Identifier: Apache-2.0

import os
from typing import Callable, Optional
from urllib.parse import urlencode

from . import ainari_request
from .access_context import AccessContext


def _child_path(directory: str, name: str) -> str:
    """
    Returns the path of an entry within a directory of the object store.
    """
    return f"/{name}" if directory == "/" else f"{directory.rstrip('/')}/{name}"


def get_object(context: AccessContext, path: str = "/") -> dict:
    """
    Returns a file or directory of the object store of the project, a directory together with its
    direct entries. The root is `/`.
    """
    return ainari_request.send_get_request(context,
                                           context.ryokan_adress,
                                           "/v1alpha/object",
                                           urlencode({"path": path}))


def create_directory(context: AccessContext, path: str) -> dict:
    """
    Creates a directory in the object store together with its missing parent-directories. An
    existing directory is no error.
    """
    return ainari_request.send_post_request(context,
                                            context.ryokan_adress,
                                            "/v1alpha/object/directory",
                                            {"path": path})


def upload_file(context: AccessContext,
                remote_path: str,
                local_path: str,
                overwrite: bool = False) -> dict:
    """
    Uploads a local file into the object store under `remote_path`. Missing parent-directories are
    created. An existing file is only replaced with `overwrite`.
    """
    form_fields = {
        "path": remote_path,
        "overwrite": "true" if overwrite else "false",
    }
    return ainari_request.upload_file(context,
                                      context.ryokan_adress,
                                      "/v1alpha/object/file",
                                      form_fields,
                                      local_path)


def upload_directory(context: AccessContext,
                     remote_path: str,
                     local_path: str,
                     overwrite: bool = False,
                     progress: Optional[Callable[[str], None]] = None) -> int:
    """
    Uploads a local directory recursively into the directory `remote_path` of the object store.
    Every file keeps its path relative to `local_path`, empty directories are created as well.
    `progress` is called with the remote path of every file, before it is uploaded. Returns the
    number of uploaded files.
    """
    uploaded = 0
    for root, directories, files in os.walk(local_path):
        relative = os.path.relpath(root, local_path)
        target_dir = remote_path if relative == "." else _child_path(
            remote_path, relative.replace(os.sep, "/"))
        for directory in sorted(directories):
            create_directory(context, _child_path(target_dir, directory))
        for name in sorted(files):
            source = os.path.join(root, name)
            if not os.path.isfile(source) or os.path.islink(source):
                continue
            target = _child_path(target_dir, name)
            if progress is not None:
                progress(target)
            upload_file(context, target, source, overwrite)
            uploaded += 1
    return uploaded


def download_file(context: AccessContext, remote_path: str, local_path: str):
    """
    Downloads a file of the object store into a local file, which is overwritten, if it exists.
    """
    ainari_request.download_file(context,
                                 context.ryokan_adress,
                                 "/v1alpha/object/file",
                                 urlencode({"path": remote_path}),
                                 local_path)


def move_object(context: AccessContext, source_path: str, target_path: str) -> dict:
    """
    Moves and/or renames a file or directory of the object store. The parent-directory of the
    target must exist and the target itself must not exist.
    """
    json_body = {
        "source_path": source_path,
        "target_path": target_path,
    }
    return ainari_request.send_post_request(context,
                                            context.ryokan_adress,
                                            "/v1alpha/object/move",
                                            json_body)


def delete_object(context: AccessContext, path: str, recursive: bool = False):
    """
    Deletes a file or directory of the object store. A directory, which is not empty, is only
    deleted with `recursive`.
    """
    values = urlencode({"path": path, "recursive": "true" if recursive else "false"})
    ainari_request.send_delete_request(context,
                                       context.ryokan_adress,
                                       "/v1alpha/object",
                                       values)


def set_public(context: AccessContext, path: str, is_public: bool) -> dict:
    """
    Enables or disables the public access of a file or directory. A public entry can be read by
    everyone without account over its `public_url`. A public directory makes its whole content
    public.
    """
    json_body = {
        "path": path,
        "is_public": is_public,
    }
    return ainari_request.send_put_request(context,
                                           context.ryokan_adress,
                                           "/v1alpha/object/public",
                                           json_body)


def get_usage(context: AccessContext) -> dict:
    """
    Returns the number of files and directories and the size of all files of the object store of
    the project, which count to its quota.
    """
    return ainari_request.send_get_request(context,
                                           context.ryokan_adress,
                                           "/v1alpha/object/usage",
                                           "")
