// @vitest-environment jsdom
import {beforeEach, expect, test} from "vitest";

import {keep_clipboard} from "./empty_copy.ts";

keep_clipboard();

beforeEach(() => {
    window.getSelection()!.removeAllRanges();
    document.body.innerHTML = "<p>Some text</p><textarea></textarea>";
});

// Returns whether the web view itself still does something.
function press(init: KeyboardEventInit, selector = "p"): boolean {
    const event = new KeyboardEvent("keydown", {bubbles: true, cancelable: true, ...init});
    return document.querySelector(selector)!.dispatchEvent(event);
}

test("copying nothing keeps what was copied before", () => {
    expect(press({key: "c", ctrlKey: true})).toBe(false);
    expect(press({key: "C", code: "KeyC", ctrlKey: true})).toBe(false);
    expect(press({key: "Insert", ctrlKey: true})).toBe(false);
    // Cyrillic
    expect(press({key: "с", code: "KeyC", ctrlKey: true})).toBe(false);

    window.getSelection()!.collapse(document.querySelector("p"));
    expect(press({key: "c", ctrlKey: true})).toBe(false);
});

test("a selected text can be copied", () => {
    window.getSelection()!.selectAllChildren(document.querySelector("p")!);

    expect(press({key: "c", ctrlKey: true})).toBe(true);
});

test("other keys are for the page", () => {
    expect(press({key: "c"})).toBe(true);
    expect(press({key: "c", ctrlKey: true, shiftKey: true})).toBe(true);
    // Dvorak
    expect(press({key: "j", code: "KeyC", ctrlKey: true})).toBe(true);
    // The selection of a page doesn't tell what is selected in there.
    expect(press({key: "c", ctrlKey: true}, "textarea")).toBe(true);
});
