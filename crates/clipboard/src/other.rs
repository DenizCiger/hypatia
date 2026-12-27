//! Not there yet: what is copied stays in Hypatia.

use crate::Contents;
use std::path::PathBuf;

#[derive(Default)]
pub struct Clipboard;

impl Clipboard {
    pub fn offer(&mut self, _: Contents) -> bool {
        false
    }

    pub fn is_ours(&self) -> bool {
        false
    }

    pub fn kinds(&mut self) -> Vec<String> {
        vec![]
    }

    pub fn read(&mut self, _: &str, _: usize) -> Option<Vec<u8>> {
        None
    }

    pub fn files(&mut self, _: &[String], _: usize) -> Vec<PathBuf> {
        vec![]
    }

    pub fn pointer(&mut self) -> Option<(f32, f32)> {
        None
    }
}
