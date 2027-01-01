// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

import axios, { AxiosInstance, InternalAxiosRequestConfig } from "axios";

import { getAuthContext, refreshSession, SESSION_ENDED_EVENT } from "@/auth_context";

/** Requests, which were already repeated with a refreshed token, so they are not repeated again */
const repeatedRequests = new WeakSet<InternalAxiosRequestConfig>();

/**
 * Creates an axios-instance for the given base-address with the token of the
 * current auth-context already attached.
 *
 * A request, which is rejected with 401, like after a change of the role of the user, is repeated
 * once with a refreshed token. If the refresh fails, the session has ended and the
 * `SESSION_ENDED_EVENT` is dispatched, so the user has to login again.
 *
 * @param baseURL - Base-address of the component to talk to
 *
 * @returns Pre-configured axios-instance
 */
function createClient(baseURL: string | null): AxiosInstance {
    const token = getAuthContext().token;
    const client = axios.create({
        baseURL: baseURL ?? undefined,
        headers: { Authorization: `Bearer ${token}` },
    });

    client.interceptors.response.use(undefined, async (error) => {
        const config: InternalAxiosRequestConfig | undefined = error?.config;
        if (
            !axios.isAxiosError(error) ||
            error.response?.status !== 401 ||
            config === undefined ||
            repeatedRequests.has(config)
        ) {
            return Promise.reject(error);
        }
        repeatedRequests.add(config);

        let newToken: string;
        try {
            newToken = await refreshSession(token);
        } catch {
            window.dispatchEvent(new Event(SESSION_ENDED_EVENT));
            return Promise.reject(error);
        }
        config.headers.Authorization = `Bearer ${newToken}`;
        return client.request(config);
    });

    return client;
}

/** Client for the miko, which handles authentication, users, projects and quotas. */
export function mikoClient(): AxiosInstance {
    return createClient(getAuthContext().miko_address);
}

/** Client for the hanami, which handles virtual-machines, networks and floating-ips. */
export function hanamiClient(): AxiosInstance {
    return createClient(getAuthContext().hanami_address);
}

/** Client for the ryokan, which handles images. */
export function ryokanClient(): AxiosInstance {
    return createClient(getAuthContext().ryokan_address);
}

/** Client for the omamori, which handles secrets and public-keys. */
export function omamoriClient(): AxiosInstance {
    return createClient(getAuthContext().omamori_address);
}

/** Client for the omikuji, which collects the error- and audit-logs of all components. */
export function omikujiClient(): AxiosInstance {
    return createClient(getAuthContext().omikuji_address);
}

/** Client for the isekai, which backs up and restores virtual-machines and projects. */
export function isekaiClient(): AxiosInstance {
    return createClient(getAuthContext().isekai_address);
}

/** True, if isekai is deployed, so the backups can be used. */
export function hasIsekai(): boolean {
    return !!getAuthContext().isekai_address;
}

/**
 * Creates a client for the sakura of a single virtual-machine. The sakura is not
 * reachable directly, but only through a proxy of the torii, which has its own
 * address for every virtual-machine.
 *
 * @param toriiAddress - Address of the proxy of the virtual-machine. It is
 *                       provided as `torii_address` by the get-endpoint and as
 *                       `proxy_address` by the list-endpoint of the virtual-machines.
 *
 * @returns Pre-configured axios-instance
 */
export function sakuraClient(toriiAddress: string): AxiosInstance {
    return createClient(toriiAddress);
}
