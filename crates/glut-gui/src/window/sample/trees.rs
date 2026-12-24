//! The samples of a session in a worktree of its own: the questions before its work is taken over, before its agent is
//! asked to commit, and before the worktree goes.

use glut_app::worktree::{Look, Repo, Standing, Tree};

use super::*;
use crate::window::commands::Question;
use crate::window::trees::{Asks, Leaves};

const NAME: &str = "Translate the help texts into French";
const BRANCH: &str = "glut/translate-the-help-texts-into";

/// The question `page` is about, over the conversation.
pub fn pose(view: &mut GlutWindow, page: &str, project: &Path, cx: &mut Context<GlutWindow>) {
    let (takes, uncommitted, ahead) = match page {
        "tree-take" => (true, 0, 3),
        "tree-commit" => (true, 2, 1),
        "tree-drop" => (false, 2, 1),
        "tree-stray" => (true, 0, 2),
        "tree-merge" => (true, 0, 3),
        "tree-delete" => (false, 2, 1),
        _ => return,
    };
    let common = project.join(".git");
    let tree = Tree {
        place: project.with_file_name("nordlicht-glut-translate"),
        branch: BRANCH.into(),
        git_dir: common.join("worktrees/nordlicht-glut-translate"),
        repo: Repo {
            top: project.to_owned(),
            common,
        },
        into: Some("main".into()),
        cloned: false,
    };
    let standing = Standing { uncommitted, ahead };
    let look = Look {
        standing,
        lost: standing,
        strayed: (page == "tree-stray").then(|| "feature/french".into()),
        ignored: match page {
            "tree-take" | "tree-delete" => vec![".env".into(), "data/cache.db".into()],
            _ => Vec::new(),
        },
        mark: 0,
    };
    let leaves = Leaves::of(String::new(), NAME, project.to_owned(), tree, look, takes);
    if let Ok(mut leaves) = leaves {
        if page == "tree-merge" {
            let files = ["src/texts/fr.rs", "src/help.rs"].map(String::from);
            leaves = leaves.asking(Asks::Merge(files.into()));
        } else if page == "tree-delete" {
            leaves = leaves.asking(Asks::Delete);
        }
        view.ask_owner(Question::Tree(Box::new(leaves)));
    }
    cx.notify();
}
