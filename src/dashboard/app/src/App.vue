<!-- 
// Copyright 2022-2026 Tobias Anker <tobias.anker@kitsunemimi.moe>

// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at

//     http://www.apache.org/licenses/LICENSE-2.0

// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License. 
-->

<template>
    <div class="app">
        <div class="background">
            <!-- <img
                src="./assets/background_pattern.svg"
                class="logo-icon top-left"
            /> -->
        </div>
        <!-- blur overlay -->
        <div class="overlay"></div>

        <!-- Login popup -->
        <Login v-if="!isLoggedIn" @login-success="handleLoginSuccess" />

        <!-- Dashboard -->
        <template v-else>
            <Topbar
                :username="username"
                @logout="handleLogout"
                @switch-project="showProjectSwitch = true"
                @change-passphrase="showPassphraseChange = true"
            />
            <ProjectSwitchModal
                v-if="showProjectSwitch"
                :icons="{ acceptIcon, cancelIcon }"
                @accept="handleProjectSwitch"
                @cancel="showProjectSwitch = false"
            />
            <PassphraseChangeModal
                v-if="showPassphraseChange"
                :icons="{ acceptIcon, cancelIcon }"
                @accept="showPassphraseChange = false"
                @cancel="showPassphraseChange = false"
            />
            <div class="main">
                <Sidebar
                    :isAdmin="isAdmin"
                    :projectId="projectId"
                    @switch-project="showProjectSwitch = true"
                    @change-view="
                        ({ view, id }) => {
                            currentView = view;
                            currentId = id;
                        }
                    "
                />
                <div class="content">
                    <!-- @change-view="currentView = $event" right here provides each loaded 
                     component the ability to change the component, like the sidebar does -->
                    <!-- the key is changed by a project-switch, which reloads the view with the
                     resources of the new project -->
                    <component
                        :is="components[currentView]"
                        :key="viewKey"
                        :id="currentId"
                        @change-view="
                            ({ view, id }) => {
                                currentView = view;
                                currentId = id ?? null;
                            }
                        "
                    />
                </div>
            </div>
        </template>
    </div>

    <div v-if="tokenExpireError" class="error-popup">
        <button class="error-close-btn" @click="tokenExpireError = ''">
            ✕
        </button>
        {{ tokenExpireError }}
    </div>
</template>

<script setup lang="ts">
// Import necessary Vue composition API functions
import { ref, provide, onMounted, onUnmounted } from "vue";

// Import all the Vue components used in the application
import Sidebar from "@/components/sidebar.vue";
import Topbar from "@/components/topbar.vue";
import Login from "@/components/login.vue";
import ProjectSwitchModal from "@/components/project_switch_modal.vue";
import PassphraseChangeModal from "@/components/passphrase_change_modal.vue";
import Overview from "@/components/overview.vue";
import AdminUser from "@/components/admin/user/user_overview.vue";
import AdminProject from "@/components/admin/project/project_overview.vue";
import AdminProjectMember from "@/components/admin/project/project_member_overview.vue";
import AdminQuota from "@/components/admin/quota/quota_overview.vue";
import AdminHost from "@/components/admin/host/host_overview.vue";
import AdminVmType from "@/components/admin/vm_type/vm_type_overview.vue";
import AdminErrorLog from "@/components/admin/error_log/error_log_overview.vue";
import AdminAuditLog from "@/components/admin/audit_log/audit_log_overview.vue";
import StorageImage from "@/components/storage/image/image_overview.vue";
import StorageBackup from "@/components/storage/backup/backup_overview.vue";
import StorageVolume from "@/components/storage/volume/volume_overview.vue";
import NetworkNetwork from "@/components/network/network/network_overview.vue";
import NetworkFloatingIp from "@/components/network/floating_ip/floating_ip_overview.vue";
import SecuritySecret from "@/components/security/secret/secret_overview.vue";
import SecurityPublicKey from "@/components/security/public_key/public_key_overview.vue";
import WorkloadVirtualMachine from "@/components/workload/virtual_machine/virtual_machine_overview.vue";
import WorkloadTask from "@/components/workload/task/task_overview.vue";
import WorkloadNetworkFilter from "@/components/workload/network_filter/network_filter_overview.vue";
import {
    endSession,
    getAuthContext,
    getIsAdminFromJwt,
    getProjectIdFromJwt,
    refreshSession,
    SESSION_ENDED_EVENT,
} from "@/auth_context";

// Import all CSS styles for the application
import "@/styles/base.css";
import "@/styles/other.css";
import "@/styles/card.css";
import "@/styles/modal.css";
import "@/styles/dropdown.css";
import "@/styles/button.css";
import "@/styles/table.css";
import "@/styles/tab.css";
import "@/styles/devider.css";
import "@/styles/primevue_overrides.css";

// Reactive reference to track the current active view/component
// Defaults to "Overview" when the application loads
const currentView = ref("Overview");
const currentId = ref<string | null>(null);
const isLoggedIn = ref<boolean>(!!localStorage.getItem("ainari_authContext"));
const username = ref<string | null>(localStorage.getItem("username"));
const isAdmin = ref<boolean>(getAuthContext().is_admin === "true");
// project, for which the user is logged in, shown in the sidebar
const projectId = ref<string | null>(
    getProjectIdFromJwt(getAuthContext().token),
);
const tokenExpireError = ref<string>("");
const showProjectSwitch = ref<boolean>(false);
const showPassphraseChange = ref<boolean>(false);
// changed with each project-switch to remount the current view
const viewKey = ref<number>(0);
var sessionInterval: number | undefined;
// true, while the timer refreshes the token, so it is not refreshed twice
var refreshing = false;
// the access-token is refreshed and the session ended this time in seconds before they expire
const REFRESH_MARGIN = 30;

// Object containing all the available view components
// These will be dynamically rendered based on the currentView value
const components = {
    Overview,
    AdminUser,
    AdminProject,
    AdminProjectMember,
    AdminQuota,
    AdminHost,
    AdminVmType,
    AdminErrorLog,
    AdminAuditLog,
    StorageImage,
    StorageVolume,
    StorageBackup,
    NetworkNetwork,
    NetworkFloatingIp,
    SecuritySecret,
    SecurityPublicKey,
    WorkloadVirtualMachine,
    WorkloadTask,
    WorkloadNetworkFilter,
};

// URLs for the accept and cancel icons used throughout the application
// These are imported as module URLs and converted to absolute URLs
const acceptIcon = new URL("./assets/accept.svg", import.meta.url).href;
const cancelIcon = new URL("./assets/close.svg", import.meta.url).href;

// Provide the icons to all child components via Vue's provide/inject system
// This makes the icons available throughout the component tree without prop drilling
provide("icons", { acceptIcon, cancelIcon });

/**
 * Handles successful login by updating the application state
 * @param newToken - The new authentication token received from the login process
 * @param user - The username of the logged-in user
 * @param is_admin - True, if the user is an admin
 */
function handleLoginSuccess(
    newToken: string,
    user: string,
    is_admin: string,
    expire_timestamp: number,
) {
    // Store the username in localStorage for persistence across page reloads
    localStorage.setItem("username", user);
    isLoggedIn.value = true;
    username.value = user;
    isAdmin.value = is_admin === "true";
    projectId.value = getProjectIdFromJwt(newToken);
    tokenExpireError.value = "";

    // the access-token is refreshed before it expires, as long as the session lasts
    startSessionWatcher();
}

/**
 * Handles a successful switch into another project
 *
 * The modal has already replaced the token in the auth-context, so all following requests are
 * done within the new project. Only the state, which is derived from the token, is updated here.
 *
 * @param newToken - The new token for the selected project
 */
function handleProjectSwitch(newToken: string) {
    showProjectSwitch.value = false;
    isAdmin.value = getIsAdminFromJwt(newToken) === "true";
    projectId.value = getProjectIdFromJwt(newToken);

    // a detail-view shows a resource of the old project, which is not accessible anymore
    if (currentId.value !== null) {
        currentView.value = "Overview";
        currentId.value = null;
    }

    // remount the current view, so it loads the resources of the new project
    viewKey.value++;
}

/**
 * Handles user logout by ending the session at miko and clearing the authentication state
 * This removes all user-related data from localStorage and updates the reactive state
 */
async function handleLogout() {
    stopSessionWatcher();
    await endSession();
    clearLoginState();
}

/**
 * Clears the authentication state after the session has ended, like after a failed refresh or
 * at the end of the maximal lifetime of the session
 *
 * @param message - Reason, which is shown to the user
 */
function handleSessionEnded(message: string) {
    stopSessionWatcher();
    localStorage.removeItem("ainari_authContext");
    tokenExpireError.value = message;
    clearLoginState();
}

/**
 * Removes the username from localStorage and updates the reactive state to reflect the
 * logged-out status
 */
function clearLoginState() {
    localStorage.removeItem("username");
    isLoggedIn.value = false;
    username.value = null;
}

/** Ends the session after a failed refresh of a request, which was rejected with 401. */
function onSessionEnded() {
    if (isLoggedIn.value) {
        handleSessionEnded("Session ended. Please login again.");
    }
}

function stopSessionWatcher() {
    if (sessionInterval) {
        clearInterval(sessionInterval);
        sessionInterval = undefined;
    }
}

/**
 * Starts the timer, which refreshes the access-token 30 seconds before it expires. The session
 * ends, if the refresh fails or the session reaches its maximal lifetime, then the user has to
 * login again.
 */
function startSessionWatcher() {
    stopSessionWatcher();

    sessionInterval = window.setInterval(async () => {
        const authContext = getAuthContext();
        if (refreshing || authContext.token === null) {
            return;
        }
        const nowUnix = Math.floor(Date.now() / 1000);

        // the access-tokens don't live longer than the session, so it can't be extended
        if (
            authContext.session_expires !== null &&
            nowUnix >= authContext.session_expires - REFRESH_MARGIN
        ) {
            handleSessionEnded("Session reached its maximal lifetime. Please login again.");
            return;
        }

        if (
            authContext.expire_timestamp !== null &&
            nowUnix >= authContext.expire_timestamp - REFRESH_MARGIN
        ) {
            refreshing = true;
            try {
                const token = await refreshSession(authContext.token);
                isAdmin.value = getIsAdminFromJwt(token) === "true";
                projectId.value = getProjectIdFromJwt(token);
            } catch {
                handleSessionEnded("Session ended. Please login again.");
            } finally {
                refreshing = false;
            }
        }
    }, 2000); // check the token every 2 seconds
}

onMounted(() => {
    window.addEventListener(SESSION_ENDED_EVENT, onSessionEnded);

    if (isLoggedIn.value) {
        // In case there is no refresh-token, like for a login of an older version, the session
        // can't be refreshed, so the user has to login again.
        if (getAuthContext().refresh_token === null) {
            handleSessionEnded("Please login again.");
            return;
        }

        startSessionWatcher();
    }
});

onUnmounted(() => {
    window.removeEventListener(SESSION_ENDED_EVENT, onSessionEnded);
    stopSessionWatcher();
});
</script>

<style scoped>
.app {
    display: flex;
    flex-direction: column;
    height: 100vh;
    position: relative;
    z-index: 0;
}

.background {
    /* night-sky: a cool shimmer at the top and the glow of a fox-fire at the bottom-right,
    which is the only warm light of the page */
    background:
        radial-gradient(
            ellipse 70% 55% at 100% 100%,
            rgb(from var(--color-highlight) r g b / 0.1) 0%,
            transparent 70%
        ),
        radial-gradient(
            ellipse 60% 50% at 20% 0%,
            rgba(90, 130, 180, 0.08) 0%,
            transparent 70%
        ),
        var(--color-background);
    /* background-picture
    background: url("./src/assets/background.jpg") no-repeat
        center center fixed; */
    position: fixed;
    inset: 0;
    z-index: -2;
    top: 0;
    left: 0;
    width: 100vw;
    height: 100vh; /* THIS is the important part */
}

/* the HUD-grid fades out to the top-left, so it seems to lie on the floor below the glow */
.background::before {
    content: "";
    position: absolute;
    inset: 0;
    background: var(--hud-grid);
    mask-image: radial-gradient(
        ellipse 90% 90% at 100% 100%,
        #000 0%,
        transparent 100%
    );
}

.overlay {
    position: fixed;
    inset: 0;
    /* blur-effect
    backdrop-filter: blur(20px);
    background-color: rgba(59, 63, 66, 0.5); */
    /* vignette, which darkens the edges of the screen */
    background: radial-gradient(
        ellipse at center,
        transparent 50%,
        var(--color-vignette) 100%
    );
    pointer-events: none;
    z-index: -1;
}

.main {
    flex: 1;
    display: flex;
    overflow: hidden;
}

.content {
    flex: 1;
    padding: 1rem 1.5rem 1rem 1rem;
    overflow-y: auto;
}

.logo-icon {
    height: auto;
    filter: invert(1);
    position: absolute;
    opacity: 0.07;
}

.top-left {
    width: 50vw;

    top: 0;
    left: 0;
}
</style>
