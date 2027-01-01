// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

package render

import (
	corev1 "k8s.io/api/core/v1"
	"sigs.k8s.io/controller-runtime/pkg/client"

	"github.com/kitsudaiki/ainari/deploy/operator/internal/secrets"
)

// hanami handles the virtual machines and their networks.
func (r *renderer) hanami() ([]client.Object, error) {
	spec := &r.Spec.Hanami
	config, err := r.execute("hanami.toml", r)
	if err != nil {
		return nil, err
	}

	env := []corev1.EnvVar{
		envSecret("SAKURA_REGISTRATION_KEY", secrets.SakuraRegistrationKey),
		// signs the membership-grants of the MLS-groups of the networks
		envSecret("MLS_GRANT_SIGNING_KEY", secrets.MLSGrantSigningKey),
	}

	return r.backendObjects(backend{
		name:        "hanami",
		replicas:    spec.Replicas,
		image:       spec.Image,
		pullPolicy:  spec.ImagePullPolicy,
		rustLog:     r.rustLog("debug"),
		probePort:   portsOf("hanami").Public,
		externalAPI: true,
		domain:      spec.Domain,
		config:      configMap("hanami-config", map[string]string{"hanami.toml": config}),
		env:         env,
	})
}
