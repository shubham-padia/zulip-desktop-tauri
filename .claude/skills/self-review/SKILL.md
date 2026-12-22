---
name: self-review
description: "Self-review checklist. Use when you believe a commit series is complete, before asking for a review or opening a PR."
---

# Self-review

Review the series the way a Zulip maintainer would, before anyone else
spends time on it.

## 1. Check the commits

Run `tools/check-commits <base> tools/check`. A green tip
doesn't show that the commits in the middle pass.

## 2. Review

If you have the `/code-review` skill, run it at high effort on the
commit range, and start from its findings.

Then read each commit with `git show --color-moved`, oldest first, and write down
what you find before you look at your own notes. Look for:

- **The closest existing example.** Compare with the most similar
  feature here. Each difference needs a reason.
- **Trust boundaries.** Trace each value that comes from a server, a web
  page, IPC or a settings file to where it is validated.
- **Tests.** Would each test fail without the change? Which cases have
  no test?
- **Comments and commit messages.** Keep only comments that explain a
  non-obvious "why" and describe the code as it is now. Check each claim
  in the commit messages against the diff.
- **Commit structure.** Can a commit be split? Does a later commit fix,
  move or remove something from an earlier one?

## 3. Report

List the problems, most serious first: security and behavior bugs, then
missing tests, then documentation, then the rest. For each, give the
commit, `path:line`, the problem in one sentence, and how you know (the
grep, the code path, or an input that breaks it). If a commit message
explains a choice, ask about it instead of reporting it as a bug.

Then fix what you find, in the commit it belongs to (see `git-rebase`).

## 4. Checklist

- [ ] Does everything that was asked, or says what is left out
- [ ] Each commit is a minimal coherent idea and passes alone
- [ ] Names are clear and greppable
- [ ] Error handling and security checks arrive with the code
- [ ] No debugging code or unrelated edits remain
- [ ] User-facing strings are tagged for translation
- [ ] Error messages are clear and tell the user what to do
- [ ] UI changes went through `visual-check`
- [ ] macOS, Windows and Linux are tested, or the gaps are named
- [ ] Documentation and AGENTS.md match the new behavior
- [ ] The description says how it was tested and what wasn't
