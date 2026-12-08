//! Coarse, whole-project snapshots in a git repository inside the package.
//! Fine-grained history lives in each Loro document; this is the safety net
//! (and makes "the version I sent to my editor" easy to find).

use git2::{IndexAddOption, Repository, Signature};

use crate::error::CoreError;
use crate::project::Project;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotInfo {
    pub id: String,
    pub message: String,
    pub time: i64,
}

pub struct Snapshots {
    repo: Repository,
}

impl Snapshots {
    pub fn for_project(project: &Project) -> Result<Self, CoreError> {
        let root = project.root();
        let repo = match Repository::open(root) {
            Ok(repo) => repo,
            Err(_) => Repository::init(root)?,
        };
        Ok(Self { repo })
    }

    /// Commits the whole project. Returns `None` when nothing changed.
    pub fn take(&self, message: &str) -> Result<Option<SnapshotInfo>, CoreError> {
        let mut index = self.repo.index()?;
        index.add_all(["*"], IndexAddOption::DEFAULT, None)?;
        index.update_all(["*"], None)?;
        index.write()?;
        let tree_id = index.write_tree()?;
        let tree = self.repo.find_tree(tree_id)?;
        let parent = self.repo.head().ok().and_then(|h| h.peel_to_commit().ok());
        if let Some(parent) = &parent
            && parent.tree_id() == tree_id
        {
            return Ok(None);
        }
        let sig = Signature::now("Nugget", "nugget@localhost")?;
        let parents: Vec<&git2::Commit> = parent.iter().collect();
        let oid = self
            .repo
            .commit(Some("HEAD"), &sig, &sig, message, &tree, &parents)?;
        Ok(Some(SnapshotInfo {
            id: oid.to_string(),
            message: message.to_string(),
            time: sig.when().seconds(),
        }))
    }

    /// Most recent first.
    pub fn list(&self, limit: usize) -> Result<Vec<SnapshotInfo>, CoreError> {
        let mut walk = self.repo.revwalk()?;
        if walk.push_head().is_err() {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for oid in walk.take(limit) {
            let commit = self.repo.find_commit(oid?)?;
            out.push(SnapshotInfo {
                id: commit.id().to_string(),
                message: commit.message().unwrap_or_default().to_string(),
                time: commit.time().seconds(),
            });
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::CreateOptions;

    #[test]
    fn snapshots_skip_when_unchanged() {
        let dir = std::env::temp_dir().join(format!("nugget-snap-{}", ulid::Ulid::generate()));
        let project = Project::create(
            dir.join("Book"),
            CreateOptions {
                title: "Book".into(),
                author: String::new(),
                template: "nonfiction".into(),
                use_parts: true,
                ..Default::default()
            },
        )
        .unwrap();
        let snaps = Snapshots::for_project(&project).unwrap();
        assert!(snaps.take("first").unwrap().is_some());
        assert!(snaps.take("again").unwrap().is_none());
        assert_eq!(snaps.list(10).unwrap().len(), 1);
        std::fs::remove_dir_all(dir).ok();
    }
}
