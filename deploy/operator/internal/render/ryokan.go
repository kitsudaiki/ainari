// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

package render

import (
	corev1 "k8s.io/api/core/v1"
	"sigs.k8s.io/controller-runtime/pkg/client"

	"github.com/kitsudaiki/ainari/deploy/operator/internal/secrets"
)

// ryokan handles the images of the virtual machines, which are stored by onsen. It runs as
// statefulset, so every pod has a fixed name, which the onsen-pods reach it over.
func (r *renderer) ryokan() ([]client.Object, error) {
	spec := &r.Spec.Ryokan
	config, err := r.execute("ryokan.toml", r)
	if err != nil {
		return nil, err
	}

	b := backend{
		name:        "ryokan",
		replicas:    spec.Replicas,
		image:       spec.Image,
		pullPolicy:  spec.ImagePullPolicy,
		rustLog:     r.rustLog("debug,h2=info"),
		probePort:   portsOf("ryokan").Internal,
		externalAPI: true,
		domain:      spec.Domain,
		statefulSet: true,
		config:      configMap("ryokan-config", map[string]string{"ryokan.toml": config}),
		env: []corev1.EnvVar{
			envSecret("ONSEN_REGISTRATION_KEY", secrets.OnsenRegistrationKey),
		},
		securityContext: &corev1.SecurityContext{
			SeccompProfile: &corev1.SeccompProfile{Type: corev1.SeccompProfileTypeRuntimeDefault},
		},
	}

	objects, err := r.backendObjects(b)
	if err != nil {
		return nil, err
	}
	return append(objects, headlessService("ryokan", "ryokan")), nil
}
