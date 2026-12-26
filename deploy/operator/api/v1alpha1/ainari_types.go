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

package v1alpha1

import (
	corev1 "k8s.io/api/core/v1"
	"k8s.io/apimachinery/pkg/api/resource"
	metav1 "k8s.io/apimachinery/pkg/apis/meta/v1"
)

// AinariSpec describes a complete ainari-stack. The operator deploys all components of it into
// the namespace of the resource, so there can only be one of them per namespace. The spec
// contains no secrets: the operator generates all keys and passwords once and stores them in
// secrets of the namespace, which it never changes afterwards.
// +kubebuilder:validation:XValidation:rule="self.mysql.deploy || (has(self.mysql.host) && size(self.mysql.host) > 0)",message="mysql.host is required, if mysql.deploy is disabled"
// +kubebuilder:validation:XValidation:rule="self.mysql.deploy || (has(self.mysql.credentialsSecret) && size(self.mysql.credentialsSecret) > 0)",message="mysql.credentialsSecret is required, if mysql.deploy is disabled"
// +kubebuilder:validation:XValidation:rule="!has(self.onsen.backend.local.nfsExport) || size(self.onsen.backend.local.nfsExport) == 0 || (has(self.sakura.storageNetwork.iface) && size(self.sakura.storageNetwork.iface) > 0 && has(self.onsen.backend.local.storageAddresses) && size(self.onsen.backend.local.storageAddresses) > 0)",message="sakura.storageNetwork.iface and onsen.backend.local.storageAddresses are required, if onsen.backend.local.nfsExport is set"
type AinariSpec struct {
	// settings, which apply to all components
	// +kubebuilder:default={}
	// +optional
	Global GlobalSpec `json:"global"`

	// Database of miko, hanami, ryokan, omamori, izakaya, omikuji and isekai. Each of them has its
	// own database and user on the same mysql-server, so all their replicas share their state.
	// +kubebuilder:default={}
	// +optional
	MySQL MySQLSpec `json:"mysql"`

	// +required
	Miko MikoSpec `json:"miko"`

	// +kubebuilder:default={}
	// +optional
	Hanami HanamiSpec `json:"hanami"`

	// +kubebuilder:default={}
	// +optional
	Sakura SakuraSpec `json:"sakura"`

	// +kubebuilder:default={}
	// +optional
	Ryokan RyokanSpec `json:"ryokan"`

	// +kubebuilder:default={}
	// +optional
	Omamori OmamoriSpec `json:"omamori"`

	// Central error- and audit-log of all components
	// +kubebuilder:default={}
	// +optional
	Omikuji OmikujiSpec `json:"omikuji"`

	// Orchestrator of the backups and restores of virtual machines and projects, together with the
	// onsen, which stores the backups
	// +kubebuilder:default={}
	// +optional
	Isekai IsekaiSpec `json:"isekai"`

	// Shares the MLS key-packages of the gateways, delivers their MLS-messages and coordinates the
	// changes and key-rotations of the groups.
	// +kubebuilder:default={}
	// +optional
	Izakaya IzakayaSpec `json:"izakaya"`

	// +kubebuilder:default={}
	// +optional
	Onsen OnsenSpec `json:"onsen"`

	// +kubebuilder:default={}
	// +optional
	Torii ToriiSpec `json:"torii"`

	// +kubebuilder:default={}
	// +optional
	Dashboard DashboardSpec `json:"dashboard"`
}

// GlobalSpec contains the settings, which apply to all components.
type GlobalSpec struct {
	// Every component is reachable over a TLSRoute of the gateway-api, which passes the
	// tls-connections through to the component. The components always talk https to each other
	// over a nginx-sidecar with a certificate of cert-manager, so cert-manager is always required.
	// +kubebuilder:default={}
	// +optional
	Gateway GatewaySpec `json:"gateway"`

	// All certificates are signed by one CA, so a client only has to trust this CA.
	// +kubebuilder:default={}
	// +optional
	Certificates CertificatesSpec `json:"certificates"`

	// Every component runs only on the nodes with its label (for example 'hanami-node=true') and
	// never twice on the same node. A cluster with only one node needs this to be disabled.
	// +kubebuilder:default=true
	// +optional
	StrictScheduling bool `json:"strictScheduling"`

	// Enables the debug-logs of all components. They can contain internal details of the
	// requests, so they should only be enabled for debugging and never in production.
	// +kubebuilder:default=false
	// +optional
	Debug bool `json:"debug"`

	// overwrites the storage-class of all components, if set
	// +optional
	StorageClass string `json:"storageClass,omitempty"`

	// overwrites the pull-policy of all components, if set
	// +optional
	ImagePullPolicy corev1.PullPolicy `json:"imagePullPolicy,omitempty"`

	// image of the nginx-sidecars, which terminate tls in front of the components
	// +kubebuilder:default="nginx:latest"
	// +optional
	NginxImage string `json:"nginxImage"`

	// Publishes the api of every component and the dashboard outside of the cluster, beside the
	// TLSRoutes of the gateway.
	// +kubebuilder:default={}
	// +optional
	ExternalServices ExternalServicesSpec `json:"externalServices"`
}

// GatewaySpec configures the TLSRoutes of the components. The gateway itself is not created by
// the operator, for example deploy/k8s/gateway.yaml can be used.
type GatewaySpec struct {
	// +kubebuilder:default=true
	// +optional
	Enabled bool `json:"enabled"`

	// name of the gateway, to which the TLSRoutes are attached
	// +kubebuilder:default="ainari-gateway"
	// +optional
	Name string `json:"name"`

	// namespace of the gateway, the namespace of the Ainari-resource, if empty
	// +kubebuilder:default="ainari-gateway"
	// +optional
	Namespace string `json:"namespace,omitempty"`

	// name of the listener of the gateway, which has the protocol TLS with the mode Passthrough,
	// all matching listeners of the gateway, if empty
	// +kubebuilder:default="tls-passthrough"
	// +optional
	Listener string `json:"listener,omitempty"`
}

// CertificatesSpec configures the CA and the certificates of the components.
type CertificatesSpec struct {
	// Name of a secret of the type kubernetes.io/tls with the certificate and key of an own CA.
	// If empty, cert-manager creates a CA in the secret 'ainari-ca'.
	// +optional
	CASecret string `json:"caSecret,omitempty"`

	// additional names, which every certificate is valid for
	// +optional
	ExtraDNSNames []string `json:"extraDnsNames,omitempty"`

	// additional addresses, which every certificate is valid for
	// +optional
	ExtraIPAddresses []string `json:"extraIpAddresses,omitempty"`
}

// ExternalServiceType is the type of the services, which publish the apis outside of the
// cluster.
// +kubebuilder:validation:Enum=NodePort;LoadBalancer
type ExternalServiceType string

const (
	ExternalServiceNodePort     ExternalServiceType = "NodePort"
	ExternalServiceLoadBalancer ExternalServiceType = "LoadBalancer"
)

// ExternalServicesSpec configures the services, which publish the apis outside of the cluster.
type ExternalServicesSpec struct {
	// +kubebuilder:default=false
	// +optional
	Enabled bool `json:"enabled"`

	// NodePort publishes the api on the node-port, which is the port of the component plus
	// nodePortOffset, for example 11417 + 20000 = 31417 for miko. LoadBalancer publishes it on
	// the port of the component itself, for example on the nodes with the servicelb of k3s.
	// +kubebuilder:default=NodePort
	// +optional
	Type ExternalServiceType `json:"type"`

	// +kubebuilder:default=20000
	// +optional
	// +kubebuilder:validation:Minimum=0
	NodePortOffset int32 `json:"nodePortOffset"`
}

// MySQLSpec configures the mysql-server of the components.
type MySQLSpec struct {
	// Deploys a mysql-server into the cluster, which runs on the node with the label
	// 'mysql-node=true' (see global.strictScheduling). If disabled, an already existing server
	// is used, which is reached at 'host' and already has the databases and users below.
	// +kubebuilder:default=true
	// +optional
	Deploy bool `json:"deploy"`

	// address of the external server, only used if 'deploy' is disabled
	// +optional
	Host string `json:"host,omitempty"`

	// +kubebuilder:default=3306
	// +optional
	// +kubebuilder:validation:Minimum=1
	// +kubebuilder:validation:Maximum=65535
	Port int32 `json:"port"`

	// +kubebuilder:default="mysql:8.4"
	// +optional
	Image string `json:"image"`

	// +kubebuilder:default=IfNotPresent
	// +optional
	ImagePullPolicy corev1.PullPolicy `json:"imagePullPolicy"`

	// storage-class of the volume, overwritten by global.storageClass
	// +kubebuilder:default="local-path"
	// +optional
	StorageClass string `json:"storageClass"`

	// size of the volume
	// +kubebuilder:default="5Gi"
	// +optional
	StorageSize resource.Quantity `json:"storageSize"`

	// Name of an existing secret with the passwords of the external server, only used if
	// 'deploy' is disabled. It needs the keys 'miko_password', 'hanami_password',
	// 'ryokan_password', 'omamori_password', 'izakaya_password', 'omikuji_password' and
	// 'isekai_password'. The passwords of a deployed server are generated by the operator.
	// +optional
	CredentialsSecret string `json:"credentialsSecret,omitempty"`

	// database and user of every component
	// +kubebuilder:default={}
	// +optional
	Databases MySQLDatabasesSpec `json:"databases"`
}

// MySQLDatabasesSpec contains the database of every component.
type MySQLDatabasesSpec struct {
	// +kubebuilder:default={}
	// +optional
	Miko MySQLDatabaseSpec `json:"miko"`

	// +kubebuilder:default={}
	// +optional
	Hanami MySQLDatabaseSpec `json:"hanami"`

	// +kubebuilder:default={}
	// +optional
	Ryokan MySQLDatabaseSpec `json:"ryokan"`

	// +kubebuilder:default={}
	// +optional
	Omamori MySQLDatabaseSpec `json:"omamori"`

	// +kubebuilder:default={}
	// +optional
	Izakaya MySQLDatabaseSpec `json:"izakaya"`

	// +kubebuilder:default={}
	// +optional
	Omikuji MySQLDatabaseSpec `json:"omikuji"`

	// +kubebuilder:default={}
	// +optional
	Isekai MySQLDatabaseSpec `json:"isekai"`
}

// MySQLDatabaseSpec is the database and user of a component. The names are used within the
// init-script of the server, so they are restricted to letters, digits and underscores.
type MySQLDatabaseSpec struct {
	// name of the database, the name of the component, if empty
	// +kubebuilder:validation:Pattern=`^[a-zA-Z0-9_]+$`
	// +optional
	Database string `json:"database,omitempty"`

	// name of the user, the name of the component, if empty
	// +kubebuilder:validation:Pattern=`^[a-zA-Z0-9_]+$`
	// +optional
	User string `json:"user,omitempty"`
}

// MikoSpec configures miko, which handles the users, their tokens and the endpoints of the other
// components.
type MikoSpec struct {
	// +kubebuilder:default=1
	// +optional
	// +kubebuilder:validation:Minimum=0
	Replicas int32 `json:"replicas"`

	// +kubebuilder:default="kitsudaiki/miko:develop"
	// +optional
	Image string `json:"image"`

	// +kubebuilder:default=Always
	// +optional
	ImagePullPolicy corev1.PullPolicy `json:"imagePullPolicy"`

	// domain of the TLSRoute
	// +kubebuilder:default="local-miko"
	// +optional
	Domain string `json:"domain"`

	// address, which miko hands out to the clients. Derived from the domain, if empty.
	// +optional
	PublicAddress string `json:"publicAddress,omitempty"`

	// admin-user, which miko creates at its first start
	// +required
	Admin MikoAdminSpec `json:"admin"`

	// +kubebuilder:default={}
	// +optional
	Token MikoTokenSpec `json:"token"`
}

// MikoAdminSpec is the admin-user, which miko creates at its first start.
type MikoAdminSpec struct {
	// +kubebuilder:validation:MinLength=1
	ID string `json:"id"`

	// +kubebuilder:validation:MinLength=1
	Name string `json:"name"`
}

// MikoTokenSpec configures the tokens and sessions, which miko hands out.
type MikoTokenSpec struct {
	// seconds, until an access-token expires. The clients refresh it with the refresh-token of
	// their session.
	// +kubebuilder:default=300
	// +optional
	// +kubebuilder:validation:Minimum=1
	AccessTokenExpireTime int64 `json:"accessTokenExpireTime"`

	// seconds, after which the session of a login ends and a new login is required
	// +kubebuilder:default=21600
	// +optional
	// +kubebuilder:validation:Minimum=1
	MaxSessionLifetime int64 `json:"maxSessionLifetime"`

	// seconds, after which the session of a job, like a backup, ends. Longer jobs fail.
	// +kubebuilder:default=21600
	// +optional
	// +kubebuilder:validation:Minimum=1
	MaxJobSessionLifetime int64 `json:"maxJobSessionLifetime"`
}

// HanamiSpec configures hanami, which handles the virtual machines and their networks.
type HanamiSpec struct {
	// +kubebuilder:default=1
	// +optional
	// +kubebuilder:validation:Minimum=0
	Replicas int32 `json:"replicas"`

	// +kubebuilder:default="kitsudaiki/hanami:develop"
	// +optional
	Image string `json:"image"`

	// +kubebuilder:default=Always
	// +optional
	ImagePullPolicy corev1.PullPolicy `json:"imagePullPolicy"`

	// domain of the TLSRoute
	// +kubebuilder:default="local-hanami"
	// +optional
	Domain string `json:"domain"`

	// address, which miko hands out to the clients. Derived from the domain, if empty.
	// +optional
	PublicAddress string `json:"publicAddress,omitempty"`

	// +kubebuilder:default={}
	// +optional
	Network HanamiNetworkSpec `json:"network"`
}

// HanamiNetworkSpec configures the networks of the virtual machines.
type HanamiNetworkSpec struct {
	// range of the floating ip-addresses, which are served by the torii at the edge
	// +kubebuilder:default="10.0.0.0/24"
	// +optional
	FloatingIPCIDR string `json:"floatingIpCidr"`

	// seconds, for which a membership-grant allows a gateway to join the group of a network
	// +kubebuilder:default=86400
	// +optional
	// +kubebuilder:validation:Minimum=1
	MLSGrantValidity int64 `json:"mlsGrantValidity"`

	// seconds between two refreshes of all membership-grants
	// +kubebuilder:default=300
	// +optional
	// +kubebuilder:validation:Minimum=1
	MLSGrantRefreshInterval int64 `json:"mlsGrantRefreshInterval"`
}

// SakuraSpec configures the sakura-hosts, which run the virtual machines.
type SakuraSpec struct {
	// +kubebuilder:default=1
	// +optional
	// +kubebuilder:validation:Minimum=0
	Replicas int32 `json:"replicas"`

	// +kubebuilder:default="kitsudaiki/sakura:develop"
	// +optional
	Image string `json:"image"`

	// +kubebuilder:default=Always
	// +optional
	ImagePullPolicy corev1.PullPolicy `json:"imagePullPolicy"`

	// domain, which the certificate of sakura is valid for, if the gateway is enabled
	// +kubebuilder:default="local-sakura"
	// +optional
	Domain string `json:"domain"`

	// maximum number of threads of the processing, 0 for no limit
	// +kubebuilder:default=0
	// +optional
	// +kubebuilder:validation:Minimum=0
	MaxNumberOfThreads int32 `json:"maxNumberOfThreads"`

	// Id of the group, which owns /dev/kvm on the nodes. Sakura runs as a normal user and needs
	// it to open the virtual machines.
	// +kubebuilder:default=993
	// +optional
	KVMGID int64 `json:"kvmGid"`

	// Directory on the node, which holds the data of the sakura-host and of the gateway in front
	// of it: their databases and the disks of the virtual machines. Every pod gets its own
	// subdirectory '<pod-name>/sakura' and '<pod-name>/torii', so the data stays on the node and
	// survives a restart of the pod.
	// +kubebuilder:default="/etc/ainari"
	// +optional
	HostDataPath string `json:"hostDataPath"`

	// image of neko, the root-wrapper, which runs as privileged sidecar of sakura and mounts and
	// opens the volumes of the virtual machines
	// +kubebuilder:default="kitsudaiki/neko:develop"
	// +optional
	NekoImage string `json:"nekoImage"`

	// directory on the node, below which neko mounts the NFS-exports of the onsen-hosts. The
	// mounts are propagated from neko to sakura.
	// +kubebuilder:default="/var/lib/ainari/sakura-volumes"
	// +optional
	VolumesHostPath string `json:"volumesHostPath"`

	// storage network, over which neko mounts the NFS-exports of the onsen-hosts. Required, if the
	// onsen supports volumes.
	// +kubebuilder:default={}
	// +optional
	StorageNetwork SakuraStorageNetworkSpec `json:"storageNetwork"`
}

// SakuraStorageNetworkSpec configures the storage network, which carries the NFS-traffic of the
// volumes between the sakura-hosts and the onsen-hosts instead of the pod-network. Its interface
// is moved into the pods of sakura from the outside, like the underlay of the gateways.
type SakuraStorageNetworkSpec struct {
	// interface of the storage network within the pods of sakura, for example 'storage0'. Sakura
	// waits for it and its IPv4-address at its start.
	// +optional
	Iface string `json:"iface,omitempty"`
}

// RyokanSpec configures ryokan, which handles the images of the virtual machines.
type RyokanSpec struct {
	// +kubebuilder:default=1
	// +optional
	// +kubebuilder:validation:Minimum=0
	Replicas int32 `json:"replicas"`

	// +kubebuilder:default="kitsudaiki/ryokan:develop"
	// +optional
	Image string `json:"image"`

	// +kubebuilder:default=Always
	// +optional
	ImagePullPolicy corev1.PullPolicy `json:"imagePullPolicy"`

	// domain of the TLSRoute
	// +kubebuilder:default="local-ryokan"
	// +optional
	Domain string `json:"domain"`

	// address, which miko hands out to the clients. Derived from the domain, if empty.
	// +optional
	PublicAddress string `json:"publicAddress,omitempty"`
}

// OmamoriSpec configures omamori, which stores the secrets of the users.
type OmamoriSpec struct {
	// +kubebuilder:default=1
	// +optional
	// +kubebuilder:validation:Minimum=0
	Replicas int32 `json:"replicas"`

	// +kubebuilder:default="kitsudaiki/omamori:develop"
	// +optional
	Image string `json:"image"`

	// +kubebuilder:default=Always
	// +optional
	ImagePullPolicy corev1.PullPolicy `json:"imagePullPolicy"`

	// domain of the TLSRoute
	// +kubebuilder:default="local-omamori"
	// +optional
	Domain string `json:"domain"`

	// address, which miko hands out to the clients. Derived from the domain, if empty.
	// +optional
	PublicAddress string `json:"publicAddress,omitempty"`
}

// OmikujiSpec configures omikuji, which collects the error-messages and audit-logs of all
// components. Its entries are read by the admins over its external api.
type OmikujiSpec struct {
	// +kubebuilder:default=1
	// +optional
	// +kubebuilder:validation:Minimum=0
	Replicas int32 `json:"replicas"`

	// +kubebuilder:default="kitsudaiki/omikuji:develop"
	// +optional
	Image string `json:"image"`

	// +kubebuilder:default=Always
	// +optional
	ImagePullPolicy corev1.PullPolicy `json:"imagePullPolicy"`

	// domain of the TLSRoute
	// +kubebuilder:default="local-omikuji"
	// +optional
	Domain string `json:"domain"`

	// address, which miko hands out to the clients. Derived from the domain, if empty.
	// +optional
	PublicAddress string `json:"publicAddress,omitempty"`
}

// IsekaiSpec configures isekai, which backs up and restores virtual machines and whole projects.
// It stores no data itself, but collects the metadata of the other components and stores the
// backups on the onsen of backupStorage.
type IsekaiSpec struct {
	// Isekai processes its jobs itself and sets the jobs, which were active, to failed, when it
	// starts, so it runs with at most one replica.
	// +kubebuilder:default=1
	// +optional
	// +kubebuilder:validation:Minimum=0
	// +kubebuilder:validation:Maximum=1
	Replicas int32 `json:"replicas"`

	// +kubebuilder:default="kitsudaiki/isekai:develop"
	// +optional
	Image string `json:"image"`

	// +kubebuilder:default=Always
	// +optional
	ImagePullPolicy corev1.PullPolicy `json:"imagePullPolicy"`

	// domain of the TLSRoute
	// +kubebuilder:default="local-isekai"
	// +optional
	Domain string `json:"domain"`

	// address, which miko hands out to the clients. Derived from the domain, if empty.
	// +optional
	PublicAddress string `json:"publicAddress,omitempty"`

	// +kubebuilder:default={}
	// +optional
	Processing IsekaiProcessingSpec `json:"processing"`

	// +kubebuilder:default={}
	// +optional
	KDF IsekaiKDFSpec `json:"kdf"`

	// onsen, which only stores the backups and never normal images or snapshots
	// +kubebuilder:default={}
	// +optional
	BackupStorage BackupStorageSpec `json:"backupStorage"`
}

// IsekaiProcessingSpec configures the processing of the backup- and restore-jobs.
type IsekaiProcessingSpec struct {
	// number of jobs, which are processed at the same time
	// +kubebuilder:default=4
	// +optional
	// +kubebuilder:validation:Minimum=1
	NumberOfWorkers int32 `json:"numberOfWorkers"`

	// maximum number of root-disks, which are saved at the same time on one sakura-host
	// +kubebuilder:default=2
	// +optional
	// +kubebuilder:validation:Minimum=1
	MaxParallelSnapshots int32 `json:"maxParallelSnapshots"`
}

// IsekaiKDFSpec contains the parameters of Argon2id, which derives the keys of a new backup from
// its passphrase. They are stored within each backup, so a change only affects new backups.
type IsekaiKDFSpec struct {
	// memory in KiB
	// +kubebuilder:default=65536
	// +optional
	// +kubebuilder:validation:Minimum=19456
	// +kubebuilder:validation:Maximum=2097152
	MemoryKiB int32 `json:"memoryKiB"`

	// +kubebuilder:default=3
	// +optional
	// +kubebuilder:validation:Minimum=2
	// +kubebuilder:validation:Maximum=16
	Iterations int32 `json:"iterations"`

	// +kubebuilder:default=4
	// +optional
	// +kubebuilder:validation:Minimum=1
	// +kubebuilder:validation:Maximum=16
	Parallelism int32 `json:"parallelism"`
}

// BackupStorageSpec configures the onsen, which stores the backups of isekai. It uses the image
// of onsen. Every pod has its own volume and registers itself at ryokan, where an admin marks it
// as backup-target, so it is never used for normal images.
type BackupStorageSpec struct {
	// +kubebuilder:default=1
	// +optional
	// +kubebuilder:validation:Minimum=0
	Replicas int32 `json:"replicas"`

	// storage-class of the volume, overwritten by global.storageClass
	// +kubebuilder:default="local-path"
	// +optional
	StorageClass string `json:"storageClass"`

	// size of the volume, which holds the root-disks and images of all backups
	// +kubebuilder:default="10Gi"
	// +optional
	StorageSize resource.Quantity `json:"storageSize"`
}

// IzakayaSpec configures izakaya, which coordinates the MLS-groups of the gateways. It keeps its
// state in the mysql-server, so it can run with several replicas. Only the other components talk
// to it, so it has no external api.
type IzakayaSpec struct {
	// +kubebuilder:default=1
	// +optional
	// +kubebuilder:validation:Minimum=0
	Replicas int32 `json:"replicas"`

	// +kubebuilder:default="kitsudaiki/izakaya:develop"
	// +optional
	Image string `json:"image"`

	// +kubebuilder:default=Always
	// +optional
	ImagePullPolicy corev1.PullPolicy `json:"imagePullPolicy"`

	// domain, which the certificate of izakaya is valid for, if the gateway is enabled
	// +kubebuilder:default="local-izakaya"
	// +optional
	Domain string `json:"domain"`

	// seconds between two key-rotations of a group, whose membership didn't change
	// +kubebuilder:default=3600
	// +optional
	// +kubebuilder:validation:Minimum=1
	KeyRotationInterval int64 `json:"keyRotationInterval"`

	// seconds without contact, after which a gateway is removed from its groups, for example the
	// gateway of a sakura-host, which came back in a new pod with a new address
	// +kubebuilder:default=120
	// +optional
	// +kubebuilder:validation:Minimum=1
	MemberTimeout int64 `json:"memberTimeout"`
}

// OnsenSpec configures onsen, which stores the images of ryokan.
type OnsenSpec struct {
	// +kubebuilder:default=1
	// +optional
	// +kubebuilder:validation:Minimum=0
	Replicas int32 `json:"replicas"`

	// +kubebuilder:default="kitsudaiki/onsen:develop"
	// +optional
	Image string `json:"image"`

	// +kubebuilder:default=Always
	// +optional
	ImagePullPolicy corev1.PullPolicy `json:"imagePullPolicy"`

	// storage-class of the volume, overwritten by global.storageClass
	// +kubebuilder:default="local-path"
	// +optional
	StorageClass string `json:"storageClass"`

	// size of the volume
	// +kubebuilder:default="1Gi"
	// +optional
	StorageSize resource.Quantity `json:"storageSize"`

	// storage-backend of the onsen of the images, which also stores the volumes of the virtual
	// machines, if it supports them. The onsen of the backups never stores volumes.
	// +kubebuilder:default={}
	// +optional
	Backend OnsenBackendSpec `json:"backend"`
}

// OnsenBackendSpec selects the storage-backend of onsen.
type OnsenBackendSpec struct {
	// type of the storage-backend, only "local" at the moment
	// +kubebuilder:default=local
	// +kubebuilder:validation:Enum=local
	// +optional
	Type string `json:"type"`

	// +kubebuilder:default={}
	// +optional
	Local OnsenLocalBackendSpec `json:"local"`
}

// OnsenLocalBackendSpec configures the local storage-backend. The files are stored on the volume
// of the pod. The volumes of the virtual machines are files in a directory of the node, which the
// deployer exports over NFS to the sakura-hosts over the storage network. Without nfsExport, the
// onsen supports no volumes.
type OnsenLocalBackendSpec struct {
	// IPv4-address of every node of onsen in the storage network, by the name of the node. The
	// kernel-NFS-server of the node only listens on this address. Every pod reports the address of
	// its own node as NFS-server and fails at its start, if its node has none.
	// +optional
	StorageAddresses map[string]string `json:"storageAddresses,omitempty"`

	// path of the NFS-export, which the sakura-hosts mount
	// +optional
	NFSExport string `json:"nfsExport,omitempty"`

	// directory on the node of the onsen, which holds the volumes and is exported over NFS
	// +kubebuilder:default="/var/lib/ainari/onsen-volumes"
	// +optional
	VolumesHostPath string `json:"volumesHostPath"`
}

// SupportsVolumes reports, if the onsen of the images stores volumes.
func (b *OnsenBackendSpec) SupportsVolumes() bool {
	return b.Local.NFSExport != ""
}

// ToriiSpec configures the gateway at the edge of the network and the gateways in front of the
// sakura-hosts.
type ToriiSpec struct {
	// replicas of the gateway at the edge
	// +kubebuilder:default=1
	// +optional
	// +kubebuilder:validation:Minimum=0
	Replicas int32 `json:"replicas"`

	// +kubebuilder:default="kitsudaiki/torii:develop"
	// +optional
	Image string `json:"image"`

	// +kubebuilder:default=Always
	// +optional
	ImagePullPolicy corev1.PullPolicy `json:"imagePullPolicy"`

	// storage-class of the volume, overwritten by global.storageClass
	// +kubebuilder:default="local-path"
	// +optional
	StorageClass string `json:"storageClass"`

	// size of the volume
	// +kubebuilder:default="100Mi"
	// +optional
	StorageSize resource.Quantity `json:"storageSize"`

	// domain of the TLSRoute
	// +kubebuilder:default="local-torii"
	// +optional
	Domain string `json:"domain"`

	// address, which miko hands out to the clients. Derived from the domain, if empty.
	// +optional
	PublicAddress string `json:"publicAddress,omitempty"`

	// type of the service, which publishes the proxies of the gateway at the edge
	// +kubebuilder:default=LoadBalancer
	// +optional
	// +kubebuilder:validation:Enum=ClusterIP;NodePort;LoadBalancer
	ServiceType corev1.ServiceType `json:"serviceType"`

	// +kubebuilder:default={}
	// +optional
	Proxy ToriiProxySpec `json:"proxy"`

	// +kubebuilder:default={}
	// +optional
	Public ToriiPublicSpec `json:"public"`

	// +kubebuilder:default={}
	// +optional
	Underlay ToriiUnderlaySpec `json:"underlay"`
}

// ToriiProxySpec configures the proxies of the gateway at the edge, which make the external api
// of the sakura-hosts reachable for the clients.
//
// All proxies share one port. Torii doesn't terminate the TLS-connections, but picks the proxy of
// a connection by the server name of its TLS ClientHello. Every proxy is reachable as
// https://<vm-uuid>.<domain>:<publicPort>, so the address of a virtual machine stays the same,
// when it is moved to another sakura-host, and the clients never see the sakura-hosts.
type ToriiProxySpec struct {
	// Domain of the proxies. It needs a wildcard-entry '*.<domain>' in the DNS, which points to
	// the service of the proxies. '*.localhost' resolves to 127.0.0.1 without any DNS-entry. The
	// external api of the sakura-hosts gets a certificate, which is only valid for '*.<domain>'.
	// +kubebuilder:default="ainari.localhost"
	// +kubebuilder:validation:Pattern=`^([a-z0-9]([-a-z0-9]{0,61}[a-z0-9])?\.)*[a-z0-9]([-a-z0-9]{0,61}[a-z0-9])?$`
	// +optional
	Domain string `json:"domain"`

	// port, on which torii listens for all proxies
	// +kubebuilder:default=10042
	// +kubebuilder:validation:Minimum=1
	// +kubebuilder:validation:Maximum=65535
	// +optional
	Port int32 `json:"port"`

	// Port of the service, under which the clients reach the proxies. Falls back to port. With
	// a NodePort-service, the node-port is this port plus global.externalServices.nodePortOffset.
	// +kubebuilder:validation:Minimum=1
	// +kubebuilder:validation:Maximum=65535
	// +optional
	PublicPort int32 `json:"publicPort,omitempty"`
}

// ServicePort returns the port of the service, under which the clients reach the proxies.
func (s *ToriiProxySpec) ServicePort() int32 {
	if s.PublicPort != 0 {
		return s.PublicPort
	}
	return s.Port
}

// ToriiPublicSpec configures the gateway at the edge of the network, which serves the floating
// ip-addresses on its uplink.
type ToriiPublicSpec struct {
	// +kubebuilder:default="veth-gw"
	// +optional
	OverlayIface string `json:"overlayIface"`

	// +kubebuilder:default="veth-gw"
	// +optional
	UplinkIface string `json:"uplinkIface"`

	// address of the next hop behind the uplink
	// +kubebuilder:default="10.0.0.1"
	// +optional
	UplinkNextHop string `json:"uplinkNextHop"`

	// Name of an interface, which is moved into the pod from the outside (for example by
	// testing/kind/setup_kind_stack.sh). The gateway waits for it, before it starts. Empty, if
	// the uplink is already there.
	// +optional
	WaitForIface string `json:"waitForIface,omitempty"`
}

// ToriiUnderlaySpec configures the underlay, over which the gateways exchange the traffic of the
// virtual machines. By default this is the pod-network. hanami asks every gateway for the address
// of its underlay, so it can also be a network of its own, whose interface is moved into the pods
// of the gateways from the outside (for example by the service ainari-pod-iface@underlay of
// testing/vagrant).
// +kubebuilder:validation:XValidation:rule="!has(self.iface) || self.iface == 'eth0' || (has(self.edgeAddress) && size(self.edgeAddress) > 0)",message="torii.underlay.edgeAddress is required, if the underlay is not the pod-network"
type ToriiUnderlaySpec struct {
	// interface of the underlay within the pods of all gateways
	// +kubebuilder:default="eth0"
	// +optional
	Iface string `json:"iface"`

	// The interface of the underlay is moved into the pods from the outside, so the gateways wait
	// for it and its address, before they start.
	// +optional
	WaitForIface bool `json:"waitForIface,omitempty"`

	// Underlay-address of the gateway at the edge, to which the gateways in front of the
	// sakura-hosts send everything, which they have no route for. Required, if the underlay is not
	// the pod-network. If empty, the address of the pod of the gateway at the edge is used.
	// +kubebuilder:validation:Format=ipv4
	// +optional
	EdgeAddress string `json:"edgeAddress,omitempty"`
}

// DashboardSpec configures the web-dashboard.
type DashboardSpec struct {
	// +kubebuilder:default=true
	// +optional
	Enabled bool `json:"enabled"`

	// +kubebuilder:default=1
	// +optional
	// +kubebuilder:validation:Minimum=0
	Replicas int32 `json:"replicas"`

	// +kubebuilder:default="kitsudaiki/ainari_dashboard:develop"
	// +optional
	Image string `json:"image"`

	// +kubebuilder:default=Always
	// +optional
	ImagePullPolicy corev1.PullPolicy `json:"imagePullPolicy"`

	// domain of the TLSRoute
	// +kubebuilder:default="local-ainari"
	// +optional
	Domain string `json:"domain"`
}

// ComponentStatus is the state of the workload of a component.
type ComponentStatus struct {
	Name string `json:"name"`

	// replicas, which should run
	Replicas int32 `json:"replicas"`

	// replicas, which are ready
	ReadyReplicas int32 `json:"readyReplicas"`
}

// AinariStatus is the observed state of an ainari-stack.
type AinariStatus struct {
	// generation of the spec, which was deployed last
	// +optional
	ObservedGeneration int64 `json:"observedGeneration,omitempty"`

	// +optional
	// +listType=map
	// +listMapKey=type
	Conditions []metav1.Condition `json:"conditions,omitempty"`

	// +optional
	// +listType=map
	// +listMapKey=name
	Components []ComponentStatus `json:"components,omitempty"`

	// base64-encoded public key, which belongs to the key in the secret
	// 'mls-grant-signing-key', with which hanami signs the membership-grants of the MLS-groups
	// +optional
	MLSGrantPublicKey string `json:"mlsGrantPublicKey,omitempty"`
}

// Condition-types of an Ainari-resource.
const (
	// ConditionReady is true, if all objects are deployed and all workloads are ready.
	ConditionReady = "Ready"
)

// Ainari is a complete ainari-stack.
// +kubebuilder:object:root=true
// +kubebuilder:subresource:status
// +kubebuilder:printcolumn:name="Ready",type=string,JSONPath=`.status.conditions[?(@.type=="Ready")].status`
// +kubebuilder:printcolumn:name="Reason",type=string,JSONPath=`.status.conditions[?(@.type=="Ready")].reason`
// +kubebuilder:printcolumn:name="Age",type=date,JSONPath=`.metadata.creationTimestamp`
type Ainari struct {
	metav1.TypeMeta   `json:",inline"`
	metav1.ObjectMeta `json:"metadata,omitempty"`

	Spec   AinariSpec   `json:"spec,omitempty"`
	Status AinariStatus `json:"status,omitempty"`
}

// AinariList is a list of Ainari-resources.
// +kubebuilder:object:root=true
type AinariList struct {
	metav1.TypeMeta `json:",inline"`
	metav1.ListMeta `json:"metadata,omitempty"`
	Items           []Ainari `json:"items"`
}
