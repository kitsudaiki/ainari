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

import axios from "axios";
import { getConfig } from "./config";
import type { UserTokenResp } from "./api/types";

/**
 * Event, which is dispatched on the window, when the session can't be refreshed anymore, so the
 * user has to login again.
 */
export const SESSION_ENDED_EVENT = "ainari-session-ended";

/** Name of the lock, which serializes the refreshes of all tabs of the browser */
const REFRESH_LOCK = "ainari-token-refresh";

/**
 * Interface representing the authentication context
 * containing various service addresses and the auth token
 *
 * @property {string | null} token - Current access-token
 * @property {string | null} refresh_token - Refresh-token of the session, which is replaced with every refresh
 * @property {number | null} expire_timestamp - Unix timestamp when the access-token expires
 * @property {number | null} session_expires - Unix timestamp when the session ends and a new login is required
 * @property {string | null} is_admin - "true" if the user is admin, otherwise "false". This is a string instead of a boolean to not depend on one single bit for the check.
 * @property {string | null} miko_address - Address for the Miko service
 * @property {string | null} hanami_address - Address for the Hanami service
 * @property {string | null} ryokan_address - Address for the Ryokan service
 * @property {string | null} torii_address - Full address for the Torii service (including port)
 * @property {string | null} omamori_address - Address for the Omamori service
 * @property {string | null} omikuji_address - Address for the Omikuji service, null if it is not deployed
 * @property {string | null} isekai_address - Address for the Isekai service, null if it is not deployed
 */
export interface AuthContext {
    token: string | null;
    refresh_token: string | null;
    expire_timestamp: number | null;
    session_expires: number | null;
    is_admin: string | null;
    miko_address: string | null;
    hanami_address: string | null;
    ryokan_address: string | null;
    torii_address: string | null;
    omamori_address: string | null;
    omikuji_address: string | null;
    isekai_address: string | null;
}

/**
 * Extracts the admin status from a JWT token
 *
 * @param {string} token - The JWT token to parse
 *
 * @returns {string | null} "true" if the user is admin, "false" otherwise, or null if parsing fails
 *
 * @description
 * This function parses the JWT token to extract the is_admin field from the payload.
 * The JWT is split into its components, and the payload is base64 decoded and parsed.
 * If any step fails, it returns "false" as a fallback.
 */
export function getIsAdminFromJwt(token: string): string | null {
    try {
        // JWT format: header.payload.signature
        const payloadBase64 = token.split(".")[1];
        if (!payloadBase64) return "false";

        // Convert Base64URL to standard Base64 by replacing URL-safe characters
        const payloadJson = atob(
            payloadBase64.replace(/-/g, "+").replace(/_/g, "/"),
        );

        const payload = JSON.parse(payloadJson);
        return payload.is_admin ?? "false";
    } catch {
        return "false";
    }
}

/**
 * Extracts the project, for which a JWT token was created
 *
 * @param {string | null} token - The JWT token to parse
 *
 * @returns {string | null} The ID of the project, or null if parsing fails
 */
export function getProjectIdFromJwt(token: string | null): string | null {
    try {
        const payloadBase64 = token?.split(".")[1];
        if (!payloadBase64) return null;

        const payloadJson = atob(
            payloadBase64.replace(/-/g, "+").replace(/_/g, "/"),
        );

        const payload = JSON.parse(payloadJson);
        return payload.project_id ?? null;
    } catch {
        return null;
    }
}

/**
 * Extracts the expiration timestamp from a JWT token
 *
 * @param {string} token - The JWT token to parse
 *
 * @returns {number | null} The expiration timestamp in seconds, or null if parsing fails
 *
 * @description
 * This function parses the JWT token to extract the exp field (expiration time)
 * from the payload. The expiration time is typically in seconds since Unix epoch.
 * If any step fails, it returns 0 as a fallback.
 */
export function getExpireTimesamp(token: string): number | null {
    try {
        // JWT format: header.payload.signature
        const payloadBase64 = token.split(".")[1];
        if (!payloadBase64) return 0;

        // Convert Base64URL to standard Base64 by replacing URL-safe characters
        const payloadJson = atob(
            payloadBase64.replace(/-/g, "+").replace(/_/g, "/"),
        );

        const payload = JSON.parse(payloadJson);
        return payload.exp ?? 0;
    } catch {
        return 0;
    }
}

/**
 * Takes over new tokens of a login or a refresh into an auth-context
 *
 * @param {AuthContext} authContext - The auth-context, which gets the new tokens
 * @param {UserTokenResp} tokens - The response of miko with the new tokens
 */
function applyTokens(authContext: AuthContext, tokens: UserTokenResp) {
    authContext.token = tokens.access_token;
    authContext.refresh_token = tokens.refresh_token ?? null;
    authContext.expire_timestamp = getExpireTimesamp(tokens.access_token);
    authContext.session_expires =
        tokens.session_expires !== undefined
            ? Math.floor(Date.now() / 1000) + tokens.session_expires
            : null;
    authContext.is_admin = getIsAdminFromJwt(tokens.access_token);
}

/**
 * Sets the authentication context in localStorage after a login
 * This function fetches service endpoints and stores them along with the tokens of the session
 *
 * @param {UserTokenResp} tokens - The response of the login with the access- and refresh-token
 *
 * @description
 * This function creates an Axios instance to fetch service endpoints from the API.
 * It extracts admin status and expiration time from the JWT token, then stores
 * all this information in the browser's localStorage under the key "ainari_authContext".
 */
export async function createAuthContext(tokens: UserTokenResp) {
    const { apiUrl } = getConfig();
    const miko_api = axios.create({
        baseURL: apiUrl,
        headers: { Authorization: `Bearer ${tokens.access_token}` },
    });

    // Fetch the service endpoints from the API
    const endpoint_resp = await miko_api.get("/v1alpha/endpoints");

    // Initialize the auth context with the tokens and the fetched service addresses
    const authContext: AuthContext = {
        token: null,
        refresh_token: null,
        expire_timestamp: null,
        session_expires: null,
        is_admin: null,
        miko_address: apiUrl, // Get Miko address from environment
        hanami_address: endpoint_resp.data.hanami.public_address,
        ryokan_address: endpoint_resp.data.ryokan.public_address,
        torii_address: endpoint_resp.data.torii.public_address,
        omamori_address: endpoint_resp.data.omamori.public_address,
        // omikuji is optional, so a deployment without it has no or an empty endpoint for it
        omikuji_address: endpoint_resp.data.omikuji?.public_address || null,
        // isekai is optional as well, like omikuji
        isekai_address: endpoint_resp.data.isekai?.public_address || null,
    };
    applyTokens(authContext, tokens);

    // Store the complete auth context in localStorage as a JSON string
    localStorage.setItem("ainari_authContext", JSON.stringify(authContext));
}

/**
 * Refreshes the access-token of the session with the refresh-grant and stores the new tokens
 *
 * The refreshes of all tabs of the browser are serialized, because a refresh-token, which is used
 * twice, makes miko end the whole session. If the token was already replaced in the meantime, by
 * another tab or another request, it is not refreshed again.
 *
 * @param {string | null} rejectedToken - The access-token, which should be replaced, or null to
 *        refresh in any case
 * @param {string} projectId - Project, into which the session switches. Without it, the session
 *        stays in its current project.
 *
 * @returns {Promise<string>} The current access-token
 *
 * @throws If the session has no refresh-token or miko refused the refresh, like at the end of the
 *         maximal lifetime of the session
 */
export async function refreshSession(
    rejectedToken: string | null,
    projectId?: string,
): Promise<string> {
    const refresh = async (): Promise<string> => {
        const authContext = getAuthContext();
        if (!authContext.refresh_token || !authContext.miko_address) {
            throw new Error("The session has no refresh-token, a new login is required");
        }
        if (
            projectId === undefined &&
            rejectedToken !== null &&
            authContext.token !== null &&
            authContext.token !== rejectedToken
        ) {
            return authContext.token;
        }

        const params = new URLSearchParams();
        params.append("grant_type", "refresh_token");
        params.append("token_format", "jwt");
        params.append("refresh_token", authContext.refresh_token);
        if (projectId !== undefined) {
            params.append("project_id", projectId);
        }
        const resp = await axios.post<UserTokenResp>(
            `${authContext.miko_address}/v1alpha/token`,
            params,
            { headers: { "Content-Type": "application/x-www-form-urlencoded" } },
        );

        applyTokens(authContext, resp.data);
        localStorage.setItem("ainari_authContext", JSON.stringify(authContext));
        return resp.data.access_token;
    };

    // the Web Locks API serializes the refreshes of all tabs, without it only the refreshes of
    // this tab are serialized
    if (navigator.locks) {
        return navigator.locks.request(REFRESH_LOCK, refresh);
    }
    return refresh();
}

/**
 * Ends the session at miko and removes it from localStorage
 *
 * Errors of miko are ignored, because the session ends at its maximal lifetime anyway, and the
 * local state is removed in any case.
 */
export async function endSession() {
    const authContext = getAuthContext();
    localStorage.removeItem("ainari_authContext");
    if (!authContext.refresh_token || !authContext.miko_address) {
        return;
    }
    try {
        await axios.delete(`${authContext.miko_address}/v1alpha/token`, {
            data: { refresh_token: authContext.refresh_token },
        });
    } catch {
        // the session is already ended or miko is not reachable
    }
}

/**
 * Retrieves the authentication context from localStorage
 *
 * @returns {AuthContext} The authentication context object with all service addresses and token
 *          Returns null values for all properties if nothing is stored
 *
 * @description
 * This function retrieves the stored authentication context from localStorage.
 * If no data is found, it returns an AuthContext object with all properties set to null.
 * If data is found, it parses the JSON and merges it with a default AuthContext object.
 */
export function getAuthContext(): AuthContext {
    const stored = localStorage.getItem("ainari_authContext");

    // Initialize with default null values and merge with stored values if they exist
    const authContext: AuthContext = {
        token: null,
        refresh_token: null,
        expire_timestamp: null,
        session_expires: null,
        is_admin: null,
        miko_address: null,
        hanami_address: null,
        ryokan_address: null,
        torii_address: null,
        omamori_address: null,
        omikuji_address: null,
        isekai_address: null,
        ...(stored ? JSON.parse(stored) : {}), // Spread the parsed stored values
    };

    return authContext;
}
