// @vitest-environment jsdom
import {afterEach, beforeAll, beforeEach, expect, test, vi} from "vitest";

import type {OrganizationSnapshot} from "../generated/OrganizationSnapshot.ts";

import * as commands from "./commands.ts";
import {example_organization, example_snapshot} from "./example_state.ts";
import {button, plain, press, start_shell} from "./test_shell.ts";

vi.mock("./commands.ts");

const ROW_HEIGHT = 60;
const LIST_HEIGHT = 200;
const POINTER_ID = 7;
const PRESS_TIME = 5000;

const a = example_organization("a");
const b = example_organization("b");
const c = example_organization("c");

let shell: Awaited<ReturnType<typeof start_shell>>;
let show_frame: ((now: number) => void) | undefined;
const set_pointer_capture = vi.fn();

beforeAll(async () => {
    // jsdom has neither of these.
    Element.prototype.setPointerCapture = set_pointer_capture;
    shell = await start_shell();
});

beforeEach(() => {
    vi.restoreAllMocks();
    vi.stubGlobal("requestAnimationFrame", (callback: (now: number) => void) => {
        show_frame = callback;
        return 0;
    });
    vi.spyOn(performance, "now").mockReturnValue(PRESS_TIME);
    vi.spyOn(document, "hasFocus").mockReturnValue(true);
    window.dispatchEvent(at(0, new Event("focus")));
    vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(ROW_HEIGHT);
    vi.spyOn(Element.prototype, "getBoundingClientRect").mockReturnValue(
        new DOMRect(0, 0, ROW_HEIGHT, LIST_HEIGHT),
    );
    shell.show(example_snapshot(a, b, c));
    vi.clearAllMocks();
});

// Each test starts without a drag and without the click that ends one.
afterEach(() => {
    pointer("pointercancel", 0);
    list().scrollTop = 0;
});

function list(): Element {
    return document.querySelector(".org-list")!;
}

function names(): string[] {
    return [...document.querySelectorAll(".org")].map((each) => plain(each.ariaLabel!));
}

// How far each organization is from its place in the list.
function offsets(): number[] {
    return [...document.querySelectorAll<HTMLElement>(".org")].map(({style}) => {
        const [, y = "0"] = style.translate.split(" ", 2);
        return Number.parseFloat(y);
    });
}

function pointer(type: string, y: number, options: PointerEventInit = {}): void {
    window.dispatchEvent(
        new PointerEvent(type, {
            clientY: y,
            buttons: 1,
            pointerId: POINTER_ID,
            isPrimary: true,
            bubbles: true,
            ...options,
        }),
    );
}

function press_on(
    name: string,
    y: number,
    options: PointerEventInit = {},
    type = "pointerdown",
): void {
    const event = new PointerEvent(type, {
        clientY: y,
        button: 0,
        buttons: 1,
        pointerId: POINTER_ID,
        isPrimary: true,
        bubbles: true,
        ...options,
    });
    button(name).dispatchEvent(at(PRESS_TIME, event));
}

function at(time: number, event: Event): Event {
    Object.defineProperty(event, "timeStamp", {value: time});
    return event;
}

// The browser sends this after each press that ends on the same element, which
// is always so for a captured pointer.
function release_on(name: string, y: number): void {
    pointer("pointerup", y, {buttons: 0});
    button(name).dispatchEvent(new MouseEvent("click", {bubbles: true, detail: 1}));
}

function show_order(...organizations: OrganizationSnapshot[]): void {
    shell.show(example_snapshot(...organizations));
}

test("an organization follows the pointer, and the others make room", () => {
    press_on("a", 30);
    expect(set_pointer_capture).toHaveBeenCalledExactlyOnceWith(POINTER_ID);
    pointer("pointermove", 65);

    expect(offsets()).toEqual([35, -60, 0]);
    expect(button("a").className).toContain("is-dragged");
    expect(button("b").className).not.toContain("is-dragged");
    expect(list().className).toContain("is-reordering");
    // The shortcuts and tooltips would say something wrong.
    expect(names()).toEqual(["a", "b", "c"]);
    expect(button("b").title).toBe("");

    pointer("pointermove", 500);
    expect(offsets()).toEqual([120, -60, -60]);
    pointer("pointermove", -500);
    expect(offsets()).toEqual([0, 0, 0]);
    expect(commands.move_organization).not.toHaveBeenCalled();
});

test("the new order is saved once, and stays on the screen until then", () => {
    press_on("c", 150);
    pointer("pointermove", 40);
    release_on("c", 40);
    // The drag is over, even if the list isn't there yet.
    pointer("pointermove", 90, {buttons: 0});

    expect(commands.move_organization).toHaveBeenCalledExactlyOnceWith("id-of-c", -2);
    expect(commands.activate_organization).not.toHaveBeenCalled();
    expect(offsets()).toEqual([60, 60, -120]);

    // Something else changes in the meantime.
    show_order({...a, unread_count: 1}, b, c);
    expect(offsets()).toEqual([60, 60, -120]);

    show_order(c, a, b);
    expect(offsets()).toEqual([0, 0, 0]);
    expect(list().className).not.toContain("is-reordering");
    expect(button("a").title).toBe("a");
});

test("an organization goes back if the new order can't be saved", async () => {
    const error = new Error("The disk is full");
    vi.mocked(commands.move_organization).mockRejectedValueOnce(error);
    const log = vi.spyOn(console, "error").mockReturnValue(undefined);
    press_on("a", 30);
    pointer("pointermove", 90);
    release_on("a", 90);

    await vi.waitFor(() => {
        expect(offsets()).toEqual([0, 0, 0]);
    });
    expect(log).toHaveBeenCalledExactlyOnceWith(error);
    expect(list().className).not.toContain("is-reordering");
});

test("a press that moves only a little is a click", () => {
    press_on("b", 90);
    pointer("pointermove", 95);
    release_on("b", 95);

    expect(commands.activate_organization).toHaveBeenCalledExactlyOnceWith("id-of-b");
    expect(commands.move_organization).not.toHaveBeenCalled();
    vi.clearAllMocks();

    press_on("b", 90);
    pointer("pointermove", 96);
    release_on("b", 96);

    // It is still in its old place.
    expect(commands.activate_organization).not.toHaveBeenCalled();
    expect(commands.move_organization).not.toHaveBeenCalled();

    // The keyboard can still open it.
    button("b").click();
    expect(commands.activate_organization).toHaveBeenCalledOnce();
});

test.each([
    {name: "right button", options: {button: 2, buttons: 2}},
    {name: "click with Ctrl", options: {ctrlKey: true}},
    {name: "second finger", options: {isPrimary: false}},
])("a $name doesn't start a drag", ({options}) => {
    press_on("a", 30, options);
    pointer("pointermove", 90);

    expect(offsets()).toEqual([0, 0, 0]);
});

test("a drag starts even if the browser thinks that another button is pressed", () => {
    press_on("a", 30, {buttons: 3}, "pointermove");
    pointer("pointermove", 90, {button: -1, buttons: 3});

    expect(offsets()).not.toEqual([0, 0, 0]);
});

test("a pointer that only moves doesn't start a drag", () => {
    press_on("a", 30, {buttons: 0}, "pointermove");
    pointer("pointermove", 90);

    expect(offsets()).toEqual([0, 0, 0]);
});

test("Escape puts an organization back, and does nothing else", () => {
    shell.show({...example_snapshot(a, b, c), view: "settings"});
    press_on("a", 30);
    pointer("pointermove", 90);
    const escape = new KeyboardEvent("keydown", {key: "Escape", bubbles: true, cancelable: true});
    button("a").dispatchEvent(escape);

    expect(offsets()).toEqual([0, 0, 0]);
    expect(list().className).not.toContain("is-reordering");
    // On macOS, it would also leave the full screen.
    expect(escape.defaultPrevented).toBe(true);
    release_on("a", 90);
    expect(commands.move_organization).not.toHaveBeenCalled();
    expect(commands.activate_organization).not.toHaveBeenCalled();
    expect(commands.show_view).not.toHaveBeenCalled();
});

test("an organization goes back if the system takes the pointer", () => {
    press_on("a", 30);
    pointer("pointermove", 90);
    pointer("pointercancel", 90, {buttons: 0});

    expect(offsets()).toEqual([0, 0, 0]);
    expect(commands.move_organization).not.toHaveBeenCalled();
});

test("a drag ends if nobody told that the button is up", () => {
    press_on("a", 30);
    pointer("pointermove", 90);
    pointer("pointermove", 20, {buttons: 0});
    pointer("pointermove", 150);

    expect(commands.move_organization).toHaveBeenCalledExactlyOnceWith("id-of-a", 1);
});

test("a drag ends if the list changes", () => {
    press_on("a", 30);
    pointer("pointermove", 90);
    show_order(a, b);
    pointer("pointermove", 95);

    expect(offsets()).toEqual([0, 0]);
    expect(list().className).not.toContain("is-reordering");

    show_order(a, b, c);
    press_on("a", 30);
    show_order(b, a, c);
    pointer("pointermove", 90);
    expect(offsets()).toEqual([0, 0, 0]);
});

test("a drag ends if the list disappears", () => {
    press_on("a", 30);
    pointer("pointermove", 90);
    const snapshot = example_snapshot(a, b, c);
    snapshot.settings.settings.show_sidebar = false;
    shell.show(snapshot);

    expect(offsets()).toEqual([0, 0, 0]);
});

test.for([60, 144, 240])(
    "the list scrolls as fast on a screen with %i frames per second",
    (frame_rate) => {
        let now = PRESS_TIME;
        const wait = (milliseconds: number): void => {
            const end = now + milliseconds;
            while (now < end - 0.001) {
                now += 1000 / frame_rate;
                show_frame!(now);
            }
        };
        press_on("a", 30);
        pointer("pointermove", 100);
        wait(500);
        expect(list().scrollTop).toBe(0);

        pointer("pointermove", LIST_HEIGHT - 10);
        wait(500);
        const {scrollTop: distance} = list();
        expect(distance).toBeGreaterThanOrEqual(179);
        expect(distance).toBeLessThanOrEqual(181);
        expect(Number.isSafeInteger(distance)).toBe(true);

        pointer("pointermove", 10);
        wait(500);
        expect(Math.abs(list().scrollTop)).toBeLessThanOrEqual(1);
    },
);

test("a drag follows the list when it scrolls", () => {
    press_on("a", 30);
    pointer("pointermove", 60);
    expect(offsets()[0]).toBe(30);

    // The pointer stays where it is.
    list().scrollTop = 20;
    list().dispatchEvent(new Event("scroll"));
    expect(offsets()[0]).toBe(50);
});

test("the menu stays closed during a drag", () => {
    press_on("a", 30);
    pointer("pointermove", 90);
    button("b").dispatchEvent(new MouseEvent("contextmenu", {bubbles: true, button: 2}));

    expect(commands.open_organization_menu).not.toHaveBeenCalled();
});

test("the page gets the keyboard back after a drag", () => {
    const has_focus = vi.spyOn(document, "hasFocus").mockReturnValue(false);
    press_on("a", 30);
    expect(commands.focus_shell).not.toHaveBeenCalled();
    pointer("pointermove", 90);
    expect(commands.focus_shell).toHaveBeenCalledOnce();
    expect(document.activeElement).toBe(button("a"));
    expect(commands.focus_page).not.toHaveBeenCalled();
    release_on("a", 90);
    expect(commands.focus_page).toHaveBeenCalledOnce();
    show_order(b, a, c);
    vi.clearAllMocks();

    // The press itself can give the shell the focus.
    has_focus.mockReturnValue(true);
    window.dispatchEvent(at(PRESS_TIME - 1, new Event("focus")));
    press_on("a", 90);
    pointer("pointermove", 30);
    expect(commands.focus_shell).not.toHaveBeenCalled();
    press("Escape");
    expect(commands.focus_page).toHaveBeenCalledOnce();
    vi.clearAllMocks();

    // The list can change during a drag.
    press_on("a", 90);
    pointer("pointermove", 30);
    show_order(a, b);
    expect(commands.focus_page).toHaveBeenCalledOnce();
});

test("the keyboard stays in the shell if it was there before a drag", () => {
    press_on("a", 30);
    pointer("pointermove", 90);
    release_on("a", 90);

    expect(commands.focus_shell).not.toHaveBeenCalled();
    expect(commands.focus_page).not.toHaveBeenCalled();
});

test("the list stops scrolling when the drag ends", () => {
    press_on("a", 30);
    pointer("pointermove", LIST_HEIGHT - 10);
    press("Escape");
    show_frame!(PRESS_TIME + 500);

    expect(list().scrollTop).toBe(0);
});

test("a press lets the list scroll without moving an organization", () => {
    press_on("a", 30);
    list().scrollTop = 20;
    list().dispatchEvent(new Event("scroll"));

    expect(offsets()).toEqual([0, 0, 0]);
});
