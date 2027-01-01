// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

pub const UNINIT_POINT_32: u32 = 0x0FFFFFFF;
pub const ROWS_IN_READ_BUFFER: u64 = 1000;
pub const RAND_MAX: u32 = 2147483647;

pub const UNINIT_STATE_64: u64 = 0xFFFFFFFFFFFFFFFF;
pub const UNINIT_STATE_32: u32 = 0xFFFFFFFF;
pub const UNINIT_STATE_16: u16 = 0xFFFF;
pub const UNINIT_STATE_8: u8 = 0xFF;

// network-predefines
pub const BLOCK_DIM: usize = 512;
pub const POSSIBLE_NEXT_AXON_STEP: usize = 80;
pub const NUMBER_OF_POSSIBLE_NEXT: usize = 86;
pub const POTENTIAL_BORDER: f32 = 0.00001f32;
pub const CORE_TRAIN_VALUE: f32 = 0.05f32;
pub const OUTPUT_TRAIN_VALUE: f32 = 0.05f32;
pub const ABSOLUTE_CREATE_BORDER: f32 = 0.1f32;
pub const RELATIVE_CREATE_BORDER: f32 = 0.1f32;

// processing
pub const NUMBER_OF_RESERVED_THREADS: usize = 2;

// files
pub const CHUNK_SIZE: usize = 1024 * 1024; // 1 MiB
