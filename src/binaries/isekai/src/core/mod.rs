// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

pub mod backup;
pub mod bundle;
pub mod keys;
pub mod manifest;
pub mod processing;
pub mod restore;
pub mod services;

/// Smallest allowed parameters of the key-derivation, so the tests stay fast.
#[cfg(test)]
pub(crate) const TEST_KDF_PARAMS: ainari_common::kdf::KdfParams = ainari_common::kdf::KdfParams {
    memory_kib: ainari_common::kdf::KDF_MIN_MEMORY_KIB,
    iterations: ainari_common::kdf::KDF_MIN_ITERATIONS,
    parallelism: ainari_common::kdf::KDF_MIN_PARALLELISM,
};
