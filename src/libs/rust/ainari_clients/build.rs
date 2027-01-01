// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

/// Build-script, which generates the grpc-client of the neko-root-wrapper from its
/// protobuf-definition.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    tonic_prost_build::compile_protos("src/proto/neko_wrapper.proto")?;
    Ok(())
}
