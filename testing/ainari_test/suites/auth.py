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
Login, tokens, endpoints and the versions of the components of the control-plane.
"""

import dataclasses
import time
import uuid

from ainari_sdk import ainari_exceptions
from ainari_sdk import common
from ainari_sdk import login
from ainari_sdk import network
from ainari_sdk import project
from ainari_sdk import quota
from ainari_sdk import user
from ainari_sdk.access_context import TokenSession

from ainari_test.checks import check, check_equal, check_keys, exists, expect_error
from ainari_test.framework import Suite
from ainari_test.waiting import wait_for_rejection

suite = Suite("auth", "login, tokens, endpoints and versions")


@suite.test("validate token")
def validate_token(ctx):
    result = login.validate_token(ctx.api)
    check_keys(result, ["context"], "validate-response")
    check_equal(result["context"]["user_id"], ctx.config.user_id, "user of the token")


@suite.test("renew token")
def renew_token(ctx):
    result = login.renew_token(ctx.api)
    check_keys(result, ["access_token"], "renew-response")
    check(len(result["access_token"]) > 0, "renewed token is empty")

    # the renewed token has to be accepted as well
    renewed = dataclasses.replace(ctx.api, token=result["access_token"])
    check_equal(login.validate_token(renewed)["context"]["user_id"], ctx.config.user_id,
                "user of the renewed token")


def new_login(ctx, user_id: str = None, passphrase: str = None):
    """
    Logs in with a new session, so the session of the main context is not changed by the test.
    """
    return login.request_context(ctx.config.miko_address, user_id or ctx.config.user_id,
                                 passphrase or ctx.config.passphrase, verify_connection=False)


@suite.test("refresh of the session")
def refresh_session(ctx):
    context = new_login(ctx)
    old_token = context.token
    old_refresh_token = context.session.refresh_token

    result = login.renew_token(context)
    check_keys(result, ["access_token", "refresh_token", "session_expires"], "refresh-response")
    check(context.token != old_token, "access-token was not replaced")
    check(context.session.refresh_token != old_refresh_token, "refresh-token was not replaced")
    check_equal(login.validate_token(context)["context"]["user_id"], ctx.config.user_id,
                "user of the refreshed token")

    # the refresh-token, which was replaced, is rejected again and ends the whole session,
    # because someone else could have a copy of it
    reused = dataclasses.replace(context, session=TokenSession(refresh_token=old_refresh_token))
    expect_error(ainari_exceptions.UnauthorizedException, login.renew_token, reused)
    expect_error(ainari_exceptions.UnauthorizedException, login.validate_token, context)


@suite.test("project switch of the session")
def switch_project(ctx):
    context = new_login(ctx)
    own_project_id = login.validate_token(context)["context"]["project_id"]
    project_id = f"lst-auth-{ctx.test_id}"
    project.create_project(ctx.api, project_id, f"local-stack-test {ctx.test_id}")
    ctx.cleanup.add("project", project_id, project_id,
                    lambda: project.delete_project(ctx.api, project_id),
                    lambda: exists(project.get_project, ctx.api, project_id))

    # an admin can switch into a project, to which the admin is not assigned
    login.switch_project(context, project_id)
    token_context = login.validate_token(context)["context"]
    check_equal(token_context["project_id"], project_id, "project after the switch")
    check_equal(token_context["project_role"], "admin", "role in the other project")

    # the session stays in the project with every refresh, until it is switched back
    login.renew_token(context)
    check_equal(login.validate_token(context)["context"]["project_id"], project_id,
                "project after a refresh")
    login.switch_project(context, own_project_id)
    check_equal(login.validate_token(context)["context"]["project_id"], own_project_id,
                "project after the switch back")
    login.logout(context)


@suite.test("logout ends the session")
def logout(ctx):
    context = new_login(ctx)
    login.validate_token(context)
    login.logout(context)
    expect_error(ainari_exceptions.UnauthorizedException, login.validate_token, context)
    expect_error(ainari_exceptions.UnauthorizedException, login.renew_token, context)


@suite.test("logout everywhere is applied by all components in time")
def logout_everywhere(ctx):
    # with an own user, because the logout everywhere ends all sessions of the user, also the
    # one of the main context
    user_id = f"lst-auth-{ctx.test_id}"
    passphrase = str(uuid.uuid4())
    user.create_user(ctx.api, user_id, f"local-stack-test {ctx.test_id}", passphrase, False)
    ctx.cleanup.add("user", user_id, user_id,
                    lambda: user.delete_user(ctx.api, user_id),
                    lambda: exists(user.get_user, ctx.api, user_id))
    first = new_login(ctx, user_id, passphrase)
    second = new_login(ctx, user_id, passphrase)
    network.list_networks(second)

    login.logout_everywhere(first)
    start = time.time()
    # miko rejects the tokens immediately, the other components with their next sync
    expect_error(ainari_exceptions.UnauthorizedException, login.validate_token, second)
    limit = ctx.config.sync_interval + 2
    wait_for_rejection(ainari_exceptions.UnauthorizedException, limit,
                       "token of the ended session at hanami", network.list_networks, second)
    ctx.log(f"rejected by hanami after {time.time() - start:.1f}s (limit {limit}s)")


@suite.test("login with wrong passphrase is rejected")
def wrong_passphrase(ctx):
    expect_error(ainari_exceptions.UnauthorizedException,
                 login.request_context,
                 ctx.config.miko_address,
                 ctx.config.user_id,
                 ctx.config.passphrase + "-wrong",
                 verify_connection=False)


@suite.test("invalid token is rejected")
def invalid_token(ctx):
    # without its session, the SDK can't refresh the token after the rejection
    broken = dataclasses.replace(ctx.api, token="invalid-token", session=None)
    expect_error(ainari_exceptions.UnauthorizedException, login.validate_token, broken)


@suite.test("list endpoints")
def endpoints(ctx):
    result = login.get_endpoints(ctx.api)
    for component in ("hanami", "ryokan", "torii", "omamori"):
        check_keys(result, [component], "endpoints")
        check_keys(result[component], ["public_address", "internal_address"],
                   f"endpoint of {component}")
        ctx.log(f"{component}: {result[component]['public_address']}")


@suite.test("versions of the components")
def versions(ctx):
    addresses = {
        "miko": ctx.api.miko_address,
        "hanami": ctx.api.hanami_address,
        "ryokan": ctx.api.ryokan_adress,
        "omamori": ctx.api.omamori_address,
    }
    for component, address in addresses.items():
        result = common.get_version(ctx.api, address)
        check_keys(result, ["version", "commit_hash"], f"version of {component}")
        ctx.log(f"{component}: {result['version']} ({result['commit_hash']})")


@suite.test("own quota")
def own_quota(ctx):
    result = quota.get_own_quota(ctx.api)
    check_keys(result, ["max_virtual_machine", "max_image", "max_network", "max_floating_ip"],
               "quota")
    check(result["max_virtual_machine"] >= ctx.config.number_of_virtual_machines,
          f"quota allows only {result['max_virtual_machine']} virtual machines, but the test "
          f"creates {ctx.config.number_of_virtual_machines}")
    check(result["max_floating_ip"] >= ctx.config.number_of_virtual_machines,
          f"quota allows only {result['max_floating_ip']} floating ip-addresses")
    ctx.log(f"quota: {result}")
