//! Constraints shared by every retriever: file type, extension, modified-time range, folder.

use crate::discovery::Category;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filter {
    pub categories: Vec<Category>,
    pub exts: Vec<String>,
    /// Unix seconds, inclusive start and exclusive end.
    pub modified_from: Option<i64>,
    pub modified_to: Option<i64>,
    /// Only files whose path starts with this folder (a project, a root).
    pub under: Option<String>,
}

impl Filter {
    pub fn is_empty(&self) -> bool {
        *self == Filter::default()
    }
}
