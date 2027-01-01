// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

package render

import (
	"sigs.k8s.io/controller-runtime/pkg/client"
)

// omamori stores the secrets of the users.
func (r *renderer) omamori() ([]client.Object, error) {
	spec := &r.Spec.Omamori
	config, err := r.execute("omamori.toml", r)
	if err != nil {
		return nil, err
	}

	return r.backendObjects(backend{
		name:        "omamori",
		replicas:    spec.Replicas,
		image:       spec.Image,
		pullPolicy:  spec.ImagePullPolicy,
		rustLog:     r.rustLog("debug"),
		probePort:   portsOf("omamori").Internal,
		externalAPI: true,
		domain:      spec.Domain,
		// the config contains the key, with which omamori encrypts the stored secrets
		config: secret("omamori-config", map[string]string{"omamori.toml": config}),
	})
}
