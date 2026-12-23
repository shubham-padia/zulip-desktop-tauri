// @vitest-environment jsdom
import {beforeEach, expect, test, vi} from "vitest";

import {listen_for_menu_keys} from "./menu_keys.ts";

const follow_menu_keys = vi.fn<() => void>();

listen_for_menu_keys(follow_menu_keys);

beforeEach(() => {
    vi.clearAllMocks();
});

function press(
    key_code: number,
    options: KeyboardEventInit = {},
    target: EventTarget = window,
): KeyboardEvent {
    const event = new KeyboardEvent("keydown", {bubbles: true, cancelable: true, ...options});
    Object.defineProperty(event, "keyCode", {value: key_code});
    target.dispatchEvent(event);
    return event;
}

test.each([
    ["F11", 122, {}],
    ["Ctrl+2", 50, {ctrlKey: true}],
    ["Ctrl+,", 188, {ctrlKey: true}],
    ["Ctrl+Tab", 9, {ctrlKey: true}],
    ["Ctrl+Shift+M", 77, {ctrlKey: true, shiftKey: true}],
    ["Alt+Left", 37, {altKey: true}],
])("the app follows %s", (_name, key_code, modifiers) => {
    const event = press(key_code, modifiers);

    expect(follow_menu_keys).toHaveBeenCalledOnce();
    expect(event.defaultPrevented).toBe(true);
});

test.each([
    ["a letter", 77, {}],
    ["Shift+F11", 122, {shiftKey: true}],
    ["the Windows key and F11", 122, {metaKey: true}],
    ["Ctrl+Q, which only the menu has", 81, {ctrlKey: true}],
    ["Ctrl+Shift+I, which only the menu has", 73, {ctrlKey: true, shiftKey: true}],
    // AltGr counts as both, and can type any character.
    ["AltGr+M", 77, {ctrlKey: true, altKey: true}],
])("%s is for the page", (_name, key_code, modifiers) => {
    const event = press(key_code, modifiers);

    expect(follow_menu_keys).not.toHaveBeenCalled();
    expect(event.defaultPrevented).toBe(false);
});

test("a key that the page takes is not for the app", () => {
    function take(event: Event): void {
        event.preventDefault();
    }
    document.addEventListener("keydown", take);

    press(122, {}, document);

    document.removeEventListener("keydown", take);
    expect(follow_menu_keys).not.toHaveBeenCalled();
});

test("only the zoom repeats while the user holds the key down", () => {
    press(122, {repeat: true});
    expect(follow_menu_keys).not.toHaveBeenCalled();

    press(187, {ctrlKey: true, repeat: true});
    expect(follow_menu_keys).toHaveBeenCalledOnce();
});
