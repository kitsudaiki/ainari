// SPDX-FileCopyrightText: 2024 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

package ainari_sdk

import (
	"fmt"
)

func GetHost(context AccessContext, hostId string) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/host/%s/admin", hostId)
	vars := map[string]interface{}{}
	return SendGet(context, context.HanamiAddress, path, vars)
}

func ListHost(context AccessContext) (map[string]interface{}, error) {
	path := "v1alpha/host/admin"
	vars := map[string]interface{}{}
	return SendGet(context, context.HanamiAddress, path, vars)
}

func DeleteHost(context AccessContext, hostId string) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/host/%s/admin", hostId)
	vars := map[string]interface{}{}
	return SendDelete(context, context.HanamiAddress, path, vars)
}

// GetOnsenHost returns information of a specific onsen-host, which stores images and snapshots.
// SetHostIsolation sets, if a sakura-host is isolated, so it is only used by the virtual machines
// of a single project. This is only possible, while no virtual machine runs on the host.
func SetHostIsolation(context AccessContext, hostId string, isHostIsolated bool) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/host/%s/isolation/admin", hostId)
	jsonBody := map[string]interface{}{
		"is_host_isolated": isHostIsolated,
	}
	return SendPut(context, context.HanamiAddress, path, jsonBody)
}

func GetOnsenHost(context AccessContext, hostId string) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/host/%s/admin", hostId)
	vars := map[string]interface{}{}
	return SendGet(context, context.RyokanAddress, path, vars)
}

func ListOnsenHost(context AccessContext) (map[string]interface{}, error) {
	path := "v1alpha/host/admin"
	vars := map[string]interface{}{}
	return SendGet(context, context.RyokanAddress, path, vars)
}

// SetOnsenHostBackupTarget sets, if an onsen-host is a backup-target, which only stores the
// backups of isekai and never normal images or snapshots. A host can only be marked, while no
// images or snapshots are stored on it, and only be unmarked, while no backups are stored on it.
func SetOnsenHostBackupTarget(context AccessContext, hostId string, isBackupTarget bool) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/host/%s/backup_target/admin", hostId)
	jsonBody := map[string]interface{}{
		"is_backup_target": isBackupTarget,
	}
	return SendPut(context, context.RyokanAddress, path, jsonBody)
}

func DeleteOnsenHost(context AccessContext, hostId string) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/host/%s/admin", hostId)
	vars := map[string]interface{}{}
	return SendDelete(context, context.RyokanAddress, path, vars)
}
