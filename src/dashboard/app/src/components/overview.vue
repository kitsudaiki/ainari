<!-- SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe> -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

<template>
    <div class="divider">
        <span>RESOURCE-USAGE</span>
    </div>
    <div class="usage_overview">
        <div class="card gauge-chart-card">
            <div class="card-label">Virtual Machines</div>
            <GaugeChart
                :value="quotaMetrics.virtualMachines.used"
                :max="quotaMetrics.virtualMachines.max"
            />
        </div>
        <div class="card gauge-chart-card">
            <div class="card-label">Images</div>
            <GaugeChart
                :value="quotaMetrics.images.used"
                :max="quotaMetrics.images.max"
            />
        </div>
        <div class="card gauge-chart-card">
            <div class="card-label">Volumes</div>
            <GaugeChart
                :value="quotaMetrics.volumes.used"
                :max="quotaMetrics.volumes.max"
            />
        </div>
        <div class="card gauge-chart-card">
            <div class="card-label">Volume-size (GiB)</div>
            <GaugeChart
                :value="quotaMetrics.volumeSize.used"
                :max="quotaMetrics.volumeSize.max"
            />
        </div>
        <div class="card gauge-chart-card">
            <div class="card-label">Files and directories</div>
            <GaugeChart
                :value="quotaMetrics.objects.used"
                :max="quotaMetrics.objects.max"
            />
        </div>
        <div class="card gauge-chart-card">
            <div class="card-label">File-size (GiB)</div>
            <GaugeChart
                :value="quotaMetrics.objectSize.used"
                :max="quotaMetrics.objectSize.max"
            />
        </div>
        <div class="card gauge-chart-card">
            <div class="card-label">Secrets</div>
            <GaugeChart
                :value="quotaMetrics.secrets.used"
                :max="quotaMetrics.secrets.max"
            />
        </div>
        <div class="card gauge-chart-card">
            <div class="card-label">Networks</div>
            <GaugeChart
                :value="quotaMetrics.networks.used"
                :max="quotaMetrics.networks.max"
            />
        </div>
        <div class="card gauge-chart-card">
            <div class="card-label">Floating IPs</div>
            <GaugeChart
                :value="quotaMetrics.floatingIps.used"
                :max="quotaMetrics.floatingIps.max"
            />
        </div>
    </div>

    <div class="divider">
        <span>RESOURCE-OVERVIEW</span>
    </div>
    <div class="card">
        <div class="card-label">Virtual Machines</div>
        <div class="card-content">
            <table class="overview-table" v-if="virtualMachines.length > 0">
                <thead>
                    <tr>
                        <th>UUID</th>
                        <th>Name</th>
                        <th>Address</th>
                        <th></th>
                    </tr>
                </thead>
                <tbody>
                    <tr
                        v-for="virtualMachine in virtualMachines"
                        :key="virtualMachine.uuid"
                    >
                        <td>{{ virtualMachine.uuid }}</td>
                        <td>{{ virtualMachine.name }}</td>
                        <td>
                            {{ virtualMachine.proxy_address }}
                        </td>
                        <td></td>
                    </tr>
                </tbody>
            </table>

            <NoEntries v-else text="No virtual machines found" />
        </div>
    </div>
    
    <div v-if="errorPopupMsg" class="error-popup">
        <button class="error-close-btn" @click="errorPopupMsg = ''">✕</button>
        {{ errorPopupMsg }}
    </div>
</template>

<script setup lang="ts">
import { ref, onMounted, reactive } from "vue";

import { hanami, miko, omamori, ryokan } from "@/api";
import type { VirtualMachineBasicResp } from "@/api";
import GaugeChart from "@/components/gauge_chart.vue";
import { handleAxiosError } from "@/handleAxiosError";
import NoEntries from "@/components/no_entries.vue";

const virtualMachines = ref<VirtualMachineBasicResp[]>([]);

// Error handling
const errorPopupMsg = ref<string>("");

// Quota tracking
const quotaMetrics = reactive({
    virtualMachines: { used: 0, max: 1 },
    images: { used: 0, max: 1 },
    volumes: { used: 0, max: 1 },
    volumeSize: { used: 0, max: 1 },
    objects: { used: 0, max: 1 },
    objectSize: { used: 0, max: 1 },
    secrets: { used: 0, max: 1 },
    networks: { used: 0, max: 1 },
    floatingIps: { used: 0, max: 1 },
});

/**
 * Fetches the list of virtual machines of the user from the hanami
 */
async function fetchVirtualMachines() {
    try {
        virtualMachines.value = await hanami.listVirtualMachines();
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(
            err,
            "Failed to load virtual machines",
        );
    }
}

/**
 * Fetches the quota-limits of the project of the login from the miko
 */
async function fetchQuotas() {
    try {
        const quota = await miko.getOwnQuota();

        quotaMetrics.virtualMachines.max = quota.max_virtual_machine;
        quotaMetrics.images.max = quota.max_image;
        quotaMetrics.volumes.max = quota.max_volume;
        quotaMetrics.volumeSize.max = quota.max_volume_size;
        quotaMetrics.objects.max = quota.max_object;
        quotaMetrics.objectSize.max = quota.max_object_size;
        quotaMetrics.secrets.max = quota.max_secret;
        quotaMetrics.networks.max = quota.max_network;
        quotaMetrics.floatingIps.max = quota.max_floating_ip;
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(err, "Failed to load quotas");
    }
}

/**
 * Fetches the used amount of all resources, which are covered by a quota.
 *
 * The hanami has no count-endpoints for networks and floating-ips, so their lists
 * are used instead.
 */
async function fetchUsage() {
    try {
        quotaMetrics.virtualMachines.used =
            await hanami.getVirtualMachineCount();
        quotaMetrics.networks.used = (await hanami.listNetworks()).length;
        quotaMetrics.floatingIps.used = (await hanami.listFloatingIps()).length;
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(
            err,
            "Failed to load usage of the hanami-resources",
        );
    }

    try {
        // snapshots are images, so they are covered by the image-quota
        quotaMetrics.images.used = await ryokan.getImageCount();
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(
            err,
            "Failed to load number of images",
        );
    }

    try {
        // the quota covers the number and the size of all volumes of the project, including the
        // snapshot-volumes. An admin gets the volumes of all projects in the list.
        const volumes = await ryokan.listVolumes();
        quotaMetrics.volumes.used = volumes.length;
        quotaMetrics.volumeSize.used = volumes.reduce((sum, volume) => sum + volume.size, 0);
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(err, "Failed to load volumes");
    }

    try {
        // the size of the files is shown in GiB like the quota, rounded to one decimal
        const usage = await ryokan.getObjectUsage();
        quotaMetrics.objects.used = usage.number_of_objects;
        quotaMetrics.objectSize.used = Math.round((usage.used_bytes / 2 ** 30) * 10) / 10;
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(err, "Failed to load usage of the files");
    }

    try {
        quotaMetrics.secrets.used = await omamori.getSecretCount();
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(
            err,
            "Failed to load number of secrets",
        );
    }
}

// Initialize all data fetching on component mount
onMounted(() => {
    fetchVirtualMachines();
    fetchQuotas();
    fetchUsage();
});
</script>

<style scoped>
/* the gauges share the width of the page, as many in a row as fit */
.usage_overview {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(14.5rem, 1fr));
    gap: 0 1.25rem;
    margin: 0 1rem;
}

.usage_overview .gauge-chart-card {
    width: auto;
    margin: 1rem 0 0.5rem 0;
}
/* uuid and name only take the width of their content, so the address gets the remaining
   space and is shown in a single line */
.overview-table th:nth-child(1),
.overview-table td:nth-child(1),
.overview-table th:nth-child(2),
.overview-table td:nth-child(2) {
    width: 1%;
    white-space: nowrap;
    padding-right: 3rem;
}

.overview-table td:nth-child(3) {
    white-space: nowrap;
}
</style>
