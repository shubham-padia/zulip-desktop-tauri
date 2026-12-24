---
paths:
  - "**/*.css"
  - "**/*.html"
  - "ui/**"
---

# UI and CSS

The app's own UI (organization switcher, settings, dialogs, error pages)
should look like part of the Zulip web app, and be the same in the
Electron and Tauri apps.

- `ui/design/` has the styles that both apps share. Change these files in
  both repositories. What only this app needs goes into `ui/shell.css`.
- Use the design tokens in `tokens.css`. Other CSS has no colors of its
  own, except for shades of black and white.
- Define each color once, with `light-dark()`. Don't add a separate
  dark-theme override.
- The shared styles use `px`, but container queries need `em`. WebKitGTK
  compares `px` wrongly there if the text of the system is larger.
- Check that nothing is cut off with large text, at 200% scaling and with
  long words.
- Select by class, in kebab-case (`.organization-button`). Select by tag
  only inside of a component's class, and never by ID.
- Reuse an existing component before adding one. When you change shared
  CSS, `git grep` for everything that uses it.
- No inline styles, except for values computed at run time.
- Build HTML with the `html` template of lit-html, which escapes text.
  Never use `innerHTML`, or a directive of lit-html that does.
- Buttons are `<button>`, links are `<a>`. An icon-only button needs an
  `aria-label` and a tooltip with the same text. A decorative icon needs
  `aria-hidden="true"`.
- Truncate long names with CSS `text-overflow`, not by counting
  characters.
- Run the `visual-check` skill before you call a UI change done.

## Strings

- Tag every string a user can see, including menus, notifications,
  dialogs and errors.
- Pass a literal to the translation function, with ICU placeholders and
  plurals. Never join translated pieces.
- Use sentence case, and include the final punctuation in the string.
- Follow Zulip's words: "organization", "channel", "direct message",
  "Log in".
- Say what went wrong with "couldn't" or "can't", and what helps against
  it. Leave out "please". The log has "could not".
