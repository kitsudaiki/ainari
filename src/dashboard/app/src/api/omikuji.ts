// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

// Endpoints of the omikuji, mirroring `src/binaries/omikuji/src/api/routes/v1alpha.rs`. Only the
// admin-endpoints are used, because the entries are only added by the other components.

import { omikujiClient } from "./client";
import type { AuditLogResp, ErrorLogResp } from "./types";

//=============================================================================
// error-log
//=============================================================================

/** `GET /v1alpha/error_log/admin` - the newest 100 entries, the newest first. */
export async function listErrorLogs(): Promise<ErrorLogResp[]> {
    const resp = await omikujiClient().get("/v1alpha/error_log/admin");
    return resp.data.entries;
}

/** `GET /v1alpha/error_log/{error_log_uuid}/admin` */
export async function getErrorLog(uuid: string): Promise<ErrorLogResp> {
    const resp = await omikujiClient().get(`/v1alpha/error_log/${uuid}/admin`);
    return resp.data;
}

//=============================================================================
// audit-log
//=============================================================================

/** `GET /v1alpha/audit_log/admin` - the newest 100 entries, the newest first. */
export async function listAuditLogs(): Promise<AuditLogResp[]> {
    const resp = await omikujiClient().get("/v1alpha/audit_log/admin");
    return resp.data.entries;
}

/** `GET /v1alpha/audit_log/{audit_log_uuid}/admin` */
export async function getAuditLog(uuid: string): Promise<AuditLogResp> {
    const resp = await omikujiClient().get(`/v1alpha/audit_log/${uuid}/admin`);
    return resp.data;
}
