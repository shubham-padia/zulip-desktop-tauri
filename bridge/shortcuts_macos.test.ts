// @vitest-environment jsdom
import {beforeEach, expect, test, vi} from "vitest";

import * as commands from "./commands.ts";
import {listen_for_shortcuts} from "./shortcuts.ts";

vi.mock("./commands.ts");

const report_page_event = vi.mocked(commands.report_page_event);

listen_for_shortcuts({is_macos: true, is_windows: false});

beforeEach(() => {
    vi.clearAllMocks();
    document.body.innerHTML = "<textarea></textarea><button></button>";
});

function press(selector: string, init: KeyboardEventInit): KeyboardEvent {
    const event = new KeyboardEvent("keydown", {
        metaKey: true,
        bubbles: true,
        cancelable: true,
        ...init,
    });
    document.querySelector(selector)!.dispatchEvent(event);
    return event;
}

test("Command with an arrow key goes through the history", () => {
    press("button", {key: "ArrowLeft"});
    press("button", {key: "ArrowRight"});

    expect(report_page_event.mock.calls).toEqual([
        [{type: "shortcut", shortcut: "back"}],
        [{type: "shortcut", shortcut: "forward"}],
    ]);
});

test("Command with an arrow key moves the cursor in a text", () => {
    const event = press("textarea", {key: "ArrowLeft"});

    expect(event.defaultPrevented).toBe(false);
    expect(report_page_event).not.toHaveBeenCalled();
});

test("other arrow keys are for the page", () => {
    press("button", {key: "ArrowLeft", metaKey: false});
    for (const modifier of ["altKey", "ctrlKey", "shiftKey"]) {
        press("button", {key: "ArrowLeft", [modifier]: true});
    }

    expect(report_page_event).not.toHaveBeenCalled();
});

test("macOS has its own use for Alt, and for the wheel with Control", () => {
    window.dispatchEvent(new WheelEvent("wheel", {deltaY: -100, ctrlKey: true}));
    window.dispatchEvent(new KeyboardEvent("keydown", {key: "Alt"}));
    window.dispatchEvent(new KeyboardEvent("keyup", {key: "Alt"}));

    expect(report_page_event).not.toHaveBeenCalled();
});

test("Command and + makes the page larger on a keyboard where + needs Shift", () => {
    press("textarea", {key: "=", shiftKey: true});
    expect(report_page_event.mock.calls).toEqual([[{type: "shortcut", shortcut: "zoom_in"}]]);

    // The menu has this one.
    press("textarea", {key: "="});
    press("textarea", {key: "=", shiftKey: true, metaKey: false});
    press("textarea", {key: "=", shiftKey: true, altKey: true});
    expect(report_page_event).toHaveBeenCalledOnce();
});

test("Command with up or down is for the page", () => {
    press("button", {key: "ArrowUp"});
    press("button", {key: "ArrowDown"});

    expect(report_page_event).not.toHaveBeenCalled();
});
