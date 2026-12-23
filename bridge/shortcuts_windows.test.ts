// @vitest-environment jsdom
import {beforeEach, expect, test, vi} from "vitest";

import * as commands from "./commands.ts";
import {listen_for_shortcuts} from "./shortcuts.ts";

vi.mock("./commands.ts");

const report_page_event = vi.mocked(commands.report_page_event);

listen_for_shortcuts({is_macos: false, is_windows: true});

beforeEach(() => {
    vi.clearAllMocks();
});

function press(init: KeyboardEventInit): KeyboardEvent {
    const event = new KeyboardEvent("keydown", {
        ctrlKey: true,
        shiftKey: true,
        cancelable: true,
        bubbles: true,
        ...init,
    });
    document.body.dispatchEvent(event);
    return event;
}

test.each([
    ["the letter", {key: "C", code: "KeyC"}],
    ["the letter in another place", {key: "C", code: "KeyI"}],
    ["the place on a Russian keyboard", {key: "С", code: "KeyC"}],
])("the menu gets a shortcut that the page doesn't use: %s", (_, init) => {
    const event = press(init);

    expect(report_page_event).toHaveBeenCalledExactlyOnceWith({
        type: "shortcut",
        shortcut: "copy_address",
    });
    // Otherwise, WebView2 can open its developer tools.
    expect(event.defaultPrevented).toBe(true);
});

test("the page keeps a shortcut that it uses", () => {
    document.body.addEventListener(
        "keydown",
        (event) => {
            event.preventDefault();
        },
        {once: true},
    );

    press({key: "C", code: "KeyC"});

    expect(report_page_event).not.toHaveBeenCalled();
});

test.each([
    ["another letter in that place", {key: "J", code: "KeyC"}],
    ["no Shift", {key: "c", code: "KeyC", shiftKey: false}],
    ["no Control", {key: "C", code: "KeyC", ctrlKey: false}],
    ["Alt too", {key: "C", code: "KeyC", altKey: true}],
    ["the Windows key too", {key: "C", code: "KeyC", metaKey: true}],
])("other keys are for the page: %s", (_, init) => {
    press(init);

    expect(report_page_event).not.toHaveBeenCalled();
});
