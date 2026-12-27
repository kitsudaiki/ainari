// Copyright 2022-2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
//
// Licensed under the Apache License, Version 2.0 (the "License")
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//    http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

package render

import (
	"fmt"

	appsv1 "k8s.io/api/apps/v1"
	corev1 "k8s.io/api/core/v1"
	metav1 "k8s.io/apimachinery/pkg/apis/meta/v1"
	"sigs.k8s.io/controller-runtime/pkg/client"

	"github.com/kitsudaiki/ainari/deploy/operator/internal/secrets"
)

// sakuraVolumeMountPath is the directory within the pod, below which neko mounts the NFS-exports
// of the onsen-hosts. It is the same in neko and sakura, because the mounts are propagated.
const sakuraVolumeMountPath = "/var/lib/ainari/sakura/volumes"

// nekoSocketDir is the directory of the unix-socket of neko, which is shared with sakura
const nekoSocketDir = "/run/ainari/neko"

// nekoSocketGID is the id of the group of the user 'ainari' of sakura, which may use the socket
const nekoSocketGID = "1000"

// sakura runs the virtual machines. Every pod is a sakura-host with a torii in front of it, which
// owns the TAP-devices of its virtual machines. Every pod is reached over its own name within
// the headless service 'sakura'.
func (r *renderer) sakura() ([]client.Object, error) {
	config, err := r.execute("sakura.toml", r)
	if err != nil {
		return nil, err
	}
	nginxConfig, err := r.apiNginxConfigMap("sakura")
	if err != nil {
		return nil, err
	}

	return []client.Object{
		configMap("sakura-config", map[string]string{"sakura.toml": config}),
		nginxConfig,
		headlessService("sakura", "sakura",
			servicePort("tls", internalTLSPort, internalTLSPort),
			servicePort("external-tls", externalTLSPort, externalTLSPort),
			servicePort("torii-tls", toriiTLSPort, toriiTLSPort),
		),
		r.certificate("sakura", r.Spec.Sakura.Domain, "*.sakura"),
		r.proxyCertificate(),
		r.sakuraStatefulSet(),
	}, nil
}

// sakuraStatefulSet returns the statefulset of the sakura-hosts.
func (r *renderer) sakuraStatefulSet() *appsv1.StatefulSet {
	spec := &r.Spec.Sakura
	privileged := true
	bidirectional := corev1.MountPropagationBidirectional
	hostToContainer := corev1.MountPropagationHostToContainer

	// The directories of the pod on the node are created by the kubelet as root, but sakura runs
	// as a normal user, so they are prepared for it first. The owner is set by name, so it fits
	// every variant of the image.
	rootUser := int64(0)
	prepareHostData := corev1.Container{
		Name:            "prepare-host-data",
		Image:           spec.Image,
		ImagePullPolicy: r.pullPolicy(spec.ImagePullPolicy),
		SecurityContext: &corev1.SecurityContext{RunAsUser: &rootUser},
		Command: []string{"/bin/sh", "-c",
			"mkdir -p /host-data/torii /host-data/sakura/virtual_machines && " +
				"chown ainari:ainari /host-data/sakura /host-data/sakura/virtual_machines"},
		Env:          []corev1.EnvVar{envPodName()},
		VolumeMounts: []corev1.VolumeMount{{Name: "host-data", MountPath: "/host-data", SubPathExpr: "$(POD_NAME)"}},
	}

	// the gateway in front of this sakura-host, which owns the TAP-devices of its virtual
	// machines
	torii := r.toriiContainer("/etc/ainari/templates/torii-vmm.toml")
	torii.Env = append(torii.Env, envPodName())
	if r.Spec.Torii.Underlay.EdgeAddress == "" {
		// the underlay is the pod-network, so the gateway at the edge is reached over its pod
		torii.Env = append(torii.Env,
			envValue("DEFAULT_GATEWAY_HOST", fmt.Sprintf("torii-public.%s.svc.cluster.local", r.Namespace)))
	}
	// The database of the gateway lies in the directory of the pod on the node, so a recreated
	// pod restores its TAP-devices, routes, packet-filters and MLS-state from it.
	torii.VolumeMounts = append([]corev1.VolumeMount{
		{Name: "host-data", MountPath: "/etc/ainari/torii/", SubPathExpr: "$(POD_NAME)/torii"},
	}, torii.VolumeMounts...)
	torii.ReadinessProbe = probe(httpsGet("/v1alpha/is_ready", toriiTLSPort), readiness)
	torii.LivenessProbe = probe(httpsGet("/v1alpha/is_ready", toriiTLSPort), liveness)
	if r.Spec.Torii.Underlay.WaitForIface {
		// the gateway waits for its underlay, before it starts, which can take a while
		torii.StartupProbe = &corev1.Probe{
			ProbeHandler: httpsGet("/v1alpha/is_ready", toriiTLSPort), PeriodSeconds: 5, TimeoutSeconds: 2, FailureThreshold: 120,
		}
	}

	sakura := corev1.Container{
		Name:            "sakura",
		Image:           spec.Image,
		ImagePullPolicy: r.pullPolicy(spec.ImagePullPolicy),
		// the config contains the address of this pod, which is only known, when it starts
		Command: []string{"/bin/sh", "-c",
			"mkdir -p /etc/ainari/sakura/virtual_machines && " +
				`sed "s/@HOSTNAME@/$HOSTNAME/g" /etc/ainari/templates/sakura.toml > /tmp/sakura.toml && ` +
				"exec /home/ainari/start_sakura.sh"},
		// Kubernetes has no way to hand single devices like /dev/kvm and /dev/net/tun to a
		// container. Sakura still runs as a normal user, only cloud-hypervisor carries
		// CAP_NET_ADMIN as a file-capability.
		SecurityContext: &corev1.SecurityContext{Privileged: &privileged},
		Env: []corev1.EnvVar{
			envValue("CONFIG_FILE", "/tmp/sakura.toml"),
			envValue("RUST_LOG", r.rustLog("debug,h2=info")),
			envInternalAPIKey(),
			envSecret("SAKURA_REGISTRATION_KEY", secrets.SakuraRegistrationKey),
			envPodName(),
		},
		VolumeMounts: []corev1.VolumeMount{
			// the database of sakura and the disks of the virtual machines lie in the directory
			// of the pod on the node
			{Name: "host-data", MountPath: "/etc/ainari/sakura/", SubPathExpr: "$(POD_NAME)/sakura"},
			{Name: "sakura-config", MountPath: "/etc/ainari/templates", ReadOnly: true},
			// the socket of neko, the mounts of the volumes, which neko creates, and the devices
			// of their LUKS-mappings. The whole /dev of the node is needed, because the
			// symlinks in /dev/mapper point to /dev/dm-<n>, which neko creates after the start
			// of the container.
			{Name: "neko-socket", MountPath: nekoSocketDir},
			{Name: "volume-mounts", MountPath: sakuraVolumeMountPath, MountPropagation: &hostToContainer},
			{Name: "host-dev", MountPath: "/dev"},
		},
		ReadinessProbe: probe(curlReady(portsOf("sakura").Public), readiness),
		LivenessProbe:  probe(curlReady(portsOf("sakura").Public), liveness),
	}

	// Neko is the root-wrapper of sakura, which mounts the NFS-exports of the onsen-hosts, maps
	// the files of the volumes to loop-devices and opens them with LUKS. Only neko runs as root and
	// only executes the commands of its allow-list, which sakura sends over the shared socket.
	neko := corev1.Container{
		Name:            "neko",
		Image:           spec.NekoImage,
		ImagePullPolicy: r.pullPolicy(spec.ImagePullPolicy),
		SecurityContext: &corev1.SecurityContext{Privileged: &privileged, RunAsUser: &rootUser},
		Env: []corev1.EnvVar{
			envValue("RUST_LOG", r.rustLog("debug")),
			envValue("NEKO_SOCKET_PATH", nekoSocketDir+"/neko.sock"),
			envValue("NEKO_SOCKET_GID", nekoSocketGID),
			envValue("NEKO_VOLUME_PATH", sakuraVolumeMountPath),
		},
		VolumeMounts: []corev1.VolumeMount{
			{Name: "neko-socket", MountPath: nekoSocketDir},
			// the mounts are propagated to the node and from there to sakura
			{Name: "volume-mounts", MountPath: sakuraVolumeMountPath, MountPropagation: &bidirectional},
			// cryptsetup creates the devices of the LUKS-mappings on the node
			{Name: "host-dev", MountPath: "/dev"},
		},
	}

	if spec.StorageNetwork.Iface != "" {
		// The interface of the storage network is moved into the pod from the outside, so sakura
		// waits for it at its start, which can take a while. Before that, it releases the volumes
		// of a previous pod, which keep the interface in the network-namespace of that pod.
		sakura.StartupProbe = &corev1.Probe{
			ProbeHandler: curlReady(portsOf("sakura").Public), PeriodSeconds: 5, TimeoutSeconds: 2, FailureThreshold: 120,
		}
	}

	// tls-termination of the torii in front of this sakura-host. Hanami reaches it on the same
	// port as the one of the gateway at the edge.
	toriiTLS := r.tlsSidecar("torii-tls-termination", nginxConfigName("torii"), "nginx.conf", "torii-tls-certs")
	toriiTLS.Ports = []corev1.ContainerPort{{ContainerPort: toriiTLSPort}}

	directoryOrCreate := corev1.HostPathDirectoryOrCreate
	volumes := []corev1.Volume{
		configMapVolume("sakura-config", "sakura-config"),
		hostPathVolume("host-data", spec.HostDataPath, &directoryOrCreate),
		secretVolume("torii-tls-certs", tlsSecretName("torii")),
		secretVolume(proxyCertsVolume, tlsSecretName(proxyCertName)),
		configMapVolume(nginxConfigName("torii"), nginxConfigName("torii")),
		{Name: "neko-socket", VolumeSource: corev1.VolumeSource{EmptyDir: &corev1.EmptyDirVolumeSource{}}},
		hostPathVolume("volume-mounts", spec.VolumesHostPath, &directoryOrCreate),
		hostPathVolume("host-dev", "/dev", nil),
	}
	volumes = append(volumes, toriiVolumes()...)
	volumes = append(volumes, tlsVolumes("sakura")...)

	// tls-termination of the internal api (8443) for hanami and of the external api (9443), which
	// the proxies of the torii at the edge forward the clients to. The clients get the
	// certificate of the external api directly, so it is the one of the proxies.
	containers := []corev1.Container{
		torii,
		sakura,
		neko,
		r.tlsSidecar("tls-termination", nginxConfigName("sakura"), "internal.conf", tlsCertsVolume),
		r.tlsSidecar("external-tls-termination", nginxConfigName("sakura"), "external.conf", proxyCertsVolume),
		toriiTLS,
	}

	return &appsv1.StatefulSet{
		ObjectMeta: metav1.ObjectMeta{Name: "sakura", Labels: appLabels("sakura")},
		Spec: appsv1.StatefulSetSpec{
			ServiceName:         "sakura",
			Replicas:            &spec.Replicas,
			PodManagementPolicy: appsv1.ParallelPodManagement,
			Selector:            &metav1.LabelSelector{MatchLabels: appLabels("sakura")},
			Template: corev1.PodTemplateSpec{
				ObjectMeta: metav1.ObjectMeta{Labels: appLabels("sakura")},
				Spec: corev1.PodSpec{
					Affinity:       r.affinity("sakura", "sakura-node"),
					InitContainers: []corev1.Container{r.waitForMiko(), prepareHostData},
					// sakura runs as a normal user and opens the virtual machines over /dev/kvm
					SecurityContext: &corev1.PodSecurityContext{SupplementalGroups: []int64{spec.KVMGID}},
					Containers:      containers,
					Volumes:         volumes,
				},
			},
		},
	}
}
