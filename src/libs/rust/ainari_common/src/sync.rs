// Copyright 2022-2026 Tobias Anker <tobias.anker@kitsunemimi.moe>

// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at

//     http://www.apache.org/licenses/LICENSE-2.0

// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! Helpers for the synchronization-primitives of the standard-library.

use std::sync::{Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

/// Extension of `std::sync::Mutex`, which locks the mutex without returning an error.
pub trait MutexExt<T: ?Sized> {
    /// Locks the mutex and recovers it, if it was poisoned.
    ///
    /// A mutex is only poisoned, if a thread panicked while holding the lock. The services are
    /// built with `panic = "abort"`, so a panic ends the whole process and this can only happen
    /// within tests. The protected data are never left in an inconsistent state by the code, which
    /// holds the locks, so it is safe to use them after a panic.
    ///
    /// # Returns
    ///
    /// The guard of the locked mutex.
    fn lock_or_recover(&self) -> MutexGuard<'_, T>;
}

impl<T: ?Sized> MutexExt<T> for Mutex<T> {
    fn lock_or_recover(&self) -> MutexGuard<'_, T> {
        self.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Extension of `std::sync::RwLock`, which locks the lock without returning an error.
pub trait RwLockExt<T: ?Sized> {
    /// Locks the lock for reading and recovers it, if it was poisoned. See
    /// `MutexExt::lock_or_recover`, why this is safe.
    ///
    /// # Returns
    ///
    /// The guard of the read-lock.
    fn read_or_recover(&self) -> RwLockReadGuard<'_, T>;

    /// Locks the lock for writing and recovers it, if it was poisoned. See
    /// `MutexExt::lock_or_recover`, why this is safe.
    ///
    /// # Returns
    ///
    /// The guard of the write-lock.
    fn write_or_recover(&self) -> RwLockWriteGuard<'_, T>;
}

impl<T: ?Sized> RwLockExt<T> for RwLock<T> {
    fn read_or_recover(&self) -> RwLockReadGuard<'_, T> {
        self.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn write_or_recover(&self) -> RwLockWriteGuard<'_, T> {
        self.write().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::thread;

    #[test]
    fn test_lock_or_recover_poisoned_mutex() {
        let mutex = Arc::new(Mutex::new(42));

        let mutex_clone = Arc::clone(&mutex);
        let result = thread::spawn(move || {
            let _guard = mutex_clone.lock_or_recover();
            panic!("poison the mutex");
        })
        .join();

        assert!(result.is_err());
        assert!(mutex.is_poisoned());
        assert_eq!(*mutex.lock_or_recover(), 42);
    }

    #[test]
    fn test_read_and_write_or_recover_poisoned_rwlock() {
        let lock = Arc::new(RwLock::new(42));

        let lock_clone = Arc::clone(&lock);
        let result = thread::spawn(move || {
            let _guard = lock_clone.write_or_recover();
            panic!("poison the lock");
        })
        .join();

        assert!(result.is_err());
        assert!(lock.is_poisoned());
        assert_eq!(*lock.read_or_recover(), 42);
        *lock.write_or_recover() = 43;
        assert_eq!(*lock.read_or_recover(), 43);
    }
}
