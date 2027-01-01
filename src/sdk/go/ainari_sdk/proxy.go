// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

package ainari_sdk

import (
	"fmt"
)

// The proxies are stored in the torii at the edge, whose api is only reachable within the
// cluster, so they are read over the hanami. They are created and deleted by the hanami together
// with the virtual machines.

func GetProxy(context AccessContext, proxyId string) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/proxy/%s", proxyId)
	vars := map[string]interface{}{}
	return SendGet(context, context.HanamiAddress, path, vars)
}

func ListProxy(context AccessContext) (map[string]interface{}, error) {
	path := "v1alpha/proxy"
	vars := map[string]interface{}{}
	return SendGet(context, context.HanamiAddress, path, vars)
}
