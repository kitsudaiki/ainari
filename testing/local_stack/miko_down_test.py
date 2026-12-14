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
Test of the components of the local docker-compose setup without a running miko.

The components verify the tokens themselves with the keys and the revocation-state of miko, so
miko is no single point of failure anymore. This test stops miko and checks with hanami, that

    1. a request with an existing token is still accepted,
    2. writes are rejected with 503, as soon as the revocation-state is older than 3 times its
       sync-interval, because new locks and revocations could be missed, while reads still work,
    3. everything works again, after miko was started again.

The write is an invalid request, which hanami rejects with 400, while its state is current, so the
test never creates anything. The stack has to run before this script is started:

    sudo ./testing/local_stack/setup_local_stack.sh
    python3 testing/local_stack/miko_down_test.py
"""

import os
import subprocess
import sys
import time

import requests

# the addresses and credentials of the local docker-compose setup
MIKO_ADDRESS = os.getenv("AINARI_MIKO_ADDRESS", "http://127.0.0.1:11417")
USER_ID = os.getenv("AINARI_USER", "asdf")
PASSPHRASE = os.getenv("AINARI_PASSPHRASE", "asdfasdf")
MIKO_CONTAINER = "miko"
# `revocation_sync_interval` of miko
SYNC_INTERVAL = int(os.getenv("AINARI_SYNC_INTERVAL", "5"))
# the state is outdated after 3 sync-intervals, a few seconds more for the last sync-request
OUTDATED_AFTER = 3 * SYNC_INTERVAL + 5
START_TIMEOUT = 60


def log(message: str):
    print(f"[miko-down-test] {message}", flush=True)


def login() -> str:
    """
    Logs in at miko and returns the access-token.
    """
    body = (f"token_format=jwt&grant_type=client_credentials"
            f"&client_id={USER_ID}&client_secret={PASSPHRASE}")
    resp = requests.post(f"{MIKO_ADDRESS}/v1alpha/token", data=body, timeout=10,
                         headers={"Content-Type": "application/x-www-form-urlencoded"})
    resp.raise_for_status()
    return resp.json()["access_token"]


def hanami_address(token: str) -> str:
    resp = requests.get(f"{MIKO_ADDRESS}/v1alpha/endpoints", timeout=10,
                        headers={"Authorization": f"Bearer {token}"})
    resp.raise_for_status()
    return resp.json()["hanami"]["public_address"]


def read_status(hanami: str, token: str) -> int:
    resp = requests.get(f"{hanami}/v1alpha/network", timeout=10,
                        headers={"Authorization": f"Bearer {token}"})
    return resp.status_code


def write_status(hanami: str, token: str) -> int:
    """
    Sends an invalid write, which is rejected with 400 by hanami, as long as it accepts writes.
    """
    resp = requests.post(f"{hanami}/v1alpha/network", json={}, timeout=10,
                         headers={"Authorization": f"Bearer {token}"})
    return resp.status_code


def expect(what: str, actual: int, expected: int) -> bool:
    if actual == expected:
        log(f"    ok: {what}: {actual}")
        return True
    log(f"    FAILED: {what}: expected {expected}, got {actual}")
    return False


def wait_for_miko():
    end_time = time.time() + START_TIMEOUT
    while time.time() < end_time:
        try:
            if requests.get(f"{MIKO_ADDRESS}/v1alpha/is_ready", timeout=5).ok:
                return
        except requests.RequestException:
            pass
        time.sleep(1)
    raise TimeoutError(f"miko is not ready after {START_TIMEOUT}s")


def main() -> int:
    token = login()
    hanami = hanami_address(token)
    results = [
        expect("read before the stop", read_status(hanami, token), 200),
        expect("write before the stop", write_status(hanami, token), 400),
    ]

    log(f"stop {MIKO_CONTAINER}")
    subprocess.run(["docker", "stop", MIKO_CONTAINER], capture_output=True, check=True)
    try:
        results.append(expect("read without miko", read_status(hanami, token), 200))
        log(f"wait {OUTDATED_AFTER}s, until the revocation-state of hanami is outdated")
        time.sleep(OUTDATED_AFTER)
        results.append(expect("read with outdated state", read_status(hanami, token), 200))
        results.append(expect("write with outdated state", write_status(hanami, token), 503))
    finally:
        log(f"start {MIKO_CONTAINER}")
        subprocess.run(["docker", "start", MIKO_CONTAINER], capture_output=True, check=True)
        wait_for_miko()

    # hanami syncs again within one sync-interval
    time.sleep(SYNC_INTERVAL + 2)
    token = login()
    results.append(expect("read after the start", read_status(hanami, token), 200))
    results.append(expect("write after the start", write_status(hanami, token), 400))

    if all(results):
        log("all checks passed")
        return 0
    log("some checks failed")
    return 1


if __name__ == "__main__":
    sys.exit(main())
