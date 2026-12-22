---
name: pr-description
description: "Write a pull request description following Zulip's guidelines. Use when opening a pull request or revising its title or description."
---

# Pull request descriptions

Fill in `.github/pull_request_template.md`.

A description should:

1. Start with `Fixes: #...` or one clear sentence on the problem.
2. Explain **why** the change is needed.
3. Say how it was tested, with commands a reviewer can re-run, the
   platforms used, and what wasn't tested.
4. Include screenshots for UI changes, in light and dark themes.
5. Call out differences from the plan, open questions and anything you
   are unsure about.

It should not:

- repeat what the diff or the commit messages already say
- claim anything you haven't checked
- sound more certain than the evidence allows

Keep it short enough that a maintainer will read all of it. Zulip asks
the person submitting a PR to have read, understood and tested it.
