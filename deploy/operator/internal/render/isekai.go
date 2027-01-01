// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

package render

import (
	"sigs.k8s.io/controller-runtime/pkg/client"
)

// isekai backs up and restores virtual machines and whole projects. It stores no data itself, the
// backups are stored on the onsen of backupStorage, which is rendered together with onsen.
func (r *renderer) isekai() ([]client.Object, error) {
	spec := &r.Spec.Isekai
	config, err := r.execute("isekai.toml", r)
	if err != nil {
		return nil, err
	}

	return r.backendObjects(backend{
		name:       "isekai",
		replicas:   spec.Replicas,
		image:      spec.Image,
		pullPolicy: spec.ImagePullPolicy,
		rustLog:    r.rustLog("debug"),
		probePort:  portsOf("isekai").Internal,
		// the users create and restore their backups over the external api
		externalAPI: true,
		domain:      spec.Domain,
		config:      configMap("isekai-config", map[string]string{"isekai.toml": config}),
	})
}
