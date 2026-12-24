// Moves an organization in the rail while the user drags it.
//
// The page of an organization is a native view on top of this page. So the
// dragged one never leaves the rail, and this doesn't use the drag and drop of
// HTML, because the page of the organization would accept the drop.

import assert from "minimalistic-assert";

import type {OrganizationId} from "../generated/OrganizationId.ts";
import type {OrganizationSnapshot} from "../generated/OrganizationSnapshot.ts";

import {run_in_background} from "./actions.ts";
import * as commands from "./commands.ts";
import {redraw} from "./redraw.ts";

// A press that moves less is a click.
const START_DISTANCE = 5;
// The list scrolls while the pointer is this close to its top or bottom edge.
const SCROLL_ZONE = 30;
const SCROLL_PIXELS_PER_MILLISECOND = 0.36;
// If this page gets the focus later than this before a press, that is because
// of the press. In milliseconds.
const FOCUS_TIME = 100;

type Drag = {
    organization_ids: OrganizationId[];
    index: number;
    list: Element;
    rows: HTMLElement[];
    row_height: number;
    // Where the user pressed the button, counted from the top of the list.
    pressed_y: number;
    pressed_at: number;
    // In the window.
    pointer_y: number;
    step: "pressed" | "dragging" | "dropped";
    // Whether the page of an organization had the focus before the press.
    has_focus_of_page: boolean;
    listeners: AbortController;
};

let drag: Drag | undefined;
// The browser also sends a click after a drag.
let is_click_from_drag = false;
let focused_at = 0;

export function initialize_organization_drag(): void {
    window.addEventListener("focus", ({timeStamp}) => {
        focused_at = timeStamp;
    });
}

export function start_press(
    event: PointerEvent,
    index: number,
    organizations: OrganizationSnapshot[],
): void {
    end_drag();
    is_click_from_drag = false;
    // On macOS, a click with Ctrl opens the menu.
    if (!event.isPrimary || event.button !== 0 || event.ctrlKey) {
        return;
    }
    const list = document.querySelector(".org-list")!;
    const rows = [...list.querySelectorAll<HTMLElement>(".org")];
    const row = rows[index]!;
    const listeners = new AbortController();
    drag = {
        organization_ids: get_organization_ids(organizations),
        index,
        list,
        rows,
        row_height: row.offsetHeight,
        pressed_y: event.clientY + list.scrollTop,
        pressed_at: event.timeStamp,
        pointer_y: event.clientY,
        step: "pressed",
        has_focus_of_page: false,
        listeners,
    };
    // Otherwise, the events stop when the pointer leaves the rail.
    row.setPointerCapture(event.pointerId);
    const options = {signal: listeners.signal, capture: true};
    window.addEventListener("pointermove", follow_pointer, options);
    window.addEventListener("pointerup", drop_organization, options);
    window.addEventListener("pointercancel", end_drag, options);
    window.addEventListener("keydown", handle_key, options);
    list.addEventListener("scroll", place_rows, options);
}

export function is_dragging(): boolean {
    return drag !== undefined && drag.step !== "pressed";
}

export function is_dragged({organization_id}: OrganizationSnapshot): boolean {
    return is_dragging() && drag?.organization_ids[drag.index] === organization_id;
}

// A click of the keyboard has no detail.
export function is_end_of_drag(click: MouseEvent): boolean {
    return is_click_from_drag && click.detail > 0;
}

// Call this before the rail draws a list. If it isn't the one that the drag
// started with, the drag is over.
export function end_drag_if_list_changed(organizations: OrganizationSnapshot[]): void {
    if (drag?.organization_ids.join(",") === get_organization_ids(organizations).join(",")) {
        return;
    }
    if (drag?.step === "dragging") {
        give_focus_back(drag);
    }
    forget_drag();
}

function get_organization_ids(organizations: OrganizationSnapshot[]): OrganizationId[] {
    return organizations.map(({organization_id}) => organization_id);
}

function follow_pointer(event: PointerEvent): void {
    assert(drag !== undefined);
    const {step, pointer_y} = drag;
    const is_main_button_pressed = event.buttons % 2 === 1;
    if (!is_main_button_pressed) {
        // The system didn't tell when the user released the button.
        drop_organization();
        return;
    }
    if (step === "pressed") {
        if (Math.abs(event.clientY - pointer_y) <= START_DISTANCE) {
            return;
        }
        start_drag(drag);
        // The list can have changed since the press.
        if (drag === undefined) {
            return;
        }
    }
    drag.pointer_y = event.clientY;
    place_rows();
}

function start_drag(started: Drag): void {
    started.step = "dragging";
    is_click_from_drag = true;
    take_focus(started);
    redraw();
    scroll_near_edge(performance.now());
}

// Without the focus, Escape would go to the page of the organization. A press
// doesn't focus a button in WebKit. And if it makes the window active, the app
// gives the focus to that page.
function take_focus(started: Drag): void {
    const has_focus = document.hasFocus();
    started.has_focus_of_page = !has_focus || focused_at > started.pressed_at - FOCUS_TIME;
    started.rows[started.index]!.focus({preventScroll: true});
    if (!has_focus) {
        run_in_background(commands.focus_shell());
    }
}

// Screens differ in how many frames they show, so the speed depends on the time.
function scroll_near_edge(scrolled_at: number): void {
    requestAnimationFrame((now) => {
        if (drag?.step !== "dragging") {
            return;
        }
        const {list, pointer_y} = drag;
        const {top, bottom} = list.getBoundingClientRect();
        // WebKit only scrolls by whole pixels. The next frame gets the rest.
        const distance = Math.floor(Math.max(0, now - scrolled_at) * SCROLL_PIXELS_PER_MILLISECOND);
        if (pointer_y < top + SCROLL_ZONE) {
            list.scrollTop -= distance;
        } else if (pointer_y > bottom - SCROLL_ZONE) {
            list.scrollTop += distance;
        }
        scroll_near_edge(scrolled_at + distance / SCROLL_PIXELS_PER_MILLISECOND);
    });
}

function handle_key(event: KeyboardEvent): void {
    if (event.key === "Escape" && is_dragging()) {
        event.preventDefault();
        // Escape also closes the settings.
        event.stopPropagation();
        end_drag();
    }
}

function drop_organization(): void {
    assert(drag !== undefined);
    const dropped = drag;
    const step_count = get_moved_steps(dropped);
    if (dropped.step === "pressed" || step_count === 0) {
        end_drag();
        return;
    }
    dropped.listeners.abort();
    dropped.step = "dropped";
    give_focus_back(dropped);
    place_rows();
    run_in_background(save_order(dropped, step_count));
}

// The rows stay where they are until the new list arrives. That can be after
// the answer.
async function save_order(dropped: Drag, step_count: number): Promise<void> {
    try {
        await commands.move_organization(dropped.organization_ids[dropped.index]!, step_count);
    } catch (error) {
        if (drag === dropped) {
            end_drag();
        }
        throw error;
    }
}

function end_drag(): void {
    if (drag === undefined) {
        return;
    }
    if (drag.step === "dragging") {
        give_focus_back(drag);
    }
    forget_drag();
    redraw();
}

function give_focus_back({has_focus_of_page}: Drag): void {
    if (has_focus_of_page) {
        run_in_background(commands.focus_page());
    }
}

function forget_drag(): void {
    drag?.listeners.abort();
    const rows = drag?.rows ?? [];
    drag = undefined;
    for (const row of rows) {
        row.style.translate = "";
    }
}

function place_rows(): void {
    if (drag === undefined || drag.step === "pressed") {
        return;
    }
    const {index, rows, row_height, step} = drag;
    const step_count = get_moved_steps(drag);
    for (const [other_index, row] of rows.entries()) {
        let offset = 0;
        if (other_index === index) {
            offset = step === "dropped" ? step_count * row_height : get_moved_distance(drag);
        } else if (other_index > index && other_index <= index + step_count) {
            offset = -row_height;
        } else if (other_index < index && other_index >= index + step_count) {
            offset = row_height;
        }
        row.style.translate = offset === 0 ? "" : `0 ${offset}px`;
    }
}

function get_moved_steps(moved: Drag): number {
    return Math.round(get_moved_distance(moved) / moved.row_height);
}

// The dragged row stops at the ends of the list.
function get_moved_distance({
    organization_ids,
    index,
    list,
    row_height,
    pressed_y,
    pointer_y,
}: Drag): number {
    const distance = pointer_y + list.scrollTop - pressed_y;
    const to_top = -index * row_height;
    const to_bottom = (organization_ids.length - 1 - index) * row_height;
    return Math.max(to_top, Math.min(distance, to_bottom));
}
