// @vitest-environment jsdom
import {beforeEach, expect, test, vi} from "vitest";

import * as commands from "./commands.ts";
import {listen_for_shortcuts} from "./shortcuts.ts";

vi.mock("./commands.ts");

const report_page_event = vi.mocked(commands.report_page_event);

listen_for_shortcuts({is_macos: false, is_windows: false});

beforeEach(() => {
    vi.clearAllMocks();
});

function shortcuts_after(...events: Event[]): string[] {
    for (const event of events) {
        window.dispatchEvent(event);
    }
    return report_page_event.mock.calls.map(([event]) =>
        event.type === "shortcut" ? event.shortcut : event.type,
    );
}

test("keys that the menu can't have are shortcuts", () => {
    const shortcuts = shortcuts_after(
        new KeyboardEvent("keydown", {key: "F5"}),
        new KeyboardEvent("keydown", {key: "F6"}),
        new KeyboardEvent("keydown", {key: "+", ctrlKey: true}),
        new KeyboardEvent("keydown", {key: "+", code: "NumpadAdd", ctrlKey: true}),
        new KeyboardEvent("keydown", {key: "-", code: "NumpadSubtract", ctrlKey: true}),
        new KeyboardEvent("keydown", {key: "0", code: "Numpad0", ctrlKey: true}),
    );

    expect(shortcuts).toEqual([
        "reload_all",
        "focus_rail",
        "zoom_in",
        "zoom_in",
        "zoom_out",
        "reset_zoom",
    ]);
});

test("other keys are for the page", () => {
    const shortcuts = shortcuts_after(
        new KeyboardEvent("keydown", {key: "+"}),
        new KeyboardEvent("keydown", {key: "0", code: "Numpad0"}),
        new KeyboardEvent("keydown", {key: "F6", altKey: true}),
        // The menu has this one.
        new KeyboardEvent("keydown", {key: "=", ctrlKey: true}),
        // AltGr counts as both on Windows, and can type any character.
        new KeyboardEvent("keydown", {key: "+", ctrlKey: true, altKey: true}),
    );

    expect(shortcuts).toEqual([]);
});

test("a pinch on a trackpad zooms as slowly as the wheel", () => {
    const pinch = Array.from(
        {length: 9},
        () => new WheelEvent("wheel", {deltaY: -10, ctrlKey: true}),
    );

    expect(shortcuts_after(...pinch)).toEqual(["zoom_in", "zoom_in"]);
    // The next test starts from nothing.
    window.dispatchEvent(new WheelEvent("wheel", {deltaY: 1}));
});

test("the wheel zooms only with Ctrl", () => {
    const shortcuts = shortcuts_after(
        new WheelEvent("wheel", {deltaY: -100}),
        new WheelEvent("wheel", {deltaY: -100, ctrlKey: true}),
        new WheelEvent("wheel", {deltaY: 100, ctrlKey: true}),
    );

    expect(shortcuts).toEqual(["zoom_in", "zoom_out"]);
});

test("each turn of the wheel starts from nothing", () => {
    const small_step = (ctrlKey: boolean): WheelEvent =>
        new WheelEvent("wheel", {deltaY: -30, ctrlKey});

    expect(shortcuts_after(small_step(true), small_step(false), small_step(true))).toEqual([]);
    window.dispatchEvent(small_step(false));
});

test("the page doesn't also use what the app uses", () => {
    for (const [event, is_used] of [
        [new KeyboardEvent("keydown", {key: "F5", cancelable: true}), true],
        [new KeyboardEvent("keydown", {key: "a", cancelable: true}), false],
        // The page would scroll, already before there is enough for a zoom.
        [new WheelEvent("wheel", {deltaY: 1, ctrlKey: true, cancelable: true}), true],
        [new WheelEvent("wheel", {deltaY: 1, cancelable: true}), false],
    ] as const) {
        window.dispatchEvent(event);
        expect(event.defaultPrevented).toBe(is_used);
    }
});

test("Command with an arrow key does nothing on other systems", () => {
    expect(
        shortcuts_after(new KeyboardEvent("keydown", {key: "ArrowLeft", metaKey: true})),
    ).toEqual([]);
});

test("only Alt on its own shows the menu bar", () => {
    const alt_down = new KeyboardEvent("keydown", {key: "Alt"});
    const alt_up = new KeyboardEvent("keyup", {key: "Alt"});

    expect(shortcuts_after(alt_down, new KeyboardEvent("keydown", {key: "p"}), alt_up)).toEqual([]);
    // Alt lets the user select the text of a link with the mouse.
    const alt_again = new KeyboardEvent("keydown", {key: "Alt", repeat: true});
    expect(shortcuts_after(alt_down, new Event("pointerdown"), alt_again, alt_up)).toEqual([]);
    // Alt+Tab goes to another app and back.
    expect(shortcuts_after(alt_down, new Event("blur"), alt_up)).toEqual([]);
    for (const modifier of ["ctrlKey", "metaKey", "shiftKey"]) {
        const alt_down_with_modifier = new KeyboardEvent("keydown", {key: "Alt", [modifier]: true});
        expect(shortcuts_after(alt_down_with_modifier, alt_up)).toEqual([]);
    }
    expect(shortcuts_after(alt_down, alt_up)).toEqual(["show_menu_bar"]);
});
