// @vitest-environment jsdom
import {expect, test, vi} from "vitest";

import * as commands from "./commands.ts";
import {replace_print} from "./print.ts";

vi.mock("./commands.ts");

test("the app prints the page, with margins", () => {
    replace_print();
    window.print();

    const [style_sheet] = document.adoptedStyleSheets;
    expect(style_sheet?.cssRules[0]?.cssText).toContain("margin: 1.5cm");
    expect(vi.mocked(commands.report_page_event).mock.calls).toEqual([
        [{type: "shortcut", shortcut: "print"}],
    ]);
});
