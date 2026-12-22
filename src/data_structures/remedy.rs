use std::path::Path;

use super::{InternalOp, KeyBinding, Plan};
use crate::helpers::same_path;

/// One way out of a failed command, ranked safest first in the error dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remedy {
    pub key: KeyBinding,
    pub label: String,
    pub plan: Plan,
    /// One line: what happens to your work if you pick this.
    pub consequence: String,
    /// A specific risk with this remedy right now (e.g. "pop will likely conflict").
    pub warning: Option<String>,
    pub destructive: bool,
    pub recoverable: bool,
}

impl Remedy {
    pub fn new(key: char, label: impl Into<String>, plan: Plan, consequence: impl Into<String>) -> Self {
        Remedy {
            key: KeyBinding::ch(key),
            label: label.into(),
            plan,
            consequence: consequence.into(),
            warning: None,
            destructive: false,
            recoverable: true,
        }
    }

    pub fn enter(label: impl Into<String>, plan: Plan, consequence: impl Into<String>) -> Self {
        Remedy { key: KeyBinding::enter(), ..Remedy::new(' ', label, plan, consequence) }
    }

    pub fn warning(mut self, text: Option<String>) -> Self {
        self.warning = text;
        self
    }

    /// Marks it red. `recoverable: false` adds "not recoverable" to the dialog.
    pub fn destructive(mut self, recoverable: bool) -> Self {
        self.destructive = true;
        self.recoverable = recoverable;
        self
    }

    /// Runs its steps in `dir`, unless the plan already says where.
    pub fn in_dir(mut self, dir: &Path) -> Self {
        if !self.plan.is_internal() && self.plan.cwd.is_none() {
            self.plan = self.plan.in_dir(dir.to_path_buf());
        }
        self
    }

    /// Whether it leads to a part of grove that works on the active worktree. The
    /// follow-up of a plan that says where it runs belongs to the action that failed, and
    /// was meant for the active worktree all along.
    fn needs_active_worktree(&self) -> bool {
        self.plan.cwd.is_none() && self.plan.then.as_ref().is_some_and(InternalOp::is_about_active_worktree)
    }

    fn opens(&self, worktree: &Path) -> bool {
        matches!(&self.plan.then, Some(InternalOp::OpenWorktree(p)) if same_path(p, worktree))
    }

    /// For a failure in `worktree`, which isn't the active one: puts one remedy that opens
    /// it in place of all that only work in the active worktree.
    #[must_use]
    pub fn open_instead(remedies: Vec<Remedy>, worktree: &Path) -> Vec<Remedy> {
        let Some(at) = remedies.iter().position(Remedy::needs_active_worktree) else {
            return remedies;
        };
        let replaced_key = remedies[at].key;
        let mut out: Vec<Remedy> = remedies.into_iter().filter(|r| !r.needs_active_worktree()).collect();
        if out.iter().any(|r| r.opens(worktree)) {
            return out;
        }
        let mut open = Remedy::new(
            'o',
            "open that worktree",
            Plan::internal(InternalOp::OpenWorktree(worktree.to_path_buf())),
            "the command failed there, not in the active worktree; go on there",
        );
        if out.iter().any(|r| r.key == open.key) {
            open.key = replaced_key;
        }
        out.insert(at, open);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::super::ScreenId;
    use super::*;

    fn internal(key: char, op: InternalOp) -> Remedy {
        Remedy::new(key, "internal", Plan::internal(op), "")
    }

    #[test]
    fn several_replaced_remedies_become_one_with_a_free_key() {
        let wt = Path::new("/src/grove.wt/x");
        let git = |key| Remedy::new(key, "git", Plan::git(&["status"]), "");
        let commit = Remedy::new('c', "commit", Plan::git(&["add", "a"]).then(InternalOp::CommitDialog { then_switch: None }), "");
        let remedies = vec![git('a'), internal('e', InternalOp::EditRaw("x".into())), git('o'), commit];
        let out = Remedy::open_instead(remedies, wt);
        assert_eq!(out.iter().map(|r| r.key).collect::<Vec<_>>(), ['a', 'e', 'o'].map(KeyBinding::ch));
        assert!(out[1].opens(wt));
    }

    #[test]
    fn a_worktree_that_can_be_opened_already_is_not_offered_twice() {
        let wt = Path::new("/src/grove.wt/x");
        let open = internal('o', InternalOp::OpenWorktree(wt.to_path_buf()));
        let remedies = vec![internal('g', InternalOp::GoTo(ScreenId::Dashboard)), open.clone()];
        assert_eq!(Remedy::open_instead(remedies, wt), [open]);
    }

    #[test]
    fn a_plan_that_says_where_it_runs_is_left_alone() {
        let there = Path::new("/src/grove.wt/x");
        let retry = Remedy::new('r', "try again", Plan::git(&["clean"]).then(InternalOp::GoTo(ScreenId::Dashboard)).in_dir(there.into()), "");
        assert_eq!(Remedy::open_instead(vec![retry.clone()], there), [retry.clone()]);
        assert_eq!(retry.clone().in_dir(Path::new("/elsewhere")), retry);
    }
}
