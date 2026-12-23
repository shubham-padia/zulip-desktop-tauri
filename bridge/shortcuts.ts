import type {PageShortcut} from "../generated/PageShortcut.ts";

import {listen_for_alt} from "./alt_key.ts";
import {is_area_key} from "./area_key.ts";
import {log_failure} from "./background.ts";
import * as commands from "./commands.ts";

function shortcut_for_key(event: KeyboardEvent): PageShortcut | undefined {
    if (event.key === "F5") {
        return "reload_all";
    }
    // The Tab key never leaves the page. The web app doesn't use this key, and
    // browsers use it for the same.
    if (is_area_key(event)) {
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

// Browsers say that this is "=", although Shift makes it a "+".
function is_macos_plus(event: KeyboardEvent): boolean {
    return event.metaKey && event.shiftKey && !event.altKey && !event.ctrlKey && event.key === "=";
}

function macos_shortcut(event: KeyboardEvent): PageShortcut | undefined {
    return is_macos_plus(event) ? "zoom_in" : macos_history_shortcut(event);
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
        const shortcut = shortcut_for_key(event) ?? (is_macos ? macos_shortcut(event) : undefined);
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

    listen_for_alt((event) => {
        report(event, "show_menu_bar");
    });
}
