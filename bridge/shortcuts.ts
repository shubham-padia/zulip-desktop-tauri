import type {PageShortcut} from "../generated/PageShortcut.ts";

import {log_failure} from "./background.ts";
import * as commands from "./commands.ts";

function shortcut_for_key(event: KeyboardEvent): PageShortcut | undefined {
    if (event.key === "F5") {
        return "reload_all";
    }
    // The Tab key never leaves the page. The web app doesn't use this key, and
    // browsers use it for the same.
    if (
        event.key === "F6" &&
        !event.altKey &&
        !event.ctrlKey &&
        !event.metaKey &&
        !event.shiftKey
    ) {
        return "focus_rail";
    }
    if (event.altKey || !(event.ctrlKey || event.metaKey)) {
        return undefined;
    }
    switch (event.code) {
        case "Numpad0":
            return "reset_zoom";
        case "NumpadAdd":
            return "zoom_in";
        case "NumpadSubtract":
            return "zoom_out";
        default:
            return event.key === "+" ? "zoom_in" : undefined;
    }
}

function is_in_text(event: Event): boolean {
    const [target] = event.composedPath();
    return (
        target instanceof HTMLElement &&
        (target.isContentEditable || target.matches("input, select, textarea"))
    );
}

// In a text, these keys move the cursor to the start or the end of the line.
function macos_history_shortcut(event: KeyboardEvent): PageShortcut | undefined {
    if (
        !event.metaKey ||
        event.altKey ||
        event.ctrlKey ||
        event.shiftKey ||
        event.defaultPrevented ||
        is_in_text(event)
    ) {
        return undefined;
    }
    switch (event.key) {
        case "ArrowLeft":
            return "back";
        case "ArrowRight":
            return "forward";
        default:
            return undefined;
    }
}

// Two fingers on a trackpad send many small steps, and a mouse sends large
// ones.
const WHEEL_DISTANCE_PER_ZOOM = 40;

// The shortcuts of zulip-desktop that the app's menu can't have.
export function listen_for_shortcuts(is_macos: boolean): void {
    function report(event: Event, shortcut: PageShortcut): void {
        event.preventDefault();
        void log_failure(commands.report_page_event({type: "shortcut", shortcut}));
    }

    window.addEventListener("keydown", (event) => {
        const shortcut =
            shortcut_for_key(event) ?? (is_macos ? macos_history_shortcut(event) : undefined);
        if (shortcut !== undefined) {
            report(event, shortcut);
        }
    });
    if (is_macos) {
        // It has no menu bar to hide, and the wheel with Control zooms the
        // whole screen.
        return;
    }

    let wheel_distance = 0;
    window.addEventListener(
        "wheel",
        (event) => {
            if (!event.ctrlKey) {
                wheel_distance = 0;
                return;
            }
            event.preventDefault();
            wheel_distance += event.deltaY;
            if (Math.abs(wheel_distance) >= WHEEL_DISTANCE_PER_ZOOM) {
                report(event, wheel_distance < 0 ? "zoom_in" : "zoom_out");
                wheel_distance = 0;
            }
        },
        // The page would scroll without this.
        {passive: false},
    );

    // Alt shows a hidden menu bar, but not as a part of another shortcut. Many
    // people change the layout of their keyboard with Shift and Alt.
    let is_only_alt = false;
    window.addEventListener("keydown", (event) => {
        // A key that the user holds down comes again, also after a click.
        if (!event.repeat) {
            is_only_alt =
                event.key === "Alt" && !event.ctrlKey && !event.metaKey && !event.shiftKey;
        }
    });
    window.addEventListener("pointerdown", () => {
        is_only_alt = false;
    });
    // After Alt+Tab, the page can miss where the user released the key.
    window.addEventListener("blur", () => {
        is_only_alt = false;
    });
    window.addEventListener("keyup", (event) => {
        if (event.key === "Alt" && is_only_alt) {
            report(event, "show_menu_bar");
        }
    });
}
