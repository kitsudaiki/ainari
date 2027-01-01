// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

package render

import (
	"sigs.k8s.io/controller-runtime/pkg/client"
)

// izakaya coordinates the MLS-groups of the gateways, which exchange the keys for the encryption
// of the networks.
func (r *renderer) izakaya() ([]client.Object, error) {
	spec := &r.Spec.Izakaya
	config, err := r.execute("izakaya.toml", r)
	if err != nil {
		return nil, err
	}

	return r.backendObjects(backend{
		name:       "izakaya",
		replicas:   spec.Replicas,
		image:      spec.Image,
		pullPolicy: spec.ImagePullPolicy,
		rustLog:    r.rustLog("debug"),
		probePort:  portsOf("izakaya").Internal,
		domain:     spec.Domain,
		config:     configMap("izakaya-config", map[string]string{"izakaya.toml": config}),
	})
}
