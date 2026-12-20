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
End-to-end test of the local docker-compose setup.

It walks through the whole life-cycle of two virtual machines with the python-sdk:

    0. wait until all sakura-hosts of the setup are registered in hanami and mark one of the
       onsen-hosts as backup-target, which is used by isekai and never stores normal images
    1. generate a ssh-key-pair and upload the public key to omamori
    2. download an ubuntu-cloud-image and upload it to ryokan
    3. create a network and a vm-type with the cores and the memory of the virtual machines
    4. reserve the virtual machines in hanami. The second one gets a new volume in ryokan as
       root-disk instead of a local disk, if an onsen-host supports volumes
    5. create the reserved virtual machines on their sakura-hosts
    6. give every virtual machine its own floating ip-address. The first one gets it attached
       directly by the create-call, the others by a separate attach-call after the create
    7. log into every virtual machine over ssh with the generated key. If the floating
       ip-addresses are only reachable within a network-namespace, like in the single-node setup
       of VSCode, this is set with AINARI_SSH_NETNS
    8. create a backup of the whole project with isekai and wait until it is finished

Both virtual machines use the same image, the same public key and the same network and differ
only in their addresses and their root-disk. Hanami picks a sakura-host for every one of them, so
they can land on the same host or on different ones, which differs from run to run.

The stack has to run before this script is started:

    sudo ./testing/local_stack/setup_local_stack.sh
"""

import os
import subprocess
import sys
import time
import urllib.request
import uuid
from typing import Optional

# the sdk is used from the source-tree, so the test always runs against the current version
REPO_DIR = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(REPO_DIR, "src", "sdk", "python", "ainari_sdk"))

from ainari_sdk import ainari_exceptions  # noqa: E402
from ainari_sdk import backup        # noqa: E402
from ainari_sdk import floating_ip   # noqa: E402
from ainari_sdk import host          # noqa: E402
from ainari_sdk import image         # noqa: E402
from ainari_sdk import login         # noqa: E402
from ainari_sdk import network       # noqa: E402
from ainari_sdk import public_key    # noqa: E402
from ainari_sdk import virtual_machine  # noqa: E402
from ainari_sdk import vm_type       # noqa: E402
from ainari_sdk import volume        # noqa: E402

import urllib3  # noqa: E402

# The kind-setup serves the api over https with self-signed certificates, which the test doesn't
# verify on purpose, so urllib3 would warn about every single request.
urllib3.disable_warnings(urllib3.exceptions.InsecureRequestWarning)

# the addresses and credentials of the local docker-compose setup
MIKO_ADDRESS = os.getenv("AINARI_MIKO_ADDRESS", "http://127.0.0.1:11417")
USER_ID = os.getenv("AINARI_USER", "asdf")
PASSPHRASE = os.getenv("AINARI_PASSPHRASE", "asdfasdf")

# the network of the virtual machine. The gateway of the virtual machines is the first address of
# this subnet and is served by the torii, not by a real interface.
NETWORK_SUBNET = "192.168.100.1/24"

# the virtual machines, which are created by the test. They share their image, their public key
# and their network, so they only differ in the addresses, which hanami assigns to them.
NUMBER_OF_VIRTUAL_MACHINES = int(os.getenv("AINARI_VIRTUAL_MACHINES", "2"))

NUMBER_OF_CORES = 2
MEMORY_SIZE = 2 * 1024  # MiB
DISK_SIZE = 10  # GiB, of the local disks and of the volume

# number of the virtual machine, which gets a volume as root-disk instead of a local disk
VOLUME_VM_NUMBER = 2

# ubuntu-cloud-image, which becomes the boot-disk of the virtual machine
IMAGE_URL = "https://cloud-images.ubuntu.com/noble/current/noble-server-cloudimg-amd64.img"
# the cloud-image brings this user, the generated ssh-key is deployed for it
VM_USER = "ubuntu"

WORK_DIR = os.path.join(REPO_DIR, "temporary_files", "local_stack_test")
IMAGE_PATH = os.path.join(WORK_DIR, "noble-server-cloudimg-amd64.img")
SSH_KEY_PATH = os.path.join(WORK_DIR, "id_ed25519")

# number of sakura-hosts of the docker-compose setup. Every one of them registers itself in
# hanami, when it starts, and a host, which is not registered yet, can not get a virtual machine.
NUMBER_OF_SAKURA_HOSTS = int(os.getenv("AINARI_SAKURA_HOSTS", "2"))
HOST_REGISTRATION_TIMEOUT = 300

# number of onsen-hosts of the docker-compose setup. One of them becomes the backup-target, the
# others store the images.
NUMBER_OF_ONSEN_HOSTS = int(os.getenv("AINARI_ONSEN_HOSTS", "2"))
# address of the onsen, which is preferred as backup-target
BACKUP_ONSEN_ADDRESS = os.getenv("AINARI_BACKUP_ONSEN_ADDRESS", "http://onsen-backup:10426")

# passphrase of the backup of the project, which is required again for its restore
BACKUP_PASSPHRASE = os.getenv("AINARI_BACKUP_PASSPHRASE", "local-stack-backup-passphrase")
# the backup copies the root-disks of all virtual machines and the image into the backup-target
BACKUP_TIMEOUT = 1200

# a virtual machine needs a while to boot, before it answers on ssh
VM_CREATE_TIMEOUT = 600
SSH_TIMEOUT = 300

# Network-namespace, out of which the floating ip-addresses are reachable, if they are not reachable
# from the host itself. This is the case for the single-node setup of VSCode, which serves them
# only towards the namespace 'torii-outside'. The ssh-commands are then executed with sudo within
# this namespace. Empty, if the host reaches the floating ip-addresses directly.
SSH_NETNS = os.getenv("AINARI_SSH_NETNS", "")


def log(message: str):
    print(f"[test] {message}", flush=True)


def generate_ssh_key() -> str:
    """
    Generates a fresh ssh-key-pair and returns the public key in its one-line representation.
    """
    if os.path.exists(SSH_KEY_PATH):
        os.remove(SSH_KEY_PATH)
    if os.path.exists(f"{SSH_KEY_PATH}.pub"):
        os.remove(f"{SSH_KEY_PATH}.pub")

    subprocess.run(["ssh-keygen", "-t", "ed25519", "-N", "", "-C", "ainari-local-stack-test",
                    "-f", SSH_KEY_PATH],
                   check=True,
                   stdout=subprocess.DEVNULL)

    with open(f"{SSH_KEY_PATH}.pub", "r", encoding="utf-8") as file_handle:
        return file_handle.read().strip()


def download_cloud_image():
    """
    Downloads the ubuntu-cloud-image, if it is not already in the working-directory.
    """
    if os.path.exists(IMAGE_PATH) and os.path.getsize(IMAGE_PATH) > 0:
        log(f"cloud-image already downloaded: {IMAGE_PATH}")
        return

    log(f"downloading {IMAGE_URL} ...")
    urllib.request.urlretrieve(IMAGE_URL, IMAGE_PATH)
    log(f"downloaded {os.path.getsize(IMAGE_PATH)} bytes")


def wait_for_sakura_hosts(context) -> list:
    """
    Waits until all sakura-hosts of the setup are registered in hanami and returns them.

    A sakura, which is started before hanami, fails its registration and is restarted by docker,
    so the hosts are not there immediately after the stack is up.
    """
    end_time = time.time() + HOST_REGISTRATION_TIMEOUT
    hosts = []
    while time.time() < end_time:
        hosts = host.list_hosts(context)["hosts"]
        if len(hosts) >= NUMBER_OF_SAKURA_HOSTS:
            return hosts
        time.sleep(2.0)

    raise TimeoutError(f"only {len(hosts)} of {NUMBER_OF_SAKURA_HOSTS} sakura-hosts registered "
                       f"themselves within {HOST_REGISTRATION_TIMEOUT}s")


def mark_backup_target(context) -> dict:
    """
    Waits until all onsen-hosts of the setup are registered in ryokan and marks one of them as
    backup-target, which is returned. A host, which is already marked, is kept, so the script can
    run multiple times. The onsen-host for the backups is preferred, but a host can only be marked,
    while it stores no images, so the other ones are tried as well.
    """
    end_time = time.time() + HOST_REGISTRATION_TIMEOUT
    hosts = []
    while time.time() < end_time:
        hosts = host.list_onsen_hosts(context)["hosts"]
        if len(hosts) >= NUMBER_OF_ONSEN_HOSTS:
            break
        time.sleep(2.0)
    else:
        raise TimeoutError(f"only {len(hosts)} of {NUMBER_OF_ONSEN_HOSTS} onsen-hosts registered "
                           f"themselves within {HOST_REGISTRATION_TIMEOUT}s")

    marked = [host_data for host_data in hosts if host_data["is_backup_target"]]
    if marked:
        return marked[0]
    if len(hosts) < 2:
        raise RuntimeError("at least 2 onsen-hosts are required, one for the images and one as "
                           "backup-target")

    # The onsen of the backups first, the others as fallback. In kubernetes it is named after its
    # pod, like onsen-backup-0.
    hosts.sort(key=lambda host_data: host_data["host_address"] != BACKUP_ONSEN_ADDRESS
               and not host_data["name"].startswith("onsen-backup-"))
    for host_data in hosts:
        try:
            return host.set_onsen_host_backup_target(context, host_data["uuid"], True)
        except ainari_exceptions.ConflictException:
            log(f"    onsen-host '{host_data['name']}' stores images, so it can't be marked")

    raise RuntimeError("no onsen-host could be marked as backup-target, because all of them "
                       "store images")


def create_project_backup(context, name: str) -> dict:
    """
    Creates a backup of the whole project of the user and waits until its job is finished. The
    project is locked by isekai for the duration of the backup.
    """
    result = backup.create_project_backup(context, name, BACKUP_PASSPHRASE)
    backup_uuid = result["backup"]["uuid"]
    job_uuid = result["job"]["uuid"]
    log(f"    backup {backup_uuid}, job {job_uuid}")

    end_time = time.time() + BACKUP_TIMEOUT
    while time.time() < end_time:
        job = backup.get_job(context, job_uuid)
        if job["state"] == "FINISHED":
            return backup.get_backup(context, backup_uuid)
        if job["state"] == "ERROR":
            raise RuntimeError(f"backup '{backup_uuid}' failed at step '{job['step']}': "
                               f"{job['messages']}")
        time.sleep(5.0)

    raise TimeoutError(f"backup '{backup_uuid}' was not finished within {BACKUP_TIMEOUT}s")


def supports_volumes(context) -> bool:
    """
    Checks, if an onsen-host, which is no backup-target, can store volumes.
    """
    return any(host_data["supports_volumes"] and not host_data["is_backup_target"]
               for host_data in host.list_onsen_hosts(context)["hosts"])


def reserve_and_create_virtual_machine(context,
                                       name: str,
                                       network_uuid: str,
                                       vm_type_uuid: str,
                                       image_uuid: str,
                                       public_key_uuid: str,
                                       volume_uuid: Optional[str] = None) -> dict:
    """
    Reserves a virtual machine in hanami and starts its creation on the sakura-host, which hanami
    selected for it. The virtual machine is not booted yet, when this returns. With a volume, the
    image is written into the volume, which becomes the root-disk, instead of a local disk.
    """
    disk_type = "LOCAL" if volume_uuid is None else "VOLUME"
    reserved = virtual_machine.reserve_virtual_machine(context,
                                                       name,
                                                       vm_type_uuid,
                                                       network_uuid,
                                                       disk_type=disk_type)
    virtual_machine_data = {
        "name": name,
        "uuid": reserved["uuid"],
        "internal_ip": reserved["internal_ip"],
        "torii_address": reserved["torii_address"],
        "disk_type": disk_type,
    }
    log(f"    {name}: {virtual_machine_data['uuid']} "
        f"({virtual_machine_data['internal_ip']}, proxy {virtual_machine_data['torii_address']}, "
        f"root-disk {disk_type})")

    virtual_machine.create_virtual_machine(context,
                                           virtual_machine_data["torii_address"],
                                           virtual_machine_data["uuid"],
                                           image_uuid,
                                           public_key_uuid,
                                           volume_uuid=volume_uuid)

    return virtual_machine_data


def wait_for_created_virtual_machine(context, virtual_machine_uuid: str) -> dict:
    """
    Waits until the sakura-host reports the virtual machine as running and returns its data.
    """
    end_time = time.time() + VM_CREATE_TIMEOUT
    while time.time() < end_time:
        virtual_machine_data = virtual_machine.get_virtual_machine(context, virtual_machine_uuid)
        vm_state = virtual_machine_data.get("vm_state")
        if vm_state == "RUNNING":
            return virtual_machine_data
        if vm_state == "ERROR":
            raise RuntimeError(f"creation of virtual machine '{virtual_machine_uuid}' failed")
        time.sleep(2.0)

    raise TimeoutError(
        f"virtual machine '{virtual_machine_uuid}' was not created within {VM_CREATE_TIMEOUT}s")


def run_over_ssh(floating_ip_address: str, command: str) -> str:
    """
    Runs a command in the virtual machine over ssh and returns its output.
    """
    ssh_command = []
    if SSH_NETNS:
        # the credentials of sudo were already requested at the start of the test, because the
        # output is captured here, so a password-prompt would not be visible
        ssh_command += ["sudo", "-n", "ip", "netns", "exec", SSH_NETNS]
    ssh_command += [
        "ssh",
        "-i", SSH_KEY_PATH,
        "-o", "StrictHostKeyChecking=no",
        "-o", "UserKnownHostsFile=/dev/null",
        "-o", "ConnectTimeout=5",
        "-o", "LogLevel=ERROR",
        f"{VM_USER}@{floating_ip_address}",
        command,
    ]
    result = subprocess.run(ssh_command, capture_output=True, text=True, check=True)

    return result.stdout.strip()


def wait_for_ssh(floating_ip_address: str) -> str:
    """
    Waits until the virtual machine answers on ssh and returns the output of the first command.
    """
    end_time = time.time() + SSH_TIMEOUT
    last_error = ""
    while time.time() < end_time:
        try:
            return run_over_ssh(floating_ip_address, "hostname && uptime")
        except subprocess.CalledProcessError as error:
            last_error = error.stderr.strip()
        time.sleep(5.0)

    raise TimeoutError(f"no ssh-access to '{floating_ip_address}' "
                       f"within {SSH_TIMEOUT}s: {last_error}")


def main() -> int:
    os.makedirs(WORK_DIR, exist_ok=True)
    test_id = str(uuid.uuid4())[:8]

    if SSH_NETNS:
        log(f"ssh runs within the network-namespace '{SSH_NETNS}', which requires sudo")
        subprocess.run(["sudo", "-v"], check=True)

    log(f"login as '{USER_ID}' at {MIKO_ADDRESS}")
    context = login.request_context(MIKO_ADDRESS,
                                    USER_ID,
                                    PASSPHRASE,
                                    verify_connection=False)

    # 0. sakura-hosts
    log(f"waiting for the {NUMBER_OF_SAKURA_HOSTS} sakura-host(s) of the setup")
    for host_data in wait_for_sakura_hosts(context):
        log(f"    sakura-host '{host_data['name']}' at {host_data['host_address']}")

    # before the upload of the image, so the image is stored on another onsen-host
    log("marking an onsen-host as backup-target")
    backup_target = mark_backup_target(context)
    log(f"    backup-target '{backup_target['name']}' at {backup_target['host_address']}")

    # 1. ssh-key-pair
    log("generating ssh-key-pair and uploading the public key to omamori")
    public_key_content = generate_ssh_key()
    public_key_data = public_key.upload_public_key(context,
                                                   f"local-stack-test-{test_id}",
                                                   public_key_content)
    public_key_uuid = public_key_data["uuid"]
    log(f"public-key: {public_key_uuid}")

    # 2. cloud-image
    download_cloud_image()
    log("uploading the cloud-image to ryokan (this takes a while) ...")
    image_data = image.upload_disk_file(context, f"ubuntu-noble-{test_id}", IMAGE_PATH)
    image_uuid = image_data["uuid"]
    log(f"image: {image_uuid}")

    # 3. network
    log(f"creating network {NETWORK_SUBNET}")
    network_data = network.create_network(context, f"local-stack-test-{test_id}", NETWORK_SUBNET)
    network_uuid = network_data["uuid"]
    log(f"network: {network_uuid}")

    log(f"creating vm-type with {NUMBER_OF_CORES} cores and {MEMORY_SIZE} MiB memory")
    vm_type_data = vm_type.create_vm_type(context,
                                          f"local-stack-test-{test_id}",
                                          NUMBER_OF_CORES,
                                          MEMORY_SIZE,
                                          DISK_SIZE)
    vm_type_uuid = vm_type_data["uuid"]
    log(f"vm-type: {vm_type_uuid}")

    # 4. + 5. reserve the virtual machines and create them on their sakura-hosts
    with_volume = supports_volumes(context)
    if not with_volume:
        log("no onsen-host supports volumes, so all virtual machines get a local disk")
    log(f"reserving {NUMBER_OF_VIRTUAL_MACHINES} virtual machines with {NUMBER_OF_CORES} cores "
        f"and {MEMORY_SIZE} MiB memory each")
    virtual_machines = []
    for number in range(1, NUMBER_OF_VIRTUAL_MACHINES + 1):
        name = f"local-stack-test-{test_id}-{number}"
        volume_uuid = None
        if with_volume and number == VOLUME_VM_NUMBER:
            volume_uuid = volume.create_volume(context, f"{name}-root", DISK_SIZE)["uuid"]
            log(f"    volume {volume_uuid} with {DISK_SIZE} GiB as root-disk of {name}")
        virtual_machines.append(
            reserve_and_create_virtual_machine(context,
                                               name,
                                               network_uuid,
                                               vm_type_uuid,
                                               image_uuid,
                                               public_key_uuid,
                                               volume_uuid=volume_uuid))

    # the virtual machines are installed and booted in parallel, so they are awaited together
    log("waiting until the virtual machines are created on their sakura-hosts ...")
    for virtual_machine_entry in virtual_machines:
        wait_for_created_virtual_machine(context, virtual_machine_entry["uuid"])
        log(f"    {virtual_machine_entry['name']} is created")

    # 6. floating ip-addresses
    log("creating a floating ip-address for every virtual machine")
    for index, virtual_machine_entry in enumerate(virtual_machines):
        name = f"{virtual_machine_entry['name']}-fip"
        if index == 0:
            # create and attach within one call
            floating_ip_data = floating_ip.create_floating_ip(
                context,
                name,
                virtual_machine_uuid=virtual_machine_entry["uuid"])
        else:
            # only reserve first and attach afterwards
            floating_ip_data = floating_ip.create_floating_ip(context, name)
            if floating_ip_data["internal_ip"] is not None:
                raise RuntimeError(f"new floating ip '{floating_ip_data['uuid']}' "
                                   f"is already attached")
            floating_ip_data = floating_ip.attach_floating_ip(context,
                                                              floating_ip_data["uuid"],
                                                              virtual_machine_entry["uuid"])
        if floating_ip_data["internal_ip"] != virtual_machine_entry["internal_ip"]:
            raise RuntimeError(f"floating ip '{floating_ip_data['uuid']}' is attached to "
                               f"'{floating_ip_data['internal_ip']}' instead of "
                               f"'{virtual_machine_entry['internal_ip']}'")
        virtual_machine_entry["floating_ip"] = floating_ip_data["floating_ip"]
        log(f"    {virtual_machine_entry['floating_ip']} "
            f"-> {virtual_machine_entry['internal_ip']}")

    # 7. ssh
    if SSH_NETNS:
        # the credentials of sudo can be expired in the meantime, so they are refreshed here,
        # where a password-prompt is still visible
        subprocess.run(["sudo", "-v"], check=True)
    for virtual_machine_entry in virtual_machines:
        log(f"waiting for ssh on {virtual_machine_entry['floating_ip']} ...")
        output = wait_for_ssh(virtual_machine_entry["floating_ip"])
        log(f"ssh-access to {virtual_machine_entry['name']} works:")
        for line in output.splitlines():
            log(f"    {line}")

    # 8. backup of the project
    if context.isekai_address:
        log("creating a backup of the project with isekai (this takes a while) ...")
        backup_data = create_project_backup(context, f"local-stack-test-{test_id}")
        log(f"backup: {backup_data['uuid']} ({backup_data['file_count']} files, "
            f"{backup_data['total_size']} bytes)")
    else:
        log("isekai is not part of the endpoints of miko, so no backup is created")

    log("")
    log("SUCCESS")
    ssh_prefix = f"sudo ip netns exec {SSH_NETNS} " if SSH_NETNS else ""
    for virtual_machine_entry in virtual_machines:
        floating_ip_address = virtual_machine_entry["floating_ip"]
        log(f"    {ssh_prefix}ssh -i {SSH_KEY_PATH} {VM_USER}@{floating_ip_address}"
            f"    ({virtual_machine_entry['disk_type']})")

    return 0


if __name__ == "__main__":
    sys.exit(main())
