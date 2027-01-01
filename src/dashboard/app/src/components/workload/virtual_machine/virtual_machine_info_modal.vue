<!-- SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe> -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

<template>
    <div class="modal-overlay" @click.self="cancel">
        <div class="modal virtual-machine-info-modal">
            <div class="modal-topbar">
                <span>Info</span>
            </div>
            <div class="modal-content">
                <table v-if="info">
                    <tbody>
                        <tr>
                            <td>UUID</td>
                            <td>{{ info.uuid }}</td>
                        </tr>
                        <tr>
                            <td>Name</td>
                            <td>{{ info.name }}</td>
                        </tr>
                        <tr>
                            <td>State</td>
                            <td>{{ info.vm_state }}</td>
                        </tr>
                        <tr>
                            <td>Number of Cores</td>
                            <td>{{ info.number_of_cores }}</td>
                        </tr>
                        <tr>
                            <td>Memory Size</td>
                            <td>{{ info.memory_size }} MiB</td>
                        </tr>
                        <tr>
                            <td>Disk Type</td>
                            <td>{{ info.disk_type }}</td>
                        </tr>
                        <tr>
                            <td>Disk Size</td>
                            <td>{{ info.disk_size }} GiB</td>
                        </tr>
                        <tr>
                            <td>Image-UUID</td>
                            <td>{{ info.image_uuid }}</td>
                        </tr>
                        <tr>
                            <td>Network-UUID</td>
                            <td>{{ info.network_uuid }}</td>
                        </tr>
                        <tr>
                            <td>Internal IP</td>
                            <td>{{ info.internal_ip }}</td>
                        </tr>
                        <tr>
                            <td>Torii-Address</td>
                            <td>{{ info.torii_address }}</td>
                        </tr>
                        <tr>
                            <td>Created At</td>
                            <td>{{ info.created_at }}</td>
                        </tr>
                        <tr>
                            <td>Created By</td>
                            <td>{{ info.created_by }}</td>
                        </tr>
                        <tr>
                            <td>Updated At</td>
                            <td>{{ info.updated_at }}</td>
                        </tr>
                        <tr>
                            <td>Updated By</td>
                            <td>{{ info.updated_by }}</td>
                        </tr>
                    </tbody>
                </table>
            </div>

            <div class="modal-bottombar">
                <div class="modal-actions">
                    <button class="icon-button" @click="cancel">
                        <img :src="icons.cancelIcon" alt="Cancel" />
                    </button>
                </div>
            </div>
        </div>
    </div>
    <div v-if="errorPopupMsg" class="error-popup">
        <button class="error-close-btn" @click="errorPopupMsg = ''">✕</button>
        {{ errorPopupMsg }}
    </div>
</template>

<script lang="ts" setup>
import { ref, onMounted } from "vue";

import { hanami } from "@/api";
import type { VirtualMachineBasicResp, VirtualMachineResp } from "@/api";
import common from "@/common";
import { handleAxiosError } from "@/handleAxiosError";

interface Props {
    virtual_machine: VirtualMachineBasicResp | null;
    icons: { acceptIcon: string; cancelIcon: string };
}
const props = defineProps<Props>();
const emit = defineEmits<{
    (e: "cancel"): void;
}>();

const info = ref<VirtualMachineResp | null>(null);
const errorPopupMsg = ref<string>("");

async function fetchInfo(uuid: string) {
    try {
        const data = await hanami.getVirtualMachine(uuid);
        data.created_at = common.formatDateTime(data.created_at);
        data.updated_at = common.formatDateTime(data.updated_at);
        info.value = data;
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(
            err,
            "Failed to load virtual-machine-info",
        );
    }
}

function cancel() {
    emit("cancel");
}

onMounted(() => {
    if (props.virtual_machine) {
        fetchInfo(props.virtual_machine.uuid);
    }
});
</script>

<style scoped>
.virtual-machine-info-modal {
    width: 40rem;
}
</style>
