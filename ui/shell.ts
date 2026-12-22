import {type TemplateResult, html, nothing, render} from "lit-html";
import {keyed} from "lit-html/directives/keyed.js";

import type {OrganizationSnapshot} from "../generated/OrganizationSnapshot.ts";
import type {Snapshot} from "../generated/Snapshot.ts";

import {run} from "./actions.ts";
import * as commands from "./commands.ts";
import {
    connection_problem_page,
    follow_connections,
    loading_page,
    usual_loading_time_left,
} from "./connection_page.ts";
import {forget_broken_icons, forget_icons_of_changed} from "./organization.ts";
import {initialize_rail, render_rail} from "./rail.ts";
import {set_draw} from "./redraw.ts";

const pane = document.createElement("div");
pane.className = "pane";

let last_snapshot: Snapshot | undefined;
let countdown: ReturnType<typeof setTimeout> | undefined;

// The page of an organization covers this element.
let web_area: Element | null = null;
let web_area_observer: ResizeObserver;

export async function initialize(): Promise<void> {
    document.body.replaceChildren(initialize_rail(), pane);
    web_area_observer = new ResizeObserver(place_page);
    set_draw(draw);
    window.addEventListener("online", () => {
        run(commands.retry_connection(null));
        forget_broken_icons();
        draw();
    });
    window.addEventListener("offline", draw);
    document.addEventListener("contextmenu", on_contextmenu);
    await commands.subscribe((new_snapshot) => {
        forget_icons_of_changed(last_snapshot?.organizations ?? [], new_snapshot.organizations);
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
    follow_connections(snapshot.organizations);
    clearTimeout(countdown);
    render_rail(snapshot);
    render(page(snapshot), pane);
    follow_web_area();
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

function page(snapshot: Snapshot): unknown {
    const active = active_organization(snapshot);
    if (active === undefined) {
        return nothing;
    }
    // Another organization gets new elements, so that its loading page also
    // appears only after a moment.
    return keyed(active.organization_id, organization_page(active));
}

function organization_page(organization: OrganizationSnapshot): TemplateResult {
    const {connection} = organization;
    if (connection.type === "loading") {
        const time_left = usual_loading_time_left(organization);
        if (time_left > 0) {
            countdown = setTimeout(draw, time_left);
        }
        return loading_page(organization);
    }
    if (connection.type === "failed") {
        const {problem, next_attempt} = connection;
        if (next_attempt !== null) {
            countdown = setTimeout(draw, 1000);
        }
        return connection_problem_page(organization, problem, next_attempt);
    }
    return html`<div class="web-area"></div>`;
}

function active_organization({
    organizations,
    active_organization_id,
}: Snapshot): OrganizationSnapshot | undefined {
    return organizations.find((each) => each.organization_id === active_organization_id);
}

function follow_web_area(): void {
    const new_web_area = pane.querySelector(".web-area");
    if (new_web_area === web_area) {
        return;
    }
    web_area_observer.disconnect();
    web_area = new_web_area;
    if (web_area === null) {
        run(commands.place_page(null));
    } else {
        web_area_observer.observe(web_area);
    }
}

function place_page(): void {
    const {top, right, bottom, left} = web_area!.getBoundingClientRect();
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
