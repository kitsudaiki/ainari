// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

package render

import (
	corev1 "k8s.io/api/core/v1"
	"sigs.k8s.io/controller-runtime/pkg/client"

	"github.com/kitsudaiki/ainari/deploy/operator/internal/secrets"
)

// miko handles the users, their tokens and the endpoints of the other components.
func (r *renderer) miko() ([]client.Object, error) {
	spec := &r.Spec.Miko
	config, err := r.execute("miko.toml", r)
	if err != nil {
		return nil, err
	}

	return r.backendObjects(backend{
		name:        "miko",
		replicas:    spec.Replicas,
		image:       spec.Image,
		pullPolicy:  spec.ImagePullPolicy,
		rustLog:     r.rustLog("debug"),
		probePort:   portsOf("miko").Internal,
		externalAPI: true,
		domain:      spec.Domain,
		config:      configMap("miko-config", map[string]string{"miko.toml": config}),
		env: []corev1.EnvVar{
			envValue("AINARI_ADMIN_ID", spec.Admin.ID),
			envValue("AINARI_ADMIN_NAME", spec.Admin.Name),
			envSecret("AINARI_ADMIN_PASSPHRASE", secrets.MikoAdminPassphrase),
		},
		volumes: []corev1.Volume{secretVolume("token-signing-key", secrets.MikoTokenSigningKey.Secret)},
		volumeMounts: []corev1.VolumeMount{
			fileMount("token-signing-key", "/etc/ainari/token_signing_key.pem", secrets.MikoTokenSigningKey.Key),
		},
	})
}
