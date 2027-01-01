<!-- SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe> -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

<template>
    <div class="modal-overlay" @click.self="cancel">
        <div class="modal volume-info-modal">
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
                            <td>Size</td>
                            <td>{{ info.size }} GiB</td>
                        </tr>
                        <tr>
                            <td>Status</td>
                            <td>{{ info.volume_status }}</td>
                        </tr>
                        <tr>
                            <td>Storage-backend</td>
                            <td>{{ info.backend_type }}</td>
                        </tr>
                        <tr>
                            <td>Initialized</td>
                            <td>{{ info.is_initialized ? "Yes" : "No" }}</td>
                        </tr>
                        <tr>
                            <td>Snapshot</td>
                            <td>{{ info.is_snapshot ? "Yes" : "No" }}</td>
                        </tr>
                        <tr>
                            <td>Virtual Machine</td>
                            <td>{{ info.attached_vm_uuid ?? "-" }}</td>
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

import { ryokan } from "@/api";
import type { VolumeBasicResp, VolumeResp } from "@/api";
import common from "@/common";
import { handleAxiosError } from "@/handleAxiosError";

interface Props {
    volume: VolumeBasicResp | null;
    icons: { acceptIcon: string; cancelIcon: string };
}
const props = defineProps<Props>();
const emit = defineEmits<{
    (e: "cancel"): void;
}>();

const info = ref<VolumeResp | null>(null);
const errorPopupMsg = ref<string>("");

async function fetchInfo(uuid: string) {
    try {
        const data = await ryokan.getVolume(uuid);
        data.created_at = common.formatDateTime(data.created_at);
        data.updated_at = common.formatDateTime(data.updated_at);
        info.value = data;
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(err, "Failed to load volume-info");
    }
}

function cancel() {
    emit("cancel");
}

onMounted(() => {
    if (props.volume) {
        fetchInfo(props.volume.uuid);
    }
});
</script>

<style scoped>
.volume-info-modal {
    width: 40rem;
}
</style>
