# SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe>
# SPDX-License-Identifier: Apache-2.0

"""
Object store of ryokan: files and directories of a project, their public access without token, the
quota and the backup and restore with isekai. The suite works in an own project, so the changes of
its quota and its restore don't affect other tests. The project has no virtual machines, so its
restore is not only checked as dry-run like in the suite of the backups.
"""

import os
import tempfile

import time

import requests

from ainari_sdk import ainari_exceptions
from ainari_sdk import backup
from ainari_sdk import host
from ainari_sdk import login
from ainari_sdk import object as obj
from ainari_sdk import project
from ainari_sdk import quota

from ainari_test.checks import (SkipTest, check, check_equal, check_in, check_not_in, exists,
                                expect_error)
from ainari_test.framework import Suite

from .backups import register_backup, wait_for_job

suite = Suite("objects", "files and directories of the object store and their public access",
              depends=("auth",))

# files of the uploaded directory with their content, also with a name, which has to be encoded
DIRECTORY_FILES = {
    "a.txt": b"first file",
    "sub/b c+d.txt": b"second file",
    "sub/deeper/ümlaut.txt": b"third file",
}


def object_context(ctx, project_id: str):
    """
    Access-context of the admin for the project of the suite. It has its own session, so the
    session of the main context stays in its project.
    """
    context = login.request_context(ctx.config.miko_address, ctx.config.user_id,
                                    ctx.config.passphrase, verify_connection=False)
    login.switch_project(context, project_id)
    return context


def entry_names(context, path: str) -> list:
    return [entry["name"] for entry in obj.get_object(context, path)["entries"]]


def delete_all_objects(context):
    for entry in obj.get_object(context, "/")["entries"]:
        obj.delete_object(context, entry["path"], recursive=True)


def public_get(url: str, accept: str = "*/*") -> requests.Response:
    """
    Reads a public address without any token, like a user without account.
    """
    return requests.get(url, headers={"Accept": accept}, verify=False, timeout=30)


@suite.test("project of the object store", provides=("object_project",))
def object_project(ctx):
    project_id = ctx.name("objects")
    project.create_project(ctx.api, project_id, f"object store of {ctx.test_id}")
    ctx.cleanup.add("project", project_id, project_id,
                    lambda: project.delete_project(ctx.api, project_id),
                    lambda: exists(project.get_project, ctx.api, project_id))
    context = object_context(ctx, project_id)
    # the objects have to be deleted, before the project can be deleted
    ctx.cleanup.add("objects", f"objects-{project_id}", project_id,
                    lambda: delete_all_objects(context))
    ctx.state["object_project"] = project_id
    ctx.state["object_context"] = context
    check_equal(obj.get_object(context, "/")["entries"], [], "entries of a new project")


@suite.test("upload files and a directory", requires=("object_project",),
            provides=("object_files",))
def upload_files(ctx):
    context = ctx.state["object_context"]
    with tempfile.TemporaryDirectory() as local:
        for relative, content in DIRECTORY_FILES.items():
            path = os.path.join(local, relative)
            os.makedirs(os.path.dirname(path), exist_ok=True)
            with open(path, "wb") as f:
                f.write(content)
        os.makedirs(os.path.join(local, "empty"))
        uploaded = obj.upload_directory(context, "/docs", local)
        check_equal(uploaded, len(DIRECTORY_FILES), "number of uploaded files")

        single = obj.upload_file(context, "/readme.txt", os.path.join(local, "a.txt"))
        check_equal(single["path"], "/readme.txt", "path of the uploaded file")
        check_equal(single["file_size"], len(DIRECTORY_FILES["a.txt"]), "size of the file")

    # directories first, then sorted by name
    check_equal(entry_names(context, "/"), ["docs", "readme.txt"], "entries of the root")
    check_equal(entry_names(context, "/docs"), ["empty", "sub", "a.txt"], "entries of /docs")
    check_equal(entry_names(context, "/docs/sub"), ["deeper", "b c+d.txt"], "entries of /docs/sub")
    # 4 files and the directories docs, empty, sub and deeper
    check_equal(obj.get_usage(context)["number_of_objects"], 8, "number of objects")
    ctx.state["object_files"] = True


@suite.test("download returns the uploaded content", requires=("object_files",))
def download_files(ctx):
    context = ctx.state["object_context"]
    with tempfile.TemporaryDirectory() as local:
        for relative, content in DIRECTORY_FILES.items():
            target = os.path.join(local, "download")
            obj.download_file(context, f"/docs/{relative}", target)
            with open(target, "rb") as f:
                check_equal(f.read(), content, f"content of {relative}")
    expect_error(ainari_exceptions.NotFoundException, obj.get_object, context, "/missing")


@suite.test("existing files are only replaced with overwrite", requires=("object_files",))
def overwrite_files(ctx):
    context = ctx.state["object_context"]
    with tempfile.NamedTemporaryFile() as f:
        f.write(b"new content")
        f.flush()
        expect_error(ainari_exceptions.ConflictException, obj.upload_file, context,
                     "/readme.txt", f.name)
        replaced = obj.upload_file(context, "/readme.txt", f.name, overwrite=True)
        check_equal(replaced["file_size"], len(b"new content"), "size of the replaced file")
        # a directory is never replaced by a file
        expect_error(ainari_exceptions.ConflictException, obj.upload_file, context, "/docs",
                     f.name, overwrite=True)


@suite.test("invalid paths are rejected", requires=("object_project",))
def invalid_paths(ctx):
    context = ctx.state["object_context"]
    for path in ["docs", "/docs/", "/docs/../x", "/a//b"]:
        expect_error(ainari_exceptions.BadRequestException, obj.create_directory, context, path)


@suite.test("move and rename", requires=("object_files",))
def move_objects(ctx):
    context = ctx.state["object_context"]
    moved = obj.move_object(context, "/docs/sub", "/moved")
    check_equal(moved["path"], "/moved", "path of the moved directory")
    check_in("deeper", entry_names(context, "/moved"), "content of the moved directory")
    check_not_in("sub", entry_names(context, "/docs"), "old directory")

    obj.move_object(context, "/moved", "/docs/sub")
    expect_error(ainari_exceptions.ConflictException, obj.move_object, context, "/docs",
                 "/docs/sub/docs")
    expect_error(ainari_exceptions.ConflictException, obj.move_object, context, "/docs/a.txt",
                 "/readme.txt")
    expect_error(ainari_exceptions.NotFoundException, obj.move_object, context, "/missing", "/x")


@suite.test("public access without token", requires=("object_files",))
def public_access(ctx):
    context = ctx.state["object_context"]
    file_url = obj.get_object(context, "/docs/a.txt").get("public_url")
    check_equal(file_url, None, "public address of a private file")

    directory = obj.set_public(context, "/docs", True)
    check_equal(directory["is_public"], True, "public flag of the directory")
    nested = obj.get_object(context, "/docs/sub")["entries"]
    url = next(entry["public_url"] for entry in nested if entry["name"] == "b c+d.txt")
    check(url is not None, "no public address of a file in a public directory")
    ctx.log(f"public address {url}")

    response = public_get(url)
    check_equal(response.status_code, 200, "status of the public file")
    check_equal(response.content, DIRECTORY_FILES["sub/b c+d.txt"], "content of the public file")
    check_equal(response.headers.get("X-Content-Type-Options"), "nosniff", "nosniff-header")

    listing = public_get(directory["public_url"])
    check_equal(listing.status_code, 200, "status of the public directory")
    check_in("sub", [entry["name"] for entry in listing.json()["entries"]], "public listing")
    page = public_get(directory["public_url"], "text/html")
    check(page.headers.get("Content-Type", "").startswith("text/html"), "no html-listing")

    # a private file is not found, like a missing one
    private_url = directory["public_url"].replace("/docs", "/readme.txt")
    check_equal(public_get(private_url).status_code, 404, "status of a private file")
    check_equal(public_get(directory["public_url"] + "/missing").status_code, 404,
                "status of a missing file")

    obj.set_public(context, "/docs", False)
    check_equal(public_get(url).status_code, 404, "status after the revoke")
    expect_error(ainari_exceptions.BadRequestException, obj.set_public, context, "/", True)


@suite.test("quota of the object store", requires=("object_files",))
def object_quota(ctx):
    context = ctx.state["object_context"]
    project_id = ctx.state["object_project"]
    used = obj.get_usage(context)["number_of_objects"]
    quota.set_quota(ctx.api, project_id, 0, 0, 0, 0, 0, max_object=used + 1)
    try:
        obj.create_directory(context, "/fits")
        expect_error(ainari_exceptions.ConflictException, obj.create_directory, context,
                     "/too-many")
    finally:
        quota.set_quota(ctx.api, project_id, 0, 0, 0, 0, 0, max_object=10000)
    obj.delete_object(context, "/fits")


def download_content(context, path: str) -> bytes:
    with tempfile.TemporaryDirectory() as local:
        target = os.path.join(local, "download")
        obj.download_file(context, path, target)
        with open(target, "rb") as f:
            return f.read()


@suite.test("backup and restore of the object store", requires=("object_files",))
def backup_and_restore(ctx):
    if not ctx.api.isekai_address:
        raise SkipTest("isekai is not part of the endpoints of miko")
    if not any(entry["is_backup_target"] for entry in host.list_onsen_hosts(ctx.api)["hosts"]):
        raise SkipTest("no onsen-host is marked as backup-target")
    context = ctx.state["object_context"]
    project_id = ctx.state["object_project"]
    # a public directory is restored with its public access
    obj.set_public(context, "/docs/sub", True)
    readme = download_content(context, "/readme.txt")

    result = backup.create_project_backup(context, ctx.name("object-backup"),
                                          ctx.config.backup_passphrase, include_images=False)
    backup_uuid = register_backup(ctx, result)
    wait_for_job(ctx, result["job"]["uuid"])
    # the other components still reject writes, until they know the unlock
    time.sleep(ctx.config.propagation_time)

    # change the object store after the backup
    obj.delete_object(context, "/readme.txt")
    with tempfile.NamedTemporaryFile() as f:
        f.write(b"created after the backup")
        f.flush()
        obj.upload_file(context, "/new.txt", f.name)

    plan = backup.restore_backup(context, backup_uuid, ctx.config.backup_passphrase,
                                 force=True, prune=True, dry_run=True)["plan"]
    check(any("object store" in warning and "deleted" in warning for warning in plan["warnings"]),
          f"no warning about the pruned objects: {plan['warnings']}")
    check_in("object", [usage["resource_type"] for usage in plan["quota"]], "quota of the objects")

    result = backup.restore_backup(context, backup_uuid, ctx.config.backup_passphrase,
                                   force=True, prune=True)
    wait_for_job(ctx, result["job"]["uuid"])
    time.sleep(ctx.config.propagation_time)

    check_equal(entry_names(context, "/"), ["docs", "readme.txt"], "entries after the restore")
    check_equal(download_content(context, "/readme.txt"), readme, "content of the restored file")
    check_equal(obj.get_object(context, "/docs/sub")["is_public"], True,
                "public flag of the restored directory")
    public_url = obj.get_object(context, "/docs/sub")["public_url"]
    check_equal(public_get(public_url).status_code, 200, "public access after the restore")
    ctx.log(f"restored the object store of {project_id} from backup {backup_uuid}")


@suite.test("delete files and directories", requires=("object_files",))
def delete_objects(ctx):
    context = ctx.state["object_context"]
    expect_error(ainari_exceptions.ConflictException, obj.delete_object, context, "/docs")
    obj.delete_object(context, "/readme.txt")
    obj.delete_object(context, "/docs", recursive=True)
    check_equal(obj.get_object(context, "/")["entries"], [], "entries after the delete")
    check_equal(obj.get_usage(context)["number_of_objects"], 0, "number of objects")
