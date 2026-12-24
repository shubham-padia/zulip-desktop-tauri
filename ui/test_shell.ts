// Runs the shell in a test. The test has to mock ./commands.ts.

import {vi} from "vitest";

import type {Snapshot} from "../generated/Snapshot.ts";

import * as commands from "./commands.ts";
import {initialize} from "./shell.ts";

type TestShell = {
    show: (snapshot: Snapshot) => void;
    // What happens when the size of something changes.
    resize: () => void;
    // What happens when the window moves to a monitor with other pixels.
    change_pixel_ratio: (ratio: number) => void;
};

export async function start_shell(): Promise<TestShell> {
    // jsdom doesn't lay out pages.
    const resize_callbacks = new Set<() => void>();
    vi.stubGlobal(
        "ResizeObserver",
        class {
            readonly #callback: () => void;

            constructor(callback: () => void) {
                this.#callback = callback;
            }

            observe(): void {
                resize_callbacks.add(this.#callback);
            }

            disconnect(): void {
                resize_callbacks.delete(this.#callback);
            }
        },
    );
    let resolution = new EventTarget();
    vi.stubGlobal("matchMedia", () => {
        resolution = new EventTarget();
        return resolution;
    });
    Element.prototype.scrollIntoView = vi.fn();
    vi.mocked(commands.get_translation).mockResolvedValue({locale: "en", messages: {}});
    await initialize();
    const [show] = vi.mocked(commands.subscribe).mock.lastCall!;
    return {
        show,
        resize() {
            for (const callback of resize_callbacks) {
                callback();
            }
        },
        change_pixel_ratio(ratio) {
            vi.stubGlobal("devicePixelRatio", ratio);
            resolution.dispatchEvent(new Event("change"));
        },
    };
}

// Without the characters that mark where a name starts and ends.
export function plain(content: string): string {
    return content.replaceAll(/[\u{2068}\u{2069}]/gu, "");
}

// The attribute `disabled` would take the focus from the button. jsdom doesn't.
export function is_turned_off(name: string): boolean {
    const {disabled, ariaDisabled} = button(name);
    return ariaDisabled === "true" && !disabled;
}

export function button(name: string): HTMLButtonElement {
    const found = [...document.querySelectorAll("button")].find(
        (each) => plain(each.ariaLabel ?? each.textContent).trim() === name,
    );
    if (found === undefined) {
        throw new Error(`There is no button ${name}`);
    }
    return found;
}

export function text(selector: string): string | undefined {
    const content = document.querySelector(selector)?.textContent;
    return content === undefined ? undefined : plain(content).replaceAll(/\s+/g, " ").trim();
}

// What a screen reader says about the page.
export function announcement(): string {
    return text(".pane > [aria-live=polite]")!;
}

export function press(key: string): void {
    const target = document.activeElement ?? document.body;
    target.dispatchEvent(new KeyboardEvent("keydown", {key, bubbles: true, cancelable: true}));
}

export function type_into(selector: string, value: string): void {
    const input = document.querySelector<HTMLInputElement>(selector)!;
    input.value = value;
    input.dispatchEvent(new Event("input", {bubbles: true}));
}
