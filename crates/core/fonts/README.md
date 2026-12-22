# Zulip Count

The digits and the plus sign of Source Sans 3 Semibold 3.052, for the
count of unread messages on an icon. The license doesn't let a changed
font keep the name Source. To make it again, with
[fontTools](https://github.com/fonttools/fonttools):

1. Run `pyftsubset SourceSans3-Semibold.ttf --unicodes=U+0030-0039,U+002B
--layout-features= --no-hinting --notdef-outline`.
2. Replace the family, full and PostScript names.
