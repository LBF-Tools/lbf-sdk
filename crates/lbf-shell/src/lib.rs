// SPDX-License-Identifier: MIT
//! Explorer integration helpers.
//!
//! * [`module`]: DLL-wide object/lock counting for `DllCanUnloadNow`, and a
//!   panic guard for every COM entry point (a panic must never take down Explorer).
//! * [`dataobject`]: file paths from an `IDataObject` (`CF_HDROP`).
//! * [`register`]: per-user (HKCU) registration of in-proc servers, property-sheet
//!   handlers and static verbs — no administrator rights needed.

pub mod dataobject;
pub mod defaults;
pub mod module;
pub mod preview;
pub mod register;

pub use windows_core::GUID;
