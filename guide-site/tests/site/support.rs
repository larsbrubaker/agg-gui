//! A throwaway guide folder for the tests: write some pages, build the site,
//! and look at what came out or what was refused.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use agg_gui_guide_site::{generate, GuideError};

/// A temporary folder holding a guide (`guide/`) and its site (`site/`),
/// removed when dropped.
pub struct TempGuide {
    root: PathBuf,
}

impl TempGuide {
    pub fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "agg-gui-guide-site-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("guide")).expect("create the guide folder");
        Self { root }
    }

    /// Add a file to the guide.
    pub fn with(self, name: &str, text: &str) -> Self {
        let path = self.root.join("guide").join(name);
        fs::create_dir_all(path.parent().expect("a file has a parent")).expect("create folders");
        fs::write(path, text).expect("write a guide file");
        self
    }

    pub fn site_dir(&self) -> PathBuf {
        self.root.join("site")
    }

    pub fn build(&self) -> Result<Vec<String>, GuideError> {
        generate(&self.root.join("guide"), &self.site_dir())
    }

    /// A file of the built site.
    pub fn output(&self, name: &str) -> String {
        fs::read_to_string(self.site_dir().join(name))
            .unwrap_or_else(|e| panic!("read {name} from the site: {e}"))
    }
}

impl Drop for TempGuide {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
