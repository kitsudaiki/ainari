// SPDX-FileCopyrightText: 2023 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

package ainari_sdk

import (
	"fmt"
)

func CreateProject(context AccessContext, projectId, projectName string) (map[string]interface{}, error) {
	path := "v1alpha/project/admin"
	jsonBody := map[string]interface{}{
		"id":   projectId,
		"name": projectName,
	}
	return SendPost(context, context.MikoAddress, path, jsonBody)
}

func GetProject(context AccessContext, projectId string) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/project/%s/admin", projectId)
	vars := map[string]interface{}{}
	return SendGet(context, context.MikoAddress, path, vars)
}

func ListProject(context AccessContext) (map[string]interface{}, error) {
	path := "v1alpha/project/admin"
	vars := map[string]interface{}{}
	return SendGet(context, context.MikoAddress, path, vars)
}

func DeleteProject(context AccessContext, projectId string) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/project/%s/admin", projectId)
	vars := map[string]interface{}{}
	return SendDelete(context, context.MikoAddress, path, vars)
}

// LockProject locks a project manually, for example for a maintenance, so its resources can only
// be read. A project, which is locked by a running backup or restore, is rejected with a conflict.
func LockProject(context AccessContext, projectId, reason string) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/project/%s/lock/admin", projectId)
	jsonBody := map[string]interface{}{
		"reason": reason,
	}
	return SendPost(context, context.MikoAddress, path, jsonBody)
}

// UnlockProject removes the lock of a project, also the one of a backup or restore, for example
// after a failed restore.
func UnlockProject(context AccessContext, projectId string) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/project/%s/lock/admin", projectId)
	vars := map[string]interface{}{}
	return SendDelete(context, context.MikoAddress, path, vars)
}

// ListUsersInProject returns all users of the project of the current access-context, together
// with the role of each user within this project.
func ListUsersInProject(context AccessContext) (map[string]interface{}, error) {
	path := "v1alpha/project/users"
	vars := map[string]interface{}{}
	return SendGet(context, context.MikoAddress, path, vars)
}

// ListUsersInProjectAdmin returns all users of the given project, together with the role of
// each user within this project.
func ListUsersInProjectAdmin(context AccessContext, projectId string) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/project/%s/users/admin", projectId)
	vars := map[string]interface{}{}
	return SendGet(context, context.MikoAddress, path, vars)
}

// AddUserToProject adds a user with the given role to a project.
// Valid roles are "admin", "member" and "observer".
func AddUserToProject(context AccessContext, projectId, userId, projectRole string) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/project/%s/add_user/admin", projectId)
	jsonBody := map[string]interface{}{
		"user_id":      userId,
		"project_role": projectRole,
	}
	return SendPost(context, context.MikoAddress, path, jsonBody)
}

// RemoveUserFromProject removes a user from a project.
func RemoveUserFromProject(context AccessContext, projectId, userId string) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/project/%s/remove_user/admin", projectId)
	jsonBody := map[string]interface{}{
		"user_id": userId,
	}
	return SendPost(context, context.MikoAddress, path, jsonBody)
}
