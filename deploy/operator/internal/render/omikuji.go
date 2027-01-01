// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

package render

import (
	"sigs.k8s.io/controller-runtime/pkg/client"
)

// omikuji collects the error-messages and audit-logs of all components.
func (r *renderer) omikuji() ([]client.Object, error) {
	spec := &r.Spec.Omikuji
	config, err := r.execute("omikuji.toml", r)
	if err != nil {
		return nil, err
	}

	return r.backendObjects(backend{
		name:       "omikuji",
		replicas:   spec.Replicas,
		image:      spec.Image,
		pullPolicy: spec.ImagePullPolicy,
		rustLog:    r.rustLog("debug"),
		probePort:  portsOf("omikuji").Internal,
		// the admins read the logs over the external api
		externalAPI: true,
		domain:      spec.Domain,
		config:      configMap("omikuji-config", map[string]string{"omikuji.toml": config}),
	})
}
