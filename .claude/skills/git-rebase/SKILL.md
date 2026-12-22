---
name: git-rebase
description: "Fold fixes into earlier commits, reorder, split or reword commits without an interactive editor. Use when a commit that isn't the latest needs to change."
---

# Rewriting history without an editor

Fix a mistake in the commit that introduced it, never in a new commit
on top.

- **The latest commit:** `git commit --amend`.
- **An earlier commit:**

  ```bash
  git commit --fixup=<hash>
  GIT_SEQUENCE_EDITOR=true git rebase -i --autosquash <base>
  ```

- **Reorder or drop:** write the todo list to a file, then run
  `GIT_SEQUENCE_EDITOR='cp /tmp/todo' git rebase -i <base>`.
- **Reword an earlier commit:** put the new message in a file, then run
  `git commit --allow-empty --fixup=reword:<hash>` with
  `GIT_EDITOR='cp /tmp/message'`, and autosquash as above. The first
  line of the file must be `amend! ` followed by the old summary, then a
  blank line, then the full new message.
- **Split a commit:** mark it `edit` in the todo list, run
  `git reset HEAD^`, and commit the parts with `git add <file>`.

Before you start, save the old tip: `git branch -f backup/<topic>`.
Afterwards:

1. `git range-diff <base>..backup/<topic> <base>..HEAD` shows only what you
   meant to change.
2. `tools/check-commits <base> tools/check` passes for every commit.
3. If the branch was pushed, fetch first and check that nobody else has
   pushed. Then use `git push --force-with-lease`.
