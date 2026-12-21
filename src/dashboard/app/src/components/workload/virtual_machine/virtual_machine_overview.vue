<!--
// Copyright 2022-2026 Tobias Anker <tobias.anker@kitsunemimi.moe>

// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at

//         http://www.apache.org/licenses/LICENSE-2.0

// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
-->

<template>
    <div class="card">
        <div class="card-label">Virtual Machines</div>
        <div class="card-content">
            <!-- Add button -->
            <button class="add-button" @click="openCreateModal">+</button>

            <!-- no header: every row is a multi-line slot, whose fields carry their own captions -->
            <table
                class="overview-table vm-table"
                v-if="virtualMachines.length > 0"
            >
                <tbody>
                    <tr
                        v-for="virtualMachine in virtualMachines"
                        :key="virtualMachine.uuid"
                    >
                        <td class="vm-cell">
                            <div class="vm-layout">
                                <div class="vm-identity">
                                    <div class="vm-name">
                                        {{ virtualMachine.name }}
                                    </div>
                                    <div class="vm-address">
                                        {{ virtualMachine.proxy_address }}
                                    </div>
                                    <div class="vm-uuid">
                                        {{ virtualMachine.uuid }}
                                    </div>
                                </div>

                                <div class="vm-fields">
                                    <div class="vm-field">
                                        <span class="vm-caption">State</span>
                                        <div class="state-cell">
                                            <span
                                                class="state-light"
                                                :class="
                                                    'state-' +
                                                    (vmStates[
                                                        virtualMachine.uuid
                                                    ] ?? 'unknown')
                                                "
                                                :title="
                                                    stateLabels[
                                                        vmStates[
                                                            virtualMachine.uuid
                                                        ] ?? 'unknown'
                                                    ]
                                                "
                                            ></span>
                                            <span class="state-value">
                                                {{
                                                    vmStateValues[
                                                        virtualMachine.uuid
                                                    ] ?? "–"
                                                }}
                                            </span>
                                        </div>
                                    </div>
                                    <div class="vm-field">
                                        <span class="vm-caption">Cores</span>
                                        <span class="vm-value">
                                            {{
                                                formatResource(
                                                    virtualMachine.number_of_cores,
                                                )
                                            }}
                                        </span>
                                    </div>
                                    <div class="vm-field">
                                        <span class="vm-caption">Memory</span>
                                        <span class="vm-value">
                                            {{
                                                formatMemory(
                                                    virtualMachine.memory_size,
                                                )
                                            }}
                                        </span>
                                    </div>
                                    <div class="vm-field">
                                        <span class="vm-caption">Disk</span>
                                        <span class="vm-value">
                                            {{
                                                formatResource(
                                                    virtualMachine.disk_size,
                                                    "GiB",
                                                )
                                            }}
                                        </span>
                                    </div>
                                </div>
                            </div>
                        </td>
                        <td>
                            <!-- Dropdown menu -->
                            <div
                                class="table-dropdown"
                                @click.stop="
                                    toggleDropdown(virtualMachine.uuid)
                                "
                            >
                                ⋮
                                <div
                                    v-if="openDropdown === virtualMachine.uuid"
                                    class="table-dropdown-menu"
                                >
                                    <button
                                        @click="openInfoModal(virtualMachine)"
                                    >
                                        Info
                                    </button>
                                    <button
                                        @click="
                                            switchToTasks(virtualMachine.uuid)
                                        "
                                    >
                                        Show tasks
                                    </button>
                                    <button
                                        @click="
                                            switchToNetworkFilter(
                                                virtualMachine.uuid,
                                            )
                                        "
                                    >
                                        Show network filter
                                    </button>
                                    <button
                                        @click="
                                            changePowerState(
                                                virtualMachine,
                                                'start',
                                            )
                                        "
                                    >
                                        Start
                                    </button>
                                    <button
                                        @click="
                                            changePowerState(
                                                virtualMachine,
                                                'stop',
                                            )
                                        "
                                    >
                                        Stop
                                    </button>
                                    <button
                                        @click="
                                            changePowerState(
                                                virtualMachine,
                                                'reboot',
                                            )
                                        "
                                    >
                                        Reboot
                                    </button>
                                    <button
                                        @click="
                                            openSnapshotSaveModal(
                                                virtualMachine,
                                            )
                                        "
                                    >
                                        Save snapshot
                                    </button>
                                    <button
                                        @click="
                                            openSnapshotRestoreModal(
                                                virtualMachine,
                                            )
                                        "
                                    >
                                        Restore from snapshot
                                    </button>
                                    <button
                                        v-if="isekaiDeployed"
                                        @click="openBackupModal(virtualMachine)"
                                    >
                                        Create backup
                                    </button>
                                    <button
                                        v-if="isAdmin"
                                        @click="
                                            openMigrateModal(virtualMachine)
                                        "
                                    >
                                        Migrate
                                    </button>
                                    <button
                                        @click="openDeleteModal(virtualMachine)"
                                    >
                                        Delete
                                    </button>
                                </div>
                            </div>
                        </td>
                    </tr>
                </tbody>
            </table>

            <NoEntries v-else text="No virtual machines found" />
        </div>

        <VirtualMachineCreateModal
            v-if="showCreateModal"
            :icons="icons"
            @accept="acceptCreateModal"
            @reserved="fetchVirtualMachines"
            @cancel="cancelCreateModal"
        />

        <VirtualMachineInfoModal
            v-if="showInfoModal"
            :virtual_machine="virtualMachineToShow"
            :icons="icons"
            @cancel="cancelInfoModal"
        />

        <VirtualMachineDeleteModal
            v-if="showDeleteModal"
            :virtual_machine="virtualMachineToDelete"
            :icons="icons"
            @accept="acceptDeleteModal"
            @cancel="cancelDeleteModal"
        />

        <VirtualMachineMigrateModal
            v-if="showMigrateModal"
            :virtual_machine="virtualMachineToMigrate"
            :icons="icons"
            @accept="acceptMigrateModal"
            @cancel="cancelMigrateModal"
        />

        <SnapshotSaveModal
            v-if="showSnapshotSaveModal"
            :virtual_machine_uuid="snapshotVirtualMachineUuid"
            :torii_address="snapshotToriiAddress"
            :icons="icons"
            @accept="closeSnapshotModals"
            @cancel="closeSnapshotModals"
        />

        <BackupCreateModal
            v-if="virtualMachineToBackup"
            :virtual-machine="virtualMachineToBackup"
            :icons="icons"
            @accept="acceptBackupModal"
            @cancel="virtualMachineToBackup = null"
        />

        <SnapshotRestoreModal
            v-if="showSnapshotRestoreModal"
            :virtual_machine_uuid="snapshotVirtualMachineUuid"
            :torii_address="snapshotToriiAddress"
            :disk_type="snapshotDiskType"
            :icons="icons"
            @accept="closeSnapshotModals"
            @cancel="closeSnapshotModals"
        />
    </div>
    <div v-if="errorPopupMsg" class="error-popup">
        <button class="error-close-btn" @click="errorPopupMsg = ''">✕</button>
        {{ errorPopupMsg }}
    </div>
</template>

<script setup lang="ts">
import { ref, onMounted, onBeforeUnmount, inject } from "vue";

import { getAuthContext } from "@/auth_context";
import { hanami, hasIsekai, sakura } from "@/api";
import type {
    BackupJobResp,
    DiskType,
    TaskResp,
    VirtualMachineBasicResp,
    VirtualMachineState,
} from "@/api";
import VirtualMachineCreateModal from "./virtual_machine_create_modal.vue";
import VirtualMachineInfoModal from "./virtual_machine_info_modal.vue";
import VirtualMachineDeleteModal from "./virtual_machine_delete_modal.vue";
import VirtualMachineMigrateModal from "./virtual_machine_migrate_modal.vue";
import SnapshotSaveModal from "./snapshot_save_modal.vue";
import SnapshotRestoreModal from "./snapshot_restore_modal.vue";
import BackupCreateModal from "@/components/storage/backup/backup_create_modal.vue";
import { handleAxiosError } from "@/handleAxiosError";
import NoEntries from "@/components/no_entries.vue";

const errorPopupMsg = ref<string>("");
const virtualMachines = ref<VirtualMachineBasicResp[]>([]);
const showCreateModal = ref(false);
const showInfoModal = ref(false);
const showDeleteModal = ref(false);
const openDropdown = ref<string | null>(null);
const virtualMachineToShow = ref<VirtualMachineBasicResp | null>(null);
const virtualMachineToDelete = ref<VirtualMachineBasicResp | null>(null);
const showMigrateModal = ref(false);
const virtualMachineToMigrate = ref<VirtualMachineBasicResp | null>(null);
// only admins can migrate virtual machines. The view is created again with a
// switch of the project, which brings a new token.
const isAdmin = getAuthContext().is_admin === "true";
const showSnapshotSaveModal = ref(false);
const showSnapshotRestoreModal = ref(false);
const snapshotVirtualMachineUuid = ref<string | null>(null);
// the torii-address of the virtual-machine, which is needed to reach its sakura
const snapshotToriiAddress = ref<string>("");
// a virtual-machine with a volume restores snapshot-volumes instead of snapshot-images
const snapshotDiskType = ref<DiskType>("LOCAL");
// backups are only available, if isekai is deployed
const isekaiDeployed = hasIsekai();
const virtualMachineToBackup = ref<VirtualMachineBasicResp | null>(null);

// State of each virtual machine, shown as traffic-light in the table. "pending"
// is only local and shows, that a start-, stop- or reboot-task is not finished yet.
type VmState = "unknown" | "pending" | Lowercase<VirtualMachineState>;
const stateLabels: Record<VmState, string> = {
    unknown: "Unknown",
    pending: "Task in progress",
    reserved: "Reserved, not created yet",
    created: "Creating",
    running: "Running",
    stopped: "Stopped",
    restoring: "Restoring snapshot",
    migrating: "Migrating to another host",
    error: "Error",
};
// states, which change without an action of the user, so they are polled
const transitionalStates: VmState[] = [
    "unknown",
    "pending",
    "reserved",
    "created",
    "restoring",
    "migrating",
];
const vmStates = ref<Record<string, VmState>>({});
// last known `vm_state` of each virtual machine, which is printed next to the
// traffic-light. It is kept while a task is pending.
const vmStateValues = ref<Record<string, VirtualMachineState>>({});
// task of the last start-, stop- or reboot-action of a virtual machine, which
// is followed until it is finished
const pendingPowerTasks: Record<
    string,
    { toriiAddress: string; taskUuid: string }
> = {};
// migrations, which were started here. A virtual machine is only frozen in the
// state MIGRATING, after the migration started on its host, so it is shown as
// pending until then. A migration, which failed before, is followed at most
// for `migrationStartTimeoutMs`.
const pendingMigrations: Record<string, { since: number; seen: boolean }> = {};
const migrationStartTimeoutMs = 60_000;
let statePollTimer: ReturnType<typeof setInterval> | null = null;
let statePollRunning = false;
const icons = inject<{ acceptIcon: string; cancelIcon: string }>("icons")!;

const emit = defineEmits<{
    (e: "change-view", payload: { view: string; id: string }): void;
}>();

function switchToTasks(virtual_machine_uuid: string) {
    emit("change-view", { view: "WorkloadTask", id: virtual_machine_uuid });
}

function switchToNetworkFilter(virtual_machine_uuid: string) {
    emit("change-view", {
        view: "WorkloadNetworkFilter",
        id: virtual_machine_uuid,
    });
}

//=============================================================================
// Resources
//=============================================================================
// Virtual machines of older versions have no stored resources, which is signaled by 0.
function formatResource(value: number, unit: string = ""): string {
    if (value <= 0) return "–";
    return unit ? `${value} ${unit}` : `${value}`;
}

/** The memory is provided in MiB, but bigger values are easier to read in GiB. */
function formatMemory(mib: number): string {
    if (mib < 1024) return formatResource(mib, "MiB");
    return `${Math.round((mib / 1024) * 10) / 10} GiB`;
}

async function fetchVirtualMachines() {
    try {
        virtualMachines.value = await hanami.listVirtualMachines();
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(
            err,
            "Failed to load virtual machines",
        );
        return;
    }

    // drop states of virtual machines, which don't exist anymore
    const states: Record<string, VmState> = {};
    const stateValues: Record<string, VirtualMachineState> = {};
    for (const virtualMachine of virtualMachines.value) {
        states[virtualMachine.uuid] =
            vmStates.value[virtualMachine.uuid] ?? "unknown";
        const stateValue = vmStateValues.value[virtualMachine.uuid];
        if (stateValue) {
            stateValues[virtualMachine.uuid] = stateValue;
        }
    }
    vmStates.value = states;
    vmStateValues.value = stateValues;

    await Promise.all(
        virtualMachines.value.map((vm) => updateVirtualMachineState(vm.uuid)),
    );
}

//=============================================================================
// State of the virtual machines
//=============================================================================
async function fetchVirtualMachineState(uuid: string): Promise<VmState> {
    const pendingTask = pendingPowerTasks[uuid];
    if (pendingTask) {
        try {
            const task = await sakura.getTask(
                pendingTask.toriiAddress,
                uuid,
                pendingTask.taskUuid,
            );
            if (task.state === "Queued" || task.state === "Active") {
                return "pending";
            }
        } catch {
            // the task can not be followed, so only the state is shown
        }
        delete pendingPowerTasks[uuid];
    }

    try {
        const virtualMachine = await hanami.getVirtualMachine(uuid);
        // the virtual machine could have been removed from the list in the meantime
        if (uuid in vmStates.value) {
            vmStateValues.value[uuid] = virtualMachine.vm_state;
        }
        if (isWaitingForMigration(uuid, virtualMachine.vm_state)) {
            return "pending";
        }
        return virtualMachine.vm_state.toLowerCase() as VmState;
    } catch {
        // the state is unknown, so an old value must not be shown anymore
        delete vmStateValues.value[uuid];
        return "error";
    }
}

/**
 * Checks, if a migration, which was started here, didn't freeze the virtual
 * machine yet, so it is still shown as pending.
 */
function isWaitingForMigration(
    uuid: string,
    state: VirtualMachineState,
): boolean {
    const migration = pendingMigrations[uuid];
    if (!migration) return false;
    if (state === "MIGRATING") {
        migration.seen = true;
        return false;
    }
    if (
        migration.seen ||
        Date.now() - migration.since > migrationStartTimeoutMs
    ) {
        delete pendingMigrations[uuid];
        return false;
    }
    return true;
}

async function updateVirtualMachineState(uuid: string) {
    const state = await fetchVirtualMachineState(uuid);
    // the virtual machine could have been removed from the list in the meantime
    if (uuid in vmStates.value) {
        vmStates.value[uuid] = state;
    }
}

// checks every second all virtual machines, whose state is still changing
async function pollTransitionalVirtualMachines() {
    // skip, if the previous check is still running
    if (statePollRunning) return;
    statePollRunning = true;
    try {
        const transitional = Object.keys(vmStates.value).filter((uuid) =>
            transitionalStates.includes(vmStates.value[uuid]),
        );
        await Promise.all(transitional.map(updateVirtualMachineState));
    } finally {
        statePollRunning = false;
    }
}

//=============================================================================
// Dropdown in table
//=============================================================================
function toggleDropdown(uuid: string) {
    openDropdown.value = openDropdown.value === uuid ? null : uuid;
}

function handleClickOutside(event: MouseEvent) {
    const dropdowns = document.querySelectorAll(".table-dropdown");
    let clickedInside = false;
    dropdowns.forEach((dropdown) => {
        if (dropdown.contains(event.target as Node)) {
            clickedInside = true;
        }
    });
    if (!clickedInside) {
        openDropdown.value = null; // close the dropdown
    }
}

//=============================================================================
// Create modal, which reserves a virtual machine and deploys image and
// public-key on it
//=============================================================================
function openCreateModal() {
    showCreateModal.value = true;
}
function cancelCreateModal() {
    showCreateModal.value = false;
}
async function acceptCreateModal() {
    await fetchVirtualMachines();
    cancelCreateModal();
}

//=============================================================================
// Info modal
//=============================================================================
function openInfoModal(virtualMachine: VirtualMachineBasicResp) {
    virtualMachineToShow.value = virtualMachine;
    showInfoModal.value = true;
    openDropdown.value = null;
}
function cancelInfoModal() {
    showInfoModal.value = false;
    virtualMachineToShow.value = null;
    openDropdown.value = null;
}

//=============================================================================
// Delete modal
//=============================================================================
function openDeleteModal(virtualMachine: VirtualMachineBasicResp) {
    virtualMachineToDelete.value = virtualMachine;
    showDeleteModal.value = true;
    openDropdown.value = null;
}
function cancelDeleteModal() {
    showDeleteModal.value = false;
    virtualMachineToDelete.value = null;
    openDropdown.value = null; // close any open action dropdown
}
async function acceptDeleteModal() {
    await fetchVirtualMachines();
    cancelDeleteModal();
}

//=============================================================================
// Migrate modal, which moves a virtual machine to another host (admin only)
//=============================================================================
function openMigrateModal(virtualMachine: VirtualMachineBasicResp) {
    virtualMachineToMigrate.value = virtualMachine;
    showMigrateModal.value = true;
    openDropdown.value = null;
}
function cancelMigrateModal() {
    showMigrateModal.value = false;
    virtualMachineToMigrate.value = null;
    openDropdown.value = null;
}
function acceptMigrateModal(virtualMachineUuid: string) {
    // the migration runs in the background and is followed by the state-polling
    pendingMigrations[virtualMachineUuid] = { since: Date.now(), seen: false };
    vmStates.value[virtualMachineUuid] = "pending";
    cancelMigrateModal();
}

//=============================================================================
// Power-state, which is changed by a new task on the virtual machine
//=============================================================================
type PowerAction = "start" | "stop" | "reboot";
const powerFunctions: Record<
    PowerAction,
    (toriiAddress: string, virtualMachineUuid: string) => Promise<TaskResp>
> = {
    start: sakura.startVirtualMachine,
    stop: sakura.stopVirtualMachine,
    reboot: sakura.rebootVirtualMachine,
};

/**
 * The sakura is only reachable through the torii, so the address of the
 * virtual-machine is resolved first. The task runs in the background and is
 * followed by the state-polling, until it is finished.
 */
async function changePowerState(
    virtualMachine: VirtualMachineBasicResp,
    action: PowerAction,
) {
    openDropdown.value = null;
    try {
        const resp = await hanami.getVirtualMachine(virtualMachine.uuid);
        const task = await powerFunctions[action](
            resp.torii_address,
            virtualMachine.uuid,
        );
        pendingPowerTasks[virtualMachine.uuid] = {
            toriiAddress: resp.torii_address,
            taskUuid: task.uuid,
        };
        vmStates.value[virtualMachine.uuid] = "pending";
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(
            err,
            `Failed to ${action} virtual machine`,
        );
    }
}

//=============================================================================
// Snapshot modals, which both create a new task on the virtual machine
//=============================================================================
/**
 * The sakura is only reachable through the torii, so the address of the
 * virtual-machine has to be resolved, before a snapshot modal can be shown.
 */
async function prepareSnapshotModal(
    virtualMachine: VirtualMachineBasicResp,
): Promise<boolean> {
    openDropdown.value = null;
    try {
        const resp = await hanami.getVirtualMachine(virtualMachine.uuid);
        snapshotToriiAddress.value = resp.torii_address;
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(
            err,
            "Failed to load virtual machine",
        );
        return false;
    }
    snapshotVirtualMachineUuid.value = virtualMachine.uuid;
    snapshotDiskType.value = virtualMachine.disk_type;
    return true;
}
async function openSnapshotSaveModal(virtualMachine: VirtualMachineBasicResp) {
    if (await prepareSnapshotModal(virtualMachine)) {
        showSnapshotSaveModal.value = true;
    }
}
async function openSnapshotRestoreModal(
    virtualMachine: VirtualMachineBasicResp,
) {
    if (await prepareSnapshotModal(virtualMachine)) {
        showSnapshotRestoreModal.value = true;
    }
}
function closeSnapshotModals() {
    showSnapshotSaveModal.value = false;
    showSnapshotRestoreModal.value = false;
    snapshotVirtualMachineUuid.value = null;
    snapshotToriiAddress.value = "";
}

//=============================================================================
// Backup modal
//=============================================================================
function openBackupModal(virtualMachine: VirtualMachineBasicResp) {
    virtualMachineToBackup.value = virtualMachine;
    openDropdown.value = null;
}
// the backup is created by a job in the background, which is followed in the view of the backups
function acceptBackupModal(result: BackupJobResp) {
    virtualMachineToBackup.value = null;
    emit("change-view", { view: "StorageBackup", id: result.backup.uuid });
}

//=============================================================================
// Listener
//=============================================================================
onMounted(fetchVirtualMachines);

onMounted(() => {
    window.addEventListener("click", handleClickOutside);
    statePollTimer = setInterval(pollTransitionalVirtualMachines, 1000);
});

onBeforeUnmount(() => {
    window.removeEventListener("click", handleClickOutside);
    if (statePollTimer !== null) {
        clearInterval(statePollTimer);
        statePollTimer = null;
    }
});
</script>

<style scoped>
/* more distance to the add-button, because the rows are higher than in other tables */
.vm-table {
    margin-top: 1.25rem;
}

/* wider than the default, so "Restore from snapshot" fits in one line */
.table-dropdown-menu {
    min-width: 13rem;
}

/* the vm-cell is the first cell, but holds more than the UUID, so the mono-font and the
fixed width of the shared overview-table are reset here */
.overview-table td.vm-cell {
    width: auto;
    white-space: normal;
    font-family: var(--title-font-family);
    font-size: 1rem;
    font-weight: 500;
    letter-spacing: 0.02em;
    padding-top: 0.8rem;
    padding-bottom: 0.8rem;
}

/* identity on the left, fields on the right. On small screens the fields wrap below the
identity. */
.vm-layout {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.75rem 2.5rem;
}

.vm-identity {
    flex: 1 1 18rem;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
}

.vm-name {
    color: var(--color-text);
    font-size: 1.05rem;
    overflow-wrap: anywhere;
}

.vm-address {
    color: var(--color-text-light);
    font-size: 0.85rem;
    overflow-wrap: anywhere;
}

/* the UUID inherits the color of the first cell, so it lights up on hover like in the
other overview-tables */
.vm-uuid {
    font-family: var(--mono-font-family);
    font-size: 0.75rem;
    font-weight: 400;
    letter-spacing: 0;
    overflow-wrap: anywhere;
}

/* state and resources get equal columns */
.vm-fields {
    flex: 3 1 30rem;
    display: grid;
    grid-template-columns: repeat(4, minmax(7rem, 1fr));
    gap: 0.5rem 1.5rem;
}

.vm-field {
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
}

.vm-caption {
    font-size: 0.68rem;
    text-transform: uppercase;
    letter-spacing: 0.16em;
    color: var(--color-text-light);
}

.vm-value,
.state-value {
    color: var(--color-text);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
}

/* light and value side by side, both centered vertically */
.state-cell {
    display: flex;
    align-items: center;
    gap: 0.5rem;
}

.state-light {
    flex-shrink: 0;
    /* small diamond, like the markers of the section-headers */
    width: 0.55rem;
    height: 0.55rem;
    margin: 0 0.15rem;
    transform: rotate(45deg);
    background-color: var(--color-text-light);
}

.state-running {
    background-color: var(--color-usage-ok);
    box-shadow: 0 0 0.5rem var(--color-usage-ok);
}

.state-reserved,
.state-created,
.state-restoring,
.state-migrating,
.state-pending {
    background-color: var(--color-usage-warning);
    box-shadow: 0 0 0.5rem var(--color-usage-warning);
}

.state-error {
    background-color: var(--color-usage-critical);
    box-shadow: 0 0 0.5rem var(--color-usage-critical);
}
</style>
