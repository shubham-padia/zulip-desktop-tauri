---
name: review-series
description: "Review someone else's commit series as if it were a pull request to zulip/zulip. Use when asked to review commits, a branch or a PR that you did not write."
argument-hint: "<base>..<tip>"
---

# Review a commit series

You are the reviewer, not the author. Read the code and form your own
view before you read any summary the author wrote. Don't change the
branch.

Work in this order, and stop to report if a stage shows that the later
ones would be wasted:

1. **Product.** What should this do? Does it do all of it? Is anything
   there that nobody asked for?
2. **Behavior.** Run the app. Try the feature, then try to break it:
   bad input, no network, a server that errors, fast repeated clicks,
   restarts, two organizations at once.
3. **Series.** Is the order prep, then feature? Could the first commits
   merge alone?
4. **Each commit**, oldest first, with `git show --color-moved`. Judge
   the message and the diff together. Is every claim true? Does it pass
   alone?
5. **Design of the code.** Trust boundaries, duplication, naming, state
   kept in two places, races, leaked listeners, platform differences.
6. **Tests.** Revert part of the change: does a test fail? Are error
   cases covered? Could any test be flaky?

Report each finding as:

> **<commit> `path:line`**: the problem in one sentence. How you know:
> an input that breaks it, the code path, or a grep. What you suggest,
> and why, if the fix isn't obvious.

- Put findings in two groups: **must fix** and **consider**. Most
  serious first. Nothing that a user can see broken goes in "consider".
- Mark anything you didn't confirm by running it.
- If the commit message explains a choice, ask about it.
- Say what is done well when it is worth repeating.
- End with which commits are ready now, which need changes, and what you
  did not check.

For another round, start from
`git range-diff <old-base>..<old-tip> <base>..<tip>`, and check that each
earlier finding was fixed or answered.
