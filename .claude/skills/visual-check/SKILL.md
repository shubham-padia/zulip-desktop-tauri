---
name: visual-check
description: "Verify a UI change by running the app and looking at screenshots. Use after any change to HTML, CSS, templates, windows, menus or the tray."
---

# Visual check

Look at the running app. Reading the CSS is not a visual check.

1. Start the app with a throwaway profile (see AGENTS.md), never the
   developer's real one.
2. Take a screenshot of each state you changed, plus the closest similar
   element in the Zulip web app.
3. Read each screenshot. Measure alignment with
   `getBoundingClientRect()`; don't judge it by eye.
4. Check every item below that applies, and report what you saw.

**Every state:** rest, hover, active, keyboard focus, disabled, loading,
empty, error, very long text, one item, many items.

**Every setting:** light and dark themes; smallest and largest window;
100%, 125% and 200% scaling; strings 1.5 times longer and half as long;
right-to-left text.

**Every input:** use it with the keyboard alone, with focus always
visible. Check that each icon-only button has a label and a tooltip.

For before-and-after comparisons, run the same steps on both commits.
Wait for a condition, such as a visible element, never for a fixed time.
Don't commit screenshots or one-off scripts.
