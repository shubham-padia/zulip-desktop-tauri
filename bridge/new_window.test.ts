// @vitest-environment jsdom
import {beforeAll, beforeEach, expect, test, vi} from "vitest";

import {watch_new_window_clicks} from "./new_window.ts";

const address = "https://example.org/page";
const open = vi.spyOn(window, "open").mockReturnValue(null);

beforeAll(() => {
    watch_new_window_clicks(false);
});

beforeEach(() => {
    open.mockClear();
});

// Returns whether the page follows the link itself.
function click(link: string, options: MouseEventInit): boolean {
    document.body.innerHTML = link;
    const target = document.querySelector("b")!;
    const type = options.button === undefined ? "click" : "auxclick";
    return target.dispatchEvent(
        new MouseEvent(type, {bubbles: true, cancelable: true, ...options}),
    );
}

test.each<[string, MouseEventInit]>([
    ["the middle button", {button: 1}],
    ["Ctrl", {ctrlKey: true}],
    ["Shift", {shiftKey: true}],
])("a link opens in a new window with %s", (_name, options) => {
    expect(click(`<a href="${address}"><b>Link</b></a>`, options)).toBe(false);

    expect(open.mock.calls).toEqual([[address, "_blank", "noopener"]]);
});

test.each<[string, string, MouseEventInit]>([
    ["a normal click", '<a href="#narrow"><b>Link</b></a>', {}],
    ["the right button", '<a href="#narrow"><b>Link</b></a>', {button: 2}],
    ["the right button with Ctrl", '<a href="#narrow"><b>Link</b></a>', {button: 2, ctrlKey: true}],
    ["a download", `<a href="${address}" download><b>File</b></a>`, {ctrlKey: true}],
    ["a link that runs a script", `<a href="javascript:;"><b>Button</b></a>`, {ctrlKey: true}],
    ["something else than a link", "<b>Text</b>", {ctrlKey: true}],
])("%s is left to the page", (_name, link, options) => {
    click(link, options);

    expect(open).not.toHaveBeenCalled();
});

test("the web app can handle a click itself", () => {
    const handle = (event: MouseEvent): void => {
        event.preventDefault();
    };
    document.addEventListener("click", handle);
    click(`<a href="${address}"><b>Link</b></a>`, {ctrlKey: true});
    document.removeEventListener("click", handle);

    expect(open).not.toHaveBeenCalled();
});
