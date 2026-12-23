// @vitest-environment jsdom
import {expect, test, vi} from "vitest";

import * as commands from "./commands.ts";
import {watch_full_screen} from "./full_screen.ts";

vi.mock("./commands.ts");

test("the app learns when a video starts and ends to fill the screen", () => {
    watch_full_screen();
    for (const element of [document.createElement("video"), null]) {
        Object.defineProperty(document, "fullscreenElement", {value: element, configurable: true});
        document.dispatchEvent(new Event("fullscreenchange"));
    }

    expect(vi.mocked(commands.report_page_event).mock.calls).toEqual([
        [{type: "full_screen", is_full_screen: true}],
        [{type: "full_screen", is_full_screen: false}],
    ]);
});
