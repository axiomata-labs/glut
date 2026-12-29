//! What the owner lent a session from outside its folder — folders beside it, documents and what reads them —, for one
//! that does part of its work: that one has the same, and nothing more.

use std::sync::Arc;

use glut::Toolbox;
use glut::documents::Given;
use glut::folders::Folder;
use glut::plugins::documents::Readers;

#[derive(Debug, Clone, Default)]
pub struct Lent {
    folders: Vec<Folder>,
    documents: Vec<Given>,
    readers: Option<Arc<Readers>>,
}

impl Lent {
    /// What the session of `tools` has now.
    pub fn of(tools: &Toolbox) -> Self {
        Self {
            folders: tools.folders().list(),
            ..Self::to_a_copy(tools)
        }
    }

    /// What of it goes to one that works in a copy: no folder, for all it writes stays in that copy.
    pub fn to_a_copy(tools: &Toolbox) -> Self {
        Self {
            folders: Vec::new(),
            documents: tools.documents().list(),
            readers: tools.documents().readers().cloned(),
        }
    }

    /// Lends it to the session of `tools` too: one that has readers of its own keeps those.
    pub fn give(self, tools: &Toolbox) {
        for folder in self.folders {
            // Checked when the owner gave it; the tools check it again as they reach it, and one that went meanwhile is
            // none to read.
            let _ = tools.folders().add(folder);
        }
        for given in self.documents {
            tools.documents().add(given);
        }
        if let Some(readers) = self.readers {
            tools.documents().read_by(readers);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_is_lent_the_documents_and_no_folder() {
        let dir = std::env::temp_dir().join(format!("glut-app-lent-{}", std::process::id()));
        glut::own::goes_with_the_test(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("beside")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let (parts, _) = crate::session::for_tests();
        let folder = glut::folders::check("../beside", &dir.join("home"), &dir.join("home"), &[]);
        let folder = folder.unwrap();
        parts.tools.folders().add(folder).unwrap();
        let given = glut::documents::keep(&dir, b"one", "Bill.pdf").unwrap();
        parts.tools.documents().add(given);
        crate::plugins::testing::reads(&parts.tools, &dir, &["read-pdf"]);

        for (lent, folders) in [
            (Lent::of(&parts.tools), 1),
            (Lent::to_a_copy(&parts.tools), 0),
        ] {
            let tools = Toolbox::new();
            lent.give(&tools);
            assert_eq!(tools.folders().list().len(), folders);
            assert_eq!(tools.documents().read("Bill.pdf").unwrap(), b"one");
            assert!(tools.documents().readers().is_some());
        }
    }
}
