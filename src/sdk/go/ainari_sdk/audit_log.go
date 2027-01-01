// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

package ainari_sdk

import (
	"fmt"
)

// GetAuditLog returns a single entry of the audit-log of omikuji. Only admins are allowed to
// read it.
func GetAuditLog(context AccessContext, entryId string) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/audit_log/%s/admin", entryId)
	vars := map[string]interface{}{}
	return SendGet(context, context.OmikujiAddress, path, vars)
}

// ListAuditLog returns the entries of the audit-log of omikuji, sorted by their creation-time
// with the newest first. Only admins are allowed to read it.
func ListAuditLog(context AccessContext, filter LogListFilter) (map[string]interface{}, error) {
	path := "v1alpha/audit_log/admin"
	return SendGet(context, context.OmikujiAddress, path, filter.vars())
}
