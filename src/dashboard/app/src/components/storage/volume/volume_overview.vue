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
        <div class="card-label">Volumes</div>
        <div class="card-content">
            <!-- Add button -->
            <button class="add-button" @click="openAddModal">+</button>

            <table class="overview-table" v-if="volumes.length > 0">
                <thead>
                    <tr>
                        <th>UUID</th>
                        <th>Name</th>
                        <th>Size</th>
                        <th>Status</th>
                        <th>Snapshot</th>
                        <th>Virtual Machine</th>
                        <th>Actions</th>
                    </tr>
                </thead>
                <tbody>
                    <tr v-for="volume in volumes" :key="volume.uuid">
                        <td>{{ volume.uuid }}</td>
                        <td>{{ volume.name }}</td>
                        <td>{{ volume.size }} GiB</td>
                        <td>{{ volume.volume_status }}</td>
                        <td>{{ volume.is_snapshot ? "Yes" : "No" }}</td>
                        <td>{{ volume.attached_vm_uuid ?? "-" }}</td>
                        <td>
                            <!-- Dropdown menu -->
                            <div
                                class="table-dropdown"
                                @click.stop="toggleDropdown(volume.uuid)"
                            >
                                ⋮
                                <div
                                    v-if="openDropdown === volume.uuid"
                                    class="table-dropdown-menu"
                                >
                                    <button @click="openInfoModal(volume)">
                                        Info
                                    </button>
                                    <!-- a snapshot never changes and a used volume can't grow -->
                                    <button
                                        v-if="isResizable(volume)"
                                        @click="openResizeModal(volume)"
                                    >
                                        Resize
                                    </button>
                                    <button
                                        v-if="volume.attached_vm_uuid === null"
                                        @click="openDeleteModal(volume)"
                                    >
                                        Delete
                                    </button>
                                </div>
                            </div>
                        </td>
                    </tr>
                </tbody>
            </table>

            <NoEntries v-else text="No volumes found" />
        </div>

        <VolumeCreateModal
            v-if="showAddModal"
            :icons="icons"
            @accept="acceptAddModal"
            @cancel="cancelAddModal"
        />

        <VolumeInfoModal
            v-if="showInfoModal"
            :volume="volumeToShow"
            :icons="icons"
            @cancel="cancelInfoModal"
        />

        <VolumeResizeModal
            v-if="showResizeModal"
            :volume="volumeToResize"
            :icons="icons"
            @accept="acceptResizeModal"
            @cancel="cancelResizeModal"
        />

        <VolumeDeleteModal
            v-if="showDeleteModal"
            :volume="volumeToDelete"
            :icons="icons"
            @accept="acceptDeleteModal"
            @cancel="cancelDeleteModal"
        />
    </div>
    <div v-if="errorPopupMsg" class="error-popup">
        <button class="error-close-btn" @click="errorPopupMsg = ''">✕</button>
        {{ errorPopupMsg }}
    </div>
</template>

<script setup lang="ts">
import { ref, watch, onMounted, onBeforeUnmount, inject } from "vue";

import { ryokan } from "@/api";
import type { VolumeBasicResp } from "@/api";
import VolumeCreateModal from "./volume_create_modal.vue";
import VolumeInfoModal from "./volume_info_modal.vue";
import VolumeResizeModal from "./volume_resize_modal.vue";
import VolumeDeleteModal from "./volume_delete_modal.vue";
import { handleAxiosError } from "@/handleAxiosError";
import NoEntries from "@/components/no_entries.vue";

const errorPopupMsg = ref<string>("");
const volumes = ref<VolumeBasicResp[]>([]);
const showAddModal = ref(false);
const showInfoModal = ref(false);
const showResizeModal = ref(false);
const showDeleteModal = ref(false);
const openDropdown = ref<string | null>(null);
const volumeToShow = ref<VolumeBasicResp | null>(null);
const volumeToResize = ref<VolumeBasicResp | null>(null);
const volumeToDelete = ref<VolumeBasicResp | null>(null);
const icons = inject<{ acceptIcon: string; cancelIcon: string }>("icons")!;

/** States, which end by themselves, so the list is reloaded, until they are over */
const TRANSITIONAL_STATES = ["CREATING", "ATTACHING", "DETACHING", "RESIZING", "RESTORING", "DELETING"];

async function fetchVolumes() {
    try {
        volumes.value = await ryokan.listVolumes();
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(err, "Failed to load volumes");
    }
}

function isResizable(volume: VolumeBasicResp): boolean {
    return !volume.is_snapshot && volume.volume_status === "AVAILABLE";
}

//=============================================================================
// Refresh while volumes change their state
//=============================================================================
const REFRESH_INTERVAL_MS = 5000;
let refreshTimer: ReturnType<typeof setInterval> | null = null;

// attachments by virtual machines and snapshots change the state in the background
function refreshWhilePending() {
    const pending = volumes.value.some((volume) =>
        TRANSITIONAL_STATES.includes(volume.volume_status),
    );
    if (pending && refreshTimer === null) {
        refreshTimer = setInterval(fetchVolumes, REFRESH_INTERVAL_MS);
    } else if (!pending && refreshTimer !== null) {
        clearInterval(refreshTimer);
        refreshTimer = null;
    }
}
watch(volumes, refreshWhilePending);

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
// Add volume modal
//=============================================================================
function openAddModal() {
    showAddModal.value = true;
}
function cancelAddModal() {
    showAddModal.value = false;
}
async function acceptAddModal() {
    await fetchVolumes();
    cancelAddModal();
}

//=============================================================================
// Info modal
//=============================================================================
function openInfoModal(volume: VolumeBasicResp) {
    volumeToShow.value = volume;
    showInfoModal.value = true;
    openDropdown.value = null;
}
function cancelInfoModal() {
    showInfoModal.value = false;
    volumeToShow.value = null;
    openDropdown.value = null;
}

//=============================================================================
// Resize modal
//=============================================================================
function openResizeModal(volume: VolumeBasicResp) {
    volumeToResize.value = volume;
    showResizeModal.value = true;
    openDropdown.value = null;
}
function cancelResizeModal() {
    showResizeModal.value = false;
    volumeToResize.value = null;
    openDropdown.value = null;
}
async function acceptResizeModal() {
    await fetchVolumes();
    cancelResizeModal();
}

//=============================================================================
// Delete modal
//=============================================================================
function openDeleteModal(volume: VolumeBasicResp) {
    volumeToDelete.value = volume;
    showDeleteModal.value = true;
    openDropdown.value = null;
}
function cancelDeleteModal() {
    showDeleteModal.value = false;
    volumeToDelete.value = null;
    openDropdown.value = null;
}
async function acceptDeleteModal() {
    await fetchVolumes();
    cancelDeleteModal();
}

//=============================================================================
// Listener
//=============================================================================
onMounted(fetchVolumes);

onMounted(() => {
    window.addEventListener("click", handleClickOutside);
});

onBeforeUnmount(() => {
    window.removeEventListener("click", handleClickOutside);
    if (refreshTimer !== null) {
        clearInterval(refreshTimer);
    }
});
</script>

<style scoped>
.overview-table td:nth-child(3) {
    width: 6rem;
}
</style>
