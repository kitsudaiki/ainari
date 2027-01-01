<!-- SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe> -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

<template>
    <div class="card">
        <div class="card-label">Quota</div>
        <div class="card-content">
            <table class="overview-table" v-if="quotas.length > 0">
                <thead>
                    <tr>
                        <th>Project-ID</th>
                        <th>Max Virtual Machines</th>
                        <th>Max Images</th>
                        <th>Max Secrets</th>
                        <th>Max Networks</th>
                        <th>Max Floating IPs</th>
                        <th>Max Volumes</th>
                        <th>Max Volume Size (GiB)</th>
                        <th>Max Objects</th>
                        <th>Max Object Size (GiB)</th>
                        <th>Actions</th>
                    </tr>
                </thead>
                <tbody>
                    <tr v-for="quota in quotas" :key="quota.project_id">
                        <td>{{ quota.project_id }}</td>
                        <td>{{ quota.max_virtual_machine }}</td>
                        <td>{{ quota.max_image }}</td>
                        <td>{{ quota.max_secret }}</td>
                        <td>{{ quota.max_network }}</td>
                        <td>{{ quota.max_floating_ip }}</td>
                        <td>{{ quota.max_volume }}</td>
                        <td>{{ quota.max_volume_size }}</td>
                        <td>{{ quota.max_object }}</td>
                        <td>{{ quota.max_object_size }}</td>
                        <td>
                            <!-- Dropdown menu -->
                            <div
                                class="table-dropdown"
                                @click.stop="toggleDropdown(quota.project_id)"
                            >
                                ⋮
                                <div
                                    v-if="openDropdown === quota.project_id"
                                    class="table-dropdown-menu"
                                >
                                    <button @click="openUpdateModal(quota)">
                                        Change Quota
                                    </button>
                                </div>
                            </div>
                        </td>
                    </tr>
                </tbody>
            </table>

            <NoEntries v-else text="No quotas found" />
        </div>

        <QuotaUpdateModal
            v-if="showUpdateModal"
            :quota="quotaToUpdate"
            :icons="icons"
            @accept="acceptUpdateModal"
            @cancel="cancelUpdateModal"
        />
    </div>
    <div v-if="errorPopupMsg" class="error-popup">
        <button class="error-close-btn" @click="errorPopupMsg = ''">✕</button>
        {{ errorPopupMsg }}
    </div>
</template>

<script setup lang="ts">
import { ref, onMounted, onBeforeUnmount, inject } from "vue";

import { miko } from "@/api";
import type { QuotaBasicResp } from "@/api";
import QuotaUpdateModal from "./quota_update_modal.vue";
import { handleAxiosError } from "@/handleAxiosError";
import NoEntries from "@/components/no_entries.vue";

const errorPopupMsg = ref<string>("");
const quotas = ref<QuotaBasicResp[]>([]);
const showUpdateModal = ref(false);
const openDropdown = ref<string | null>(null);
const quotaToUpdate = ref<QuotaBasicResp | null>(null);
const icons = inject<{ acceptIcon: string; cancelIcon: string }>("icons")!;

async function fetchQuotas() {
    try {
        quotas.value = await miko.listQuotas();
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(err, "Failed to load quotas");
    }
}

//=============================================================================
// Dropdown in table
//=============================================================================
function toggleDropdown(project_id: string) {
    openDropdown.value = openDropdown.value === project_id ? null : project_id;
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
// Update modal
//=============================================================================
function openUpdateModal(quota: QuotaBasicResp) {
    quotaToUpdate.value = quota;
    showUpdateModal.value = true;
    openDropdown.value = null;
}

function cancelUpdateModal() {
    showUpdateModal.value = false;
    quotaToUpdate.value = null;
    openDropdown.value = null; // close any open action dropdown
}

async function acceptUpdateModal() {
    await fetchQuotas();
    cancelUpdateModal();
}

//=============================================================================
// Listener
//=============================================================================
onMounted(fetchQuotas);

onMounted(() => {
    window.addEventListener("click", handleClickOutside);
});

onBeforeUnmount(() => {
    window.removeEventListener("click", handleClickOutside);
});
</script>

<style scoped>
/* Columns 2 through n-1 share remaining space equally */
th:not(:first-child):not(:last-child),
td:not(:first-child):not(:last-child) {
    width: 11%;
}
</style>
