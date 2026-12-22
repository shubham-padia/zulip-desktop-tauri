import type {Snapshot} from "../generated/Snapshot.ts";

import {run} from "./actions.ts";
import * as commands from "./commands.ts";
import {initialize_rail, render_rail} from "./rail.ts";
import {set_draw} from "./redraw.ts";

const pane = document.createElement("div");
pane.className = "pane";

// The page of an organization covers this element.
const web_area = document.createElement("div");
web_area.className = "web-area";

let last_snapshot: Snapshot | undefined;

export async function initialize(): Promise<void> {
    pane.append(web_area);
    document.body.replaceChildren(initialize_rail(), pane);
    new ResizeObserver(place_page).observe(web_area);
    set_draw(draw);
    document.addEventListener("contextmenu", on_contextmenu);
    await commands.subscribe((new_snapshot) => {
        last_snapshot = new_snapshot;
        draw();
    });
}

function draw(): void {
    if (last_snapshot === undefined) {
        return;
    }
    const snapshot = last_snapshot;
    show_theme(snapshot);
    render_rail(snapshot);
}

// Without the attribute, the system decides.
function show_theme({settings}: Snapshot): void {
    const {theme} = settings.settings;
    if (theme === "automatic") {
        delete document.documentElement.dataset["theme"];
    } else {
        document.documentElement.dataset["theme"] = theme;
    }
}

function place_page(): void {
    const {top, right, bottom, left} = web_area.getBoundingClientRect();
    run(
        commands.place_page({
            top,
            right: window.innerWidth - right,
            bottom: window.innerHeight - bottom,
            left,
        }),
    );
}

// The menu of the web view has items that make no sense here, such as Reload.
function on_contextmenu(event: MouseEvent): void {
    if (!(event.target instanceof HTMLInputElement)) {
        event.preventDefault();
    }
}
